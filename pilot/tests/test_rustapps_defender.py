"""Scénarios simulés. Aucun accès aux sessions, au réseau ou à l'antivirus du poste."""
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import updater as u
import rustify_msi as reader


class DefenderTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(u, "CACHE", self.root / "cache"))
        self.cancel = threading.Event()
        self.plan = dict(app="rustapps", asset="RustApps-1.2.10-x64.msi", version="1.2.10",
                         running=True, size=3, sha256=hashlib.sha256(b"abc").hexdigest(),
                         url="https://example.invalid", native=True)
        self.enterContext(patch.object(u, "request", return_value=io.BytesIO(b"abc")))
        self.enterContext(patch.object(u, "validate_installer"))
        self.enterContext(patch.object(u, "registration", return_value="1.2.8"))
        self.wait = self.enterContext(patch.object(u, "wait_for_exit", return_value=True))
        self.start = self.enterContext(patch.object(u, "reopen"))
        self.install = self.enterContext(patch.object(u, "launch_installer"))
        self.remember = self.enterContext(patch.object(u, "remember"))
        self.run = self.enterContext(patch.object(u, "run", side_effect=AssertionError("Commande imprévue")))
        self.proof = dict(Defender="OK", Product="RustApps", Version="1.2.10", SHA256=self.plan["sha256"],
                          SignatureVersion="a", EngineVersion="b", FirstEvent=42, FirstTime=123, PayloadFiles=7,
                          Hashes=self.expected_hashes("1.2.10"))

    @staticmethod
    def expected_hashes(version):
        return {n: hashlib.sha256(n.encode()).hexdigest() for n in reader.rustapps_files(version).values()}

    def update(self):
        u.native_update(self.plan, self.root, lambda *args: None, self.cancel, True)

    def test_alert_prevents_close_install_and_reopen(self):
        with patch.object(u, "scan_rustapps", side_effect=RuntimeError("Alerte")), self.assertRaises(RuntimeError):
            self.update()
        for func in (self.wait, self.install, self.start, self.remember):
            func.assert_not_called()

    def test_late_alert_is_checked_after_wait(self):
        with patch.object(u, "scan_rustapps", side_effect=[self.proof, RuntimeError("Retrait")]) as scan:
            with self.assertRaisesRegex(RuntimeError, "Retrait"):
                self.update()
            self.assertEqual(scan.call_args.args[2], self.proof)
        self.wait.assert_called_once()
        self.install.assert_not_called()
        self.remember.assert_not_called()
        self.start.assert_not_called()

    def test_cancel_during_scan_keeps_session(self):
        with patch.object(u, "scan_rustapps", side_effect=lambda *args: self.cancel.set()):
            self.update()
        self.wait.assert_not_called()
        self.install.assert_not_called()

    def test_retry_1618_requires_fresh_scan_even_in_repair_mode(self):
        self.install.side_effect = u.InstallerError("rustapps", 1618)
        msi = self.root / self.plan["asset"]
        msi.write_bytes(b"abc")
        with patch.object(u, "scan_rustapps", side_effect=[self.proof, RuntimeError("Alerte")]) as scan, \
             patch.object(u.time, "sleep"), self.assertRaisesRegex(RuntimeError, "Alerte"):
            u.install_native(dict(self.plan, repair_version="1.2.8"), msi)
        self.assertEqual(scan.call_count, 2)
        self.install.assert_called_once()
        self.remember.assert_not_called()

    def mock_extraction(self, extracted_version=None):
        def extract(path, folder, version):
            self.assertEqual(version, self.plan["version"])
            files = {name: folder / name for name in reader.rustapps_files(extracted_version or version).values()}
            for name, file in files.items():
                file.write_bytes(name.encode())
            return files
        msi = self.root / self.plan["asset"]
        msi.write_bytes(b"abc")
        self.run.side_effect = None
        self.enterContext(patch.object(u, "rustify_msi", return_value=reader))
        self.enterContext(patch.object(reader, "extract_rustapps", extract))
        return msi

    def test_incomplete_or_wrong_proof_never_authorizes_installation(self):
        msi = self.mock_extraction()
        for change in (dict(Defender="alert"), dict(Version="1.2.9"), dict(FirstEvent=0),
                       dict(Hashes={}), dict(PayloadFiles=6), dict(SHA256="0" * 64)):
            self.run.return_value = json.dumps(dict(self.proof, **change))
            with self.subTest(change=change), self.assertRaisesRegex(RuntimeError, "Defender"):
                u.scan_rustapps(self.plan, msi)
        self.run.return_value = json.dumps(self.proof)
        self.assertEqual(u.scan_rustapps(self.plan, msi), self.proof)
        self.install.assert_not_called()

    def test_inventory_selection_refuses_mixed_or_malformed_versions(self):
        legacy = reader.rustapps_files("1.2.10")
        signed = reader.rustapps_files("1.2.11")
        self.assertEqual(len(legacy), 7)
        self.assertEqual(len(signed), 7)
        self.assertEqual(legacy.pop("WebViewInstaller"), "MicrosoftEdgeWebview2Setup.exe")
        self.assertEqual(signed.pop("RustAppsLicense"), "LICENSE.txt")
        self.assertEqual(legacy, signed)
        self.assertEqual(reader.rustapps_files("2.0.0"), reader.rustapps_files("1.2.11"))
        for invalid in ("1.2.011", "1.2", "1.2.11.0", "1.2.11-beta", None):
            with self.subTest(version=invalid), self.assertRaises(RuntimeError):
                reader.rustapps_files(invalid)
        for version, wrong in (("1.2.10", "1.2.11"), ("1.2.11", "1.2.10")):
            self.plan.update(version=version, asset=f"RustApps-{version}-x64.msi")
            msi = self.mock_extraction(wrong)
            with self.subTest(version=version), self.assertRaisesRegex(RuntimeError, "Defender"):
                u.scan_rustapps(self.plan, msi)
        self.run.assert_not_called()
        self.install.assert_not_called()

    def test_msi_database_and_cabinet_must_match_the_planned_version(self):
        def fake_api(dll, name, *args):
            if name == "MsiRecordGetInteger":
                return lambda row, column: row[column - 1]
            self.assertEqual(name, "MsiRecordGetStringW")

            def read(row, column, buf, size):
                buf.value = row[column - 1]
                return 0
            return read

        def rows(sql, limit):
            if "ProductVersion" in sql:
                return [(declared,)]
            if "FROM `Media`" in sql:
                return [(1, 7, "#cab1.cab")]
            if "FROM `_Streams`" in sql:
                return [("cab1.cab",), ("Icon.RustAppsIcon",), ("\x05SummaryInformation",)]
            if "CustomAction" in sql:
                return []
            self.assertIn("FROM `File`", sql)
            return [(key, name, 12, 0, i) for i, (key, name) in enumerate(layout.items(), 1)]

        with patch.object(reader, "_function", side_effect=fake_api):
            for declared, other in (("1.2.10", "1.2.11"), ("1.2.11", "1.2.10")):
                layout = reader.rustapps_files(declared)
                self.assertEqual(reader._rustapps_layout(None, rows, declared), dict.fromkeys(layout, 12))
                with self.assertRaisesRegex(RuntimeError, "Version MSI"):
                    reader._rustapps_layout(None, rows, other)
                layout = reader.rustapps_files(other)
                with self.assertRaisesRegex(RuntimeError, "Fichier MSI"):
                    reader._rustapps_layout(None, rows, declared)

    def test_msi_signature_streams_are_not_extra_payloads(self):
        base = ["cab1.cab", "Icon.RustAppsIcon", "\x05SummaryInformation"]
        signature, extended = "\x05DigitalSignature", "\x05MsiDigitalSignatureEx"
        for streams in (base, base + [signature], base + [extended, signature]):
            reader._rustapps_streams(streams)
        for streams in (base + [extended], base + [signature, signature], base + ["other.cab"],
                        base + ["DigitalSignature"], base[1:] + [signature]):
            with self.subTest(streams=streams), self.assertRaises(RuntimeError):
                reader._rustapps_streams(streams)

    def test_new_releases_need_authenticode_and_the_same_signer_on_recheck(self):
        self.plan.update(version="1.2.11", asset="RustApps-1.2.11-x64.msi")
        msi = self.mock_extraction()
        old = dict(self.proof, Version="1.2.11", Hashes=self.expected_hashes("1.2.11"))
        signed = dict(old, Authenticode="OK", SignerSHA256="a" * 64)
        for proof in (old, dict(signed, Hashes=self.proof["Hashes"]),
                      dict(signed, Authenticode="invalid"), dict(signed, SignerSHA256="z" * 64),
                      dict(signed, SignerSHA256="f" * 40), dict(signed, SignerSHA256=None)):
            self.run.return_value = json.dumps(proof)
            with self.subTest(proof=proof), self.assertRaisesRegex(RuntimeError, "Authenticode"):
                u.scan_rustapps(self.plan, msi)
        self.run.return_value = json.dumps(signed)
        for previous in (old, dict(signed, Authenticode="invalid"), dict(signed, SignerSHA256="b" * 64)):
            with self.subTest(previous=previous), self.assertRaisesRegex(RuntimeError, "Authenticode"):
                u.scan_rustapps(self.plan, msi, previous)
        self.assertEqual(u.scan_rustapps(self.plan, msi), signed)
        self.assertEqual(u.scan_rustapps(self.plan, msi, signed), signed)
        self.install.assert_not_called()

    @unittest.skipUnless(os.name == "nt", "Windows PowerShell requis")
    def test_authenticode_checks_every_component_and_preserves_script_content(self):
        # Charger uniquement les fonctions à tester. Ni le profil ni le
        # registre utilisateur, les services Windows ou les certificats réels
        # ne sont nécessaires à ces tests.
        source = Path(__file__).resolve().parents[1] / "tools/Test-RustAppsPackage.ps1"
        shell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
        script = r"""
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$parseErrors = $null
$ast = [Management.Automation.Language.Parser]::ParseFile($env:RP_SOURCE, [ref]$null, [ref]$parseErrors)
if ($parseErrors) { throw $parseErrors[0] }
foreach ($node in $ast.EndBlock.Statements) {
    if ($node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -in
        'Get-RustAppsSigner','Get-ExpectedRustAppsSigner','Assert-RustAppsSignatures','Get-RustAppsScriptSource',
        'Assert-RustAppsLicense','Get-ReleaseProtection','Get-ApprovedUnsignedRevision') {
        . ([scriptblock]::Create($node.Extent.Text))
    }
}
function Assert-Rejected([scriptblock]$Action) {
    try { & $Action } catch { return }
    throw 'Rejet attendu.'
}
$usage = [pscustomobject]@{Value='1.3.6.1.5.5.7.3.3'}
$cert = [pscustomobject]@{Subject='test';Issuer='test-ca';RawData=[byte[]](1,2,3)
    Extensions=@{'2.5.29.37'=[pscustomobject]@{EnhancedKeyUsages=@($usage)}}}
$sig = [pscustomobject]@{Status='Valid'; SignatureType='Authenticode'; SignerCertificate=$cert; TimeStamperCertificate=$true}
$expected = '039058c6f2c0cb492c533b0a4d14ef77cc0f78abccced5287d84a1a2011cfb81'
if ((Get-RustAppsSigner $sig) -cne $expected) { throw 'Certificat inattendu.' }
foreach ($field in 'Status','SignatureType','TimeStamperCertificate','SignerCertificate') {
    $item = $sig.PSObject.Copy()
    $item.$field = $null
    Assert-Rejected { Get-RustAppsSigner $item }
}
$cert.Issuer = $cert.Subject
Assert-Rejected { Get-RustAppsSigner $sig }
$cert.Issuer = 'test-ca'
$usage.Value = '1.2.3'
Assert-Rejected { Get-RustAppsSigner $sig }
$usage.Value = '1.3.6.1.5.5.7.3.3'
$signed = "original" + [char]10 + '# SIG # Begin signature block' + [char]10 +
    '# eA==' + [char]10 + '# SIG # End signature block' + [char]10
if ((Get-RustAppsScriptSource $signed) -cne 'original') { throw 'Source inattendue.' }
Assert-Rejected { Get-RustAppsScriptSource ($signed + 'extra') }
Assert-Rejected { Get-RustAppsScriptSource ($signed.Replace('# eA==','extra')) }
$Update = $false
$env:RUSTAPPS_SIGNER_SHA256 = ''
Assert-Rejected { Get-ExpectedRustAppsSigner }
$env:RUSTAPPS_SIGNER_SHA256 = $expected
$Extracted = (Get-Location).Path
$Msi = Join-Path $Extracted 'test.msi'
$actions = @(2)
function Get-CimInstance([string]$Namespace, [string]$ClassName, [string[]]$Property) {
    if ($ClassName -eq 'MSFT_MpPreference') {
        return [pscustomobject]@{ThreatIDDefaultAction_Ids=@(2147731250);ThreatIDDefaultAction_Actions=$actions}
    }
    if ($ClassName -eq 'MSFT_MpThreatDetection') { return [pscustomobject]@{ Resources=@($resource) } }
    if ($ClassName -ne 'MSFT_MpComputerStatus') { throw 'Unexpected class.' }
    return [pscustomobject]@{AMServiceEnabled=$true;AntivirusEnabled=$true;RealTimeProtectionEnabled=$true
        AMRunningMode='Normal';DefenderSignaturesOutOfDate=$false;AntivirusSignatureVersion='test';AMEngineVersion='test'}
}
$destination = 'C:\fixture\Programs\RustApps'
$resource = 'file:_C:\fixture\programs\rustapps\RustPilot\rustpilot.exe'
$null = Get-ReleaseProtection
Assert-Rejected { Get-ReleaseProtection $destination }
$resource = 'file:_C:\fixture\Programs\RustApps-old\RustApps.exe'
$null = Get-ReleaseProtection $destination
foreach ($action in 6,9,8,255) {
    $actions = @($action)
    Assert-Rejected { Get-ReleaseProtection $destination }
}
$actions = @()
Assert-Rejected { Get-ReleaseProtection $destination }
$actions = @(2)
$resource = "file:_$Extracted\RustApps.exe"
Assert-Rejected { Get-ReleaseProtection $destination }
$resource = "file:_$Msi"
Assert-Rejected { Get-ReleaseProtection }
$Update = $true
$Version = '1.2.39'
function Get-AuthenticodeSignature { throw 'New versions require the signed path.' }
if (Get-ApprovedUnsignedRevision) { throw 'Invalid exception.' }
$Version = '1.2.38'
function Get-AuthenticodeSignature { [pscustomobject]@{ Status = 'NotSigned' } }
function Get-ItemPropertyValue { '1.2.38' }
Assert-Rejected { Get-ApprovedUnsignedRevision }
# N'utiliser que les empreintes simulées du script installé. Interrompre
# l'essai avant tout accès au registre en ligne du MSI.
& {
    function Get-ItemPropertyValue { '1.2.37' }
    function Get-ReleasePath([string]$Path) {
        if ($Path.EndsWith('self-update.ps1')) { return $Path }
        throw 'script checked'
    }
    function Get-FileHash { [pscustomobject]@{ Hash=$scriptHash } }
    $scriptHash = 'fb0e98da0298d8e82f3cccd437a272a86879c62aa25a61750a64e8d2f5dee4b6'
    try { Get-ApprovedUnsignedRevision; throw 'Missing refusal' } catch {
        if ($_.Exception.Message -notlike 'Script de d*part non reconnu.') { throw }
    }
    $scriptHash = 'c3ad165e3b2d47d3a23e68f545a2908c0f38d7eaaa5988aab193fffddad5259e'
    try { Get-ApprovedUnsignedRevision; throw 'Missing check' } catch {
        if ($_.Exception.Message -ne 'script checked') { throw }
    }
}
& {
    $Version = '1.2.40'
    $Sha256 = 'a' * 64
    $rev = 'f' * 40
    $names = @{DesktopExe='desktop.exe';CliExe='cli.exe';PilotExe='pilot.exe';PilotWorker='worker.exe';UpdateScript='test.ps1'}
    function Get-ItemPropertyValue { '1.2.39' }
    function Get-Item { [pscustomobject]@{Length=512} }
    function Get-FileHash([string]$LiteralPath) {
        if ($LiteralPath -eq $Msi) { return [pscustomobject]@{Hash=$Sha256} }
        [pscustomobject]@{Hash='c3ad165e3b2d47d3a23e68f545a2908c0f38d7eaaa5988aab193fffddad5259e'}
    }
    function Read-RustAppsRegistry { "1.2.40 windows-$rev 512 $Sha256" }
    # La fonction extraite sans fichier n'a pas de PSScriptRoot.
    function Join-Path([string]$Path, [string]$ChildPath) {
        if (!$Path -and $ChildPath -ceq 'Test-SuiteApproval.ps1') { return $ChildPath }
        return [IO.Path]::Combine($Path, $ChildPath)
    }
    function Get-ReleasePath([string]$Path) {
        if ($Path.EndsWith('Test-SuiteApproval.ps1')) { return 'Confirm-TestApproval' }
        return $Path
    }
    function Confirm-TestApproval([string]$Identity) {
        if ($Identity -cne "rustapps RustApps 1.2.40 windows-$rev RustApps-1.2.40-x64.msi 512 $Sha256") {
            throw 'Unexpected catalogue request.'
        }
        return $reply
    }
    $reply = 'OK'
    if ((Get-ApprovedUnsignedRevision) -cne $rev) { throw 'Expected approved revision.' }
    foreach ($reply in '', 'NO', @('OK','OK')) { Assert-Rejected { Get-ApprovedUnsignedRevision } }
    $reply = 'OK'
    function Get-ItemPropertyValue { '1.2.38' }
    Assert-Rejected { Get-ApprovedUnsignedRevision }
    function Get-ItemPropertyValue { '1.2.39' }
    function Read-RustAppsRegistry { "1.2.40 windows-$rev 513 $Sha256" }
    Assert-Rejected { Get-ApprovedUnsignedRevision }
}
$Update = $false
$payload = @{DesktopExe='desktop.exe';CliExe='cli.exe';PilotExe='pilot.exe';PilotWorker='worker.exe';UpdateScript='test.ps1'}
$names = @{}
$hashes = @{}
foreach ($id in @('Msi') + @($payload.Keys)) {
    $names[$id] = $id
    $file = if ($id -eq 'Msi') { $Msi } else { Join-Path $Extracted $id }
    [IO.File]::WriteAllText($file, $id)
    $hashes[$id] = (Get-FileHash -LiteralPath $file).Hash
}
function Get-ReleasePath { return $Extracted }
function Get-AuthenticodeSignature([string]$LiteralPath) {
    if ([IO.Path]::GetExtension($LiteralPath) -notin '.msi','.ps1','.exe') { throw 'Extension requise.' }
    if ([IO.File]::ReadAllText($LiteralPath) -eq $bad) { throw 'Fichier non signe.' }
    return $sig
}
$bad = ''
if ((Assert-RustAppsSignatures $hashes) -cne $expected) { throw 'Signature absente.' }
foreach ($bad in $hashes.Keys) { Assert-Rejected { Assert-RustAppsSignatures $hashes } }
$bad = ''
$env:RUSTAPPS_SIGNER_SHA256 = 'f' * 64
Assert-Rejected { Assert-RustAppsSignatures $hashes }
if ((Get-ChildItem -File).Count -ne 6) { throw 'Copie temporaire non retiree.' }
function Get-ReleasePath([string]$Path) { return $Path }
$ReferenceScript = Join-Path $Extracted 'scripts\self-update.ps1'
$reference = Join-Path $Extracted 'LICENSE'
$licenseFile = Join-Path $Extracted 'RustAppsLicense'
$license = @('MIT License','','Copyright (c) 2026 devnsanchez','','Permission is hereby granted,',
             'THE SOFTWARE IS PROVIDED "AS IS"','OTHER DEALINGS IN THE SOFTWARE.') -join [char]10
[IO.File]::WriteAllText($reference, $license)
[IO.File]::WriteAllText($licenseFile, $license.Replace([string][char]10, [Environment]::NewLine))
Assert-RustAppsLicense $licenseFile
[IO.File]::WriteAllText($licenseFile, $license.Replace('is hereby granted,','is hereby granted, extra'))
Assert-Rejected { Assert-RustAppsLicense $licenseFile }
$Update = $true
[IO.File]::WriteAllText($licenseFile, $license)
Assert-RustAppsLicense $licenseFile
[IO.File]::WriteAllText($licenseFile, 'MZ')
Assert-Rejected { Assert-RustAppsLicense $licenseFile }
function Test-Path([string]$LiteralPath) { return $present }
function Get-ReleasePath { return $scriptFile }
function Get-ItemPropertyValue([string]$LiteralPath, [string]$Name) { return $registered }
$present = $false
if ((Get-ExpectedRustAppsSigner) -cne $env:RUSTAPPS_SIGNER_SHA256) { throw 'Pin externe absent.' }
$present = $true
$scriptFile = Join-Path $Extracted 'installed.ps1'
[IO.File]::WriteAllText($scriptFile, 'installed')
if ((Get-ExpectedRustAppsSigner) -cne $expected) { throw 'Le pin externe a remplace le certificat installe.' }
$sig.Status = 'HashMismatch'
Assert-Rejected { Get-ExpectedRustAppsSigner }
$sig.Status = 'NotSigned'
$registered = '1.2.11'
Assert-Rejected { Get-ExpectedRustAppsSigner }
$registered = '1.2.10'
if ((Get-ExpectedRustAppsSigner) -cne $env:RUSTAPPS_SIGNER_SHA256) { throw 'Transition impossible.' }
[IO.File]::WriteAllText($scriptFile, $signed)
Assert-Rejected { Get-ExpectedRustAppsSigner }
"""
        env = dict(os.environ, RP_SOURCE=str(source), PSModulePath=str(shell.parent / "Modules"))
        result = subprocess.run([shell, "-NoProfile", "-NonInteractive", "-Command", script],
                                env=env, cwd=self.root, timeout=30,
                                capture_output=True, creationflags=subprocess.CREATE_NO_WINDOW)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_removed_after_install_blocks_receipt(self):
        from dataclasses import replace
        app = replace(u.APPS["rustapps"], target=self.root)
        (self.root / "RustPilot").mkdir()
        for name in self.proof["Hashes"]:
            directory = self.root if name in ("RustApps.exe", "rustapps-cli.exe", "self-update.ps1") else self.root / "RustPilot"
            (directory / name).write_bytes(name.encode())
        with patch.dict(u.APPS, rustapps=app):
            u.match_rustapps_installation(self.proof)
            (self.root / "RustPilot/RustApps-Update.exe").unlink()
            with self.assertRaisesRegex(RuntimeError, "Réouverture annulée"):
                u.match_rustapps_installation(self.proof)

    def installed_fixture(self):
        from dataclasses import replace
        version = "1.2.36"
        self.plan.update(asset=f"RustApps-{version}-x64.msi", version=version)
        self.proof.update(Version=version, Hashes=self.expected_hashes(version),
                          FirstEvent=87, FirstTime=456, Authenticode="OK", SignerSHA256="a" * 64)
        self.previous = dict(self.proof, FirstEvent=42, FirstTime=123)
        self.after = {k: self.proof[k] for k in (
            "Defender", "Product", "Version", "SHA256", "EngineVersion", "SignatureVersion")}
        self.after.update(InstalledHashes=self.proof["Hashes"], PreviousEvent=87, PreviousTime=456)
        app = replace(u.APPS["rustapps"], target=self.root / "Programs/RustApps")
        self.enterContext(patch.dict(u.APPS, rustapps=app))
        (app.target / "RustPilot").mkdir(parents=True)
        self.files = {name: u.rustapps_component(app.target, name) for name in self.proof["Hashes"]}
        for name, file in self.files.items():
            file.write_bytes(name.encode())
        self.install.return_value = self.files["RustApps.exe"]
        self.enterContext(patch.object(u, "scan_rustapps", side_effect=[self.previous, self.proof]))
        self.enterContext(patch.object(u, "registration", return_value=version))
        self.enterContext(patch.object(u, "disk_version", return_value=version))
        self.enterContext(patch.object(u, "rustify_msi", return_value=reader))
        self.run.side_effect = None
        self.run.return_value = json.dumps(self.after)
        return self.root / self.plan["asset"]

    def test_installed_scan_is_bound_to_the_last_preflight_before_receipt_and_reopen(self):
        msi = self.installed_fixture()
        def verify(*args, **kwargs):
            self.install.assert_called_once()
            self.remember.assert_not_called()
            self.start.assert_not_called()
            self.assertNotIn("-Extracted", args)
            self.assertEqual(args[args.index("-VerifyInstalled"):], (
                "-VerifyInstalled", "-Msi", msi, "-Version", "1.2.36", "-Sha256", self.plan["sha256"],
                "-PreviousEvent", "87", "-PreviousTime", "456"))
            return json.dumps(self.after)
        self.run.side_effect = verify
        self.update()
        self.run.assert_called_once()
        self.remember.assert_called_once_with(self.plan, expected=self.proof["Hashes"]["RustApps.exe"])
        self.start.assert_called_once_with(self.plan)

    def test_late_alert_after_msi_blocks_receipt_and_reopening(self):
        self.installed_fixture()
        self.run.side_effect = RuntimeError("Alerte avec chemin privé")
        with self.assertRaisesRegex(RuntimeError, "Après installation") as error:
            self.update()
        self.assertNotIn("privé", str(error.exception))
        self.install.assert_called_once()
        self.run.assert_called_once()
        self.remember.assert_not_called()
        self.start.assert_not_called()

    def test_missing_or_changed_real_component_blocks_receipt_and_reopening(self):
        self.installed_fixture()
        def quarantine(*args, **kwargs):
            self.files["rustpilot.exe"].unlink()
            return json.dumps(self.after)
        self.run.side_effect = quarantine
        with self.assertRaisesRegex(RuntimeError, "Après installation"):
            self.update()
        self.install.assert_called_once()
        self.run.assert_called_once()
        self.remember.assert_not_called()
        self.start.assert_not_called()

    def test_incomplete_or_unrelated_installed_proof_is_rejected(self):
        msi = self.installed_fixture()
        msi.write_bytes(b"abc")
        for change in (dict(Defender="alert"), dict(EngineVersion="other"), dict(SignatureVersion="other"),
                       dict(PreviousTime=123), dict(PreviousEvent=42), dict(Version="1.2.35"),
                       dict(InstalledHashes={}), dict(SHA256="0" * 64), dict(Product="other")):
            self.run.return_value = json.dumps(dict(self.after, **change))
            with self.subTest(change=change), self.assertRaisesRegex(RuntimeError, "Après installation"):
                u.verify_installed_rustapps(self.plan, msi, self.proof)
        self.run.return_value = json.dumps(self.proof)
        with self.assertRaisesRegex(RuntimeError, "Après installation"):
            u.verify_installed_rustapps(self.plan, msi, self.proof)
        self.run.reset_mock()
        for name, file in self.files.items():
            with self.subTest(component=name), self.assertRaisesRegex(RuntimeError, "Après installation"):
                file.write_bytes(b"other")
                u.verify_installed_rustapps(self.plan, msi, self.proof)
            file.write_bytes(name.encode())
        self.run.assert_not_called()

    @unittest.skipUnless(os.name == "nt", "Windows PowerShell requis")
    def test_installed_files_and_defender_history_with_isolated_event_log(self):
        source = Path(__file__).resolve().parents[1] / "tools/Test-RustAppsPackage.ps1"
        shell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
        # Charger seulement les fonctions pures. Les sept fichiers sont des textes
        # temporaires et les événements, les analyses et le moteur sont simulés.
        script = r"""
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$parseErrors = $null
$ast = [Management.Automation.Language.Parser]::ParseFile($env:RP_SOURCE, [ref]$null, [ref]$parseErrors)
if ($parseErrors) { throw $parseErrors[0] }
foreach ($node in $ast.EndBlock.Statements) {
    if ($node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -in
        'Get-ReleasePath','Get-InstalledHashes','Assert-ReleaseEvents','Confirm-InstalledFiles') {
        . ([scriptblock]::Create($node.Extent.Text))
    }
}
$Expected = [ordered]@{
    DesktopExe='RustApps.exe'; CliExe='rustapps-cli.exe'; UpdateScript='self-update.ps1'
    PilotExe='RustPilot\rustpilot.exe'; PilotWorker='RustPilot\RustApps-Update.exe'
    PilotNotices='RustPilot\Python-Tcl-Tk.txt'; RustAppsLicense='RustPilot\LICENSE.txt'
}
$Extracted = (Get-Location).Path
$Msi = Join-Path $Extracted 'fixture.msi'
[IO.File]::WriteAllText($Msi, 'fixture')
$Sha256 = (Get-FileHash -LiteralPath $Msi).Hash
$Version = '1.2.36'
$payload = [ordered]@{}
[void][IO.Directory]::CreateDirectory((Join-Path $Extracted 'RustPilot'))
foreach ($id in $Expected.Keys) {
    $payload[$id] = [IO.Path]::GetFileName($Expected[$id])
    [IO.File]::WriteAllText((Join-Path $Extracted $Expected[$id]), $id)
}
$log = 'isolated'
$PreviousEvent = 11
$bookmark = 21
$anchor = [datetime]::UtcNow
$PreviousTime = $anchor.Ticks
$initial = [pscustomobject]@{AntivirusSignatureVersion='test';AMEngineVersion='engine'}
function Start-Sleep { throw 'Scan incomplete.' }
function Get-WinEvent([string]$LogName, [string]$FilterXPath) {
    if ($LogName -ne 'isolated' -or $FilterXPath -notmatch '>= 11\b') { throw 'Invalid start.' }
    return $script:events
}
function Get-ReleaseProtection {
    if ($scenario -eq 'late') { $script:events += [pscustomobject]@{RecordId=50;Id=1117} }
    if ($scenario -eq 'changed') { return [pscustomobject]@{AntivirusSignatureVersion='other';AMEngineVersion='engine'} }
    return $initial
}
function Invoke-ReleaseScanner([string]$File) {
    $n = $script:seen.Count
    $script:seen += $File
    if ($scenario -eq 'missing' -and $n -eq 6) { return }
    if ($scenario -eq 'mutation' -and $n -eq 6) { [IO.File]::AppendAllText($File, 'change') }
    foreach ($id in 1000,1001) {
        $escaped = [Security.SecurityElement]::Escape($File)
        $xml = '<Event><EventData><Data Name="Scan ID">' + $n + '</Data><Data Name="Scan Resources">file:_' + $escaped + '</Data></EventData></Event>'
        $item = [pscustomobject]@{RecordId=22+2*$n+($id-1000);Id=$id;Xml=$xml}
        $item | Add-Member ScriptMethod ToXml { $this.Xml }
        $script:events = @($item) + $script:events
    }
}
foreach ($scenario in 'ok','before','late','missing','changed','truncated','differentTime','mutation') {
    $script:seen = @()
    $script:events = @([pscustomobject]@{RecordId=$bookmark;Id=1001})
    if ($scenario -eq 'before') { $script:events += [pscustomobject]@{RecordId=16;Id=1116} }
    if ($scenario -ne 'truncated') {
        $stamp = if ($scenario -eq 'differentTime') { $anchor.AddMinutes(1) } else { $anchor }
        $script:events += [pscustomobject]@{RecordId=$PreviousEvent;Id=1000;TimeCreated=$stamp}
    }
    try { $proof = Confirm-InstalledFiles } catch {
        if ($scenario -eq 'ok') { throw }
        continue
    }
    if ($scenario -ne 'ok') { throw "Rejection required: $scenario" }
    if ($proof.InstalledHashes.Count -ne 7 -or $seen.Count -ne 7 -or
        $proof.PreviousEvent -ne 11 -or $proof.PreviousTime -ne $PreviousTime) { throw 'Incomplete proof.' }
    foreach ($id in $Expected.Keys) {
        $file = Join-Path $Extracted $Expected[$id]
        if ($file -notin $seen -or $proof.InstalledHashes[$payload[$id]] -ne (Get-FileHash -LiteralPath $file).Hash) {
            throw 'Invalid installed file.'
        }
    }
}
Write-Output 'verified'
"""
        env = dict(os.environ, RP_SOURCE=str(source), PSModulePath=str(shell.parent / "Modules"))
        result = subprocess.run([shell, "-NoProfile", "-NonInteractive", "-Command", script],
                                env=env, cwd=self.root, timeout=30, capture_output=True,
                                creationflags=subprocess.CREATE_NO_WINDOW)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(), b"verified")

    def test_manual_check_never_installs_or_opens_a_window(self):
        msi = self.root / self.plan["asset"]
        msi.write_bytes(b"abc")
        with patch.object(sys, "argv", ["worker", "rustapps", "--verify-msi", str(msi), self.plan["sha256"]]), \
             patch.object(u, "scan_rustapps", return_value=self.proof), \
             patch.object(sys, "stdout", io.StringIO()) as out, patch.object(u, "window") as window:
            u.main()
            self.assertEqual(json.loads(out.getvalue()), self.proof)
            window.assert_not_called()
        self.install.assert_not_called()
        self.wait.assert_not_called()

    def test_unsigned_transition_ends_at_38_and_excludes_suspended_releases(self):
        revision = "a" * 40
        tag = "windows-" + revision
        for minor in (32, 33, 34, 35, 36, 37, 38, 39, 99):
            with self.subTest(minor=minor):
                version = f"1.2.{minor}"
                asset = f"RustApps-{version}-x64.msi"
                path = self.root / asset
                path.write_bytes(b"abc")
                plan = dict(self.plan, version=version, repo="RustApps", commit=revision, tag=tag, asset=asset,
                            url=f"https://github.com/devnsanchez/RustApps/releases/download/{tag}/{asset}")
                proof = dict(ApprovedRevision=revision, Authenticode="NotSigned")
                self.assertEqual(bool(u.approved_unsigned_update(plan, path, proof, None)), minor in (32, 35, 36, 37, 38))
                plan["sha256"] = u.WITHDRAWN_RUSTAPPS["1.2.34"]
                self.assertFalse(u.approved_unsigned_update(plan, path, proof, None))

    def test_catalogue_requires_installed_worker_and_signed_proof_each_time(self):
        revision = "a" * 40
        version = "1.2.40"
        tag = f"windows-{revision}"
        asset = f"RustApps-{version}-x64.msi"
        path = self.root / asset
        path.write_bytes(b"abc")
        plan = dict(self.plan, version=version, repo="RustApps", commit=revision, tag=tag, asset=asset,
                    url=f"https://github.com/devnsanchez/RustApps/releases/download/{tag}/{asset}")
        proof = dict(ApprovedRevision=revision, Authenticode="NotSigned", SignedCatalogue="v1")
        with patch.object(u, "FROZEN", True), patch.object(u, "installed_suite_worker", return_value=Path(sys.executable)):
            self.assertTrue(u.approved_unsigned_update(plan, path, proof, proof))
            for changes in (dict(SignedCatalogue=""), dict(ApprovedRevision="b" * 40)):
                self.assertFalse(u.approved_unsigned_update(plan, path, dict(proof, **changes), None))
                self.assertFalse(u.approved_unsigned_update(plan, path, proof, dict(proof, **changes)))
            with patch.object(u, "installed_suite_worker", return_value=path):
                self.assertFalse(u.approved_unsigned_update(plan, path, proof, None))
        with patch.object(u, "FROZEN", False):
            self.assertFalse(u.approved_unsigned_update(plan, path, proof, None))

    def test_relocated_self_update_requires_the_installed_bytes_and_exact_layout(self):
        worker = "RustApps-Update.exe"
        origin = self.root / "installed" / worker
        copy = self.root / "RustApps-Update-42-1800000000000000000" / worker
        for path in (origin, copy):
            path.parent.mkdir()
            path.write_bytes(b"worker")
        with patch.object(u, "FROZEN", True), patch.object(u, "installed_suite_worker", return_value=origin), \
                patch.object(tempfile, "gettempdir", return_value=str(self.root)), \
                patch.object(sys, "executable", str(copy)), patch.object(sys, "argv", [worker, "--verify-self-copy"]), \
                patch.object(sys, "stdout", io.StringIO()) as out:
            u.main()
            self.assertEqual(out.getvalue(), "OK\n")
            self.assertTrue(u.trusted_self_worker())
            with patch.object(sys, "executable", str(origin)):
                self.assertFalse(u.trusted_self_worker(copy_only=True))
            for path in (self.root / worker, copy.with_name("other.exe"),
                         self.root / "outside" / copy.parent.name / worker):
                path.parent.mkdir(exist_ok=True, parents=True)
                path.write_bytes(b"worker")
                with patch.object(sys, "executable", str(path)):
                    self.assertFalse(u.trusted_self_worker())
            copy.write_bytes(b"bad")
            with self.assertRaises(RuntimeError):
                u.main()
            copy.write_bytes(b"worker")
            origin.write_bytes(b"changed")
            self.assertFalse(u.trusted_self_worker())
            origin.unlink()
            self.assertFalse(u.trusted_self_worker())
        self.install.assert_not_called()
        self.wait.assert_not_called()

    def test_diagnostics_do_not_expose_native_output(self):
        msi = self.mock_extraction()
        for marker, message in (("RUSTAPPS_DEFENDER_ALLOW", "menaces autorisées"),
                                ("RUSTAPPS_DEFENDER_DESTINATION", "dossier RustApps"),
                                ("RUSTAPPS_DEFENDER_PACKAGE", "cet installateur"),
                                ("RUSTAPPS_CATALOGUE", "catalogue signé")):
            self.run.side_effect = RuntimeError(f"private {marker} private")
            with self.subTest(marker=marker), self.assertRaisesRegex(RuntimeError, message) as error:
                u.scan_rustapps(self.plan, msi)
            self.assertNotIn("private", str(error.exception))
        self.install.assert_not_called()

    def test_temporary_msi_requires_reviewed_revision_and_identical_history(self):
        version = "1.2.15"
        tag = "windows-" + "7" * 40
        name = f"RustApps-{version}-x64.msi"
        url = f"https://github.com/devnsanchez/RustApps/releases/download/{tag}/{name}"
        self.plan.update(version=version, repo="RustApps", tag=tag, commit=tag[8:], asset=name, url=url)
        msi = self.mock_extraction()
        proof = dict(self.proof, Version=version, Hashes=self.expected_hashes(version),
                     Authenticode="NotSigned", ApprovedRevision=tag[8:])
        self.run.return_value = json.dumps(proof)
        self.assertEqual(u.scan_rustapps(self.plan, msi), proof)
        self.assertEqual(u.scan_rustapps(self.plan, msi, proof), proof)
        for extra in (dict(source="local-msi"), dict(size=1), dict(repo="other"), dict(tag="latest"),
                      dict(url="https://example.invalid"), dict(commit="0" * 40),
                      dict(asset="other.msi"), dict(native=False)):
            with self.subTest(extra=extra), self.assertRaisesRegex(RuntimeError, "Defender"):
                u.scan_rustapps(dict(self.plan, **extra), msi)
        for extra in (dict(Defender="alert"), dict(ApprovedRevision="3" * 40),
                      dict(SignerSHA256="a" * 64), dict(Authenticode="HashMismatch")):
            self.run.return_value = json.dumps(dict(proof, **extra))
            with self.subTest(extra=extra), self.assertRaisesRegex(RuntimeError, "Defender"):
                u.scan_rustapps(self.plan, msi)
        self.run.return_value = json.dumps(proof)
        for previous in (dict(proof, Authenticode="OK"), dict(proof, ApprovedRevision="b" * 40)):
            with self.assertRaisesRegex(RuntimeError, "Defender"):
                u.scan_rustapps(self.plan, msi, previous)
        self.install.assert_not_called()
        self.wait.assert_not_called()

    def test_verify_only_uses_native_policy_without_activation_or_profile_writes(self):
        key = "luma"
        offer = dict(self.plan, asset="RustPilot-luma-1.0.0-windows-x64.msi", version="1.0.0",
                     tag="windows-" + "3" * 40, commit="3" * 40)
        del offer["app"]
        with patch.object(u, "latest", return_value={}) as latest, \
             patch.object(u, "release", return_value=offer), \
             patch.object(u, "validate_installer", return_value="NotSigned") as check, \
             patch.object(u, "save") as save, patch.object(u, "window") as window, \
             patch.dict(os.environ, {}, clear=False), \
             patch.object(sys, "argv", ["worker", "--verify-official-only", key]), \
             patch.object(sys, "stdout", io.StringIO()) as out:
            os.environ.pop(u.BATCH_ENV, None)
            os.environ.pop("RUSTPILOT_UPDATE_STARTUP", None)
            u.main()
            reply = json.loads(out.getvalue())
            self.assertTrue(reply["verified"])
            self.assertFalse(reply["signed"] or reply["installed"])
            self.assertEqual((reply["size"], reply["sha256"]), (3, offer["sha256"]))
            latest.assert_called_once_with(key, record_limit=False)
            check.assert_called_once()
            self.assertFalse(check.call_args.args[1].exists())
            window.assert_not_called()
            save.assert_not_called()
        self.install.assert_not_called()
        self.wait.assert_not_called()
