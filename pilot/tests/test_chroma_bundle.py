"""Contrat du bundle Chroma et de l'ancien MSI. Aucun accès réseau, registre ou processus réel."""
from pathlib import Path
from dataclasses import replace
import sys
import tempfile
import unittest
from unittest.mock import MagicMock, Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import updater as u


VERSION = "1.0.4"
STEM = f"RustPilot-chroma-{VERSION}-windows-x64"
EXE, MSI = STEM + "-setup.exe", STEM + ".msi"
TAG = "windows-" + "c" * 40
BASE = "https://github.com/devnsanchez/RustCore-Chroma/releases/"
PUBLISHED = "2026-12-30T12:00:00Z"
SHA = "e" * 64
IDENTITY = "RustCore Chroma\nRustCore\n" + VERSION
RUN = u.run


def publication(*names):
    assets = [dict(name=name, state="uploaded", size=123, digest="sha256:" + SHA,
                   browser_download_url=BASE + "download/" + TAG + "/" + name) for name in names]
    return dict(tag_name=TAG, draft=False, prerelease=False, published_at=PUBLISHED, assets=assets)


class ChromaBundleTests(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.object(u, "CACHE", Path(self.enterContext(tempfile.TemporaryDirectory()))))
        self.enterContext(patch.object(u, "FROZEN", True))
        self.enterContext(patch.object(u, "system_powershell", return_value=Path("powershell.exe")))
        self.enterContext(patch.object(u.subprocess, "run", side_effect=AssertionError("Processus imprévu")))
        self.enterContext(patch.object(u, "request", side_effect=AssertionError("Réseau imprévu")))
        self.run = self.enterContext(patch.object(u, "run", side_effect=AssertionError("Commande imprévue")))
        self.plan = dict(u.release("chroma", publication(EXE)), app="chroma", before=None, running=False)

    def test_native_assets_and_ambiguity(self):
        for name in (EXE, MSI):
            plan = u.release("chroma", publication(name, "checksums.txt"))
            self.assertTrue(plan["native"])
            self.assertEqual((plan["version"], plan["asset"], plan["sha256"]), (VERSION, name, SHA))
        for names in ((EXE, MSI), (EXE, EXE), (EXE, STEM + ".zip"), (EXE, "other.EXE"),
                      (MSI, "other.MSI"), (STEM + ".exe",), ("../" + EXE,)):
            with self.subTest(names=names), self.assertRaises(RuntimeError):
                u.release("chroma", publication(*names))
        with self.assertRaises(RuntimeError):
            u.release("luma", publication(EXE.replace("chroma", "luma")))

    def test_html_fallback_rejects_mixed_assets(self):
        fragment = BASE + "expanded_assets/" + TAG
        header = f'<relative-time datetime="{PUBLISHED}"><include-fragment src="{fragment}">'
        for names in ((EXE,), (EXE, "other.MSI")):
            listing = "".join(f'<li><a href="{a["browser_download_url"].removeprefix("https://github.com")}">'
                              f'</a><span>{a["digest"]}</span></li>'
                              for a in publication(*names)["assets"])
            responses = []
            for url, body in ((BASE + "tag/" + TAG, header), (fragment, listing), ("", "")):
                response = MagicMock()
                response.__enter__.return_value = response
                response.geturl.return_value = url
                response.read.return_value = body.encode()
                response.headers = {"Content-Length": "123"}
                responses.append(response)
            with patch.object(u, "request", side_effect=responses):
                if len(names) == 1:
                    self.assertEqual(u.public_release("chroma"), publication(EXE))
                else:
                    with self.assertRaisesRegex(RuntimeError, "ambigu"):
                        u.public_release("chroma")

    def test_exe_requires_signature_even_for_an_old_development_version(self):
        with patch.object(u, "verify_official_installer") as legacy, \
             patch.dict(u.os.environ, RUSTSUITE_SIGNER_SHA256="f" * 64):
            for frozen, version in ((True, VERSION), (False, "0.0.1")):
                for invalid in ("UnknownError", "", "OK\nunexpected"):
                    self.run.side_effect = [invalid]
                    with patch.object(u, "FROZEN", frozen), self.assertRaisesRegex(RuntimeError, "Authenticode"):
                        u.validate_installer(dict(self.plan, version=version), Path(EXE.replace(VERSION, version)))
            legacy.assert_not_called()
        with patch.object(u, "FROZEN", False), patch.dict(u.os.environ, RUSTSUITE_SIGNER_SHA256="f" * 64), \
             self.assertRaisesRegex(RuntimeError, "hors de la liste"):
            self.run.side_effect = ["NotSigned"]
            u.validate_installer(dict(self.plan, version="0.0.1"), Path(EXE.replace(VERSION, "0.0.1")))

    def test_verified_unsigned_bundle_requires_exact_release_and_rechecks_bytes(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        worker = root / "RustApps-Update.exe"
        worker.write_bytes(b"fixture")
        self.enterContext(patch.object(sys, "executable", str(worker)))
        self.enterContext(patch.object(u, "installed_suite_worker", return_value=worker))
        pin = u.OFFICIAL_CHROMA_BUNDLE
        self.assertRegex(pin.tag, r"^windows-[0-9a-f]{40}$")
        self.assertRegex(pin.sha256, r"^[0-9a-f]{64}$")
        self.assertTrue(0 < pin.size <= u.MAX_PACKAGE)
        path = root / pin.asset
        path.write_bytes(b"synthetic bundle")
        pin = replace(pin, sha256=u.digest(path), size=path.stat().st_size)
        self.enterContext(patch.object(u, "OFFICIAL_CHROMA_BUNDLE", pin))
        plan = dict(app="chroma", repo=pin.repo, tag=pin.tag, version=pin.version, native=True,
                    commit=pin.tag.removeprefix("windows-"), asset=pin.asset, sha256=pin.sha256, size=pin.size,
                    url=f"{BASE}download/{pin.tag}/{pin.asset}")
        identity = "RustCore Chroma\nRustCore\n" + pin.version
        self.run.side_effect = ["NotSigned", identity]
        self.assertEqual(u.validate_installer(plan, path), "NotSigned")
        for field in ("version", "repo", "tag", "commit", "asset", "url", "size", "sha256", "native"):
            self.run.side_effect = ["NotSigned"]
            with self.subTest(field=field), self.assertRaises(RuntimeError):
                u.validate_installer(dict(plan, **{field: str(plan[field]) + "x"}), path)
        for invalid in ("NotTrusted", "NotSigned\nOK", "HashMismatch", ""):
            self.run.side_effect = [invalid]
            with self.subTest(result=invalid), self.assertRaises(RuntimeError):
                u.validate_installer(plan, path)
        self.run.side_effect = ["NotSigned"]
        with patch.object(u, "FROZEN", False), patch.dict(u.os.environ, RUSTSUITE_SIGNER_SHA256="f" * 64), \
             self.assertRaises(RuntimeError):
            u.validate_installer(plan, path)
        path.write_bytes(b"synthetic change")
        self.run.side_effect = ["NotSigned"]
        with patch.object(u, "registration", return_value=None), patch.object(u, "launch_installer") as launch:
            with self.assertRaises(RuntimeError):
                u.install_native(plan, path)
            launch.assert_not_called()

    def test_signed_bundle_checks_product_manufacturer_and_version(self):
        for identity in (IDENTITY, IDENTITY + ".0"):
            self.run.side_effect = ["OK", identity]
            self.assertEqual(u.validate_installer(self.plan, Path(EXE)), "Valid")
            command = self.run.call_args.args[-1]
            for field in ("ProductName", "CompanyName", "ProductVersion"):
                self.assertIn(field, command)
        for invalid in ("Other\nRustCore\n" + VERSION, IDENTITY.replace("\nRustCore\n", "\nOther\n"),
                        IDENTITY + ".1", IDENTITY + "\nextra", VERSION):
            self.run.side_effect = ["OK", invalid]
            with self.assertRaisesRegex(RuntimeError, "Produit ou version"):
                u.validate_installer(self.plan, Path(EXE))

    def test_legacy_msi_identity_registration_and_install(self):
        registry = MagicMock()
        registry.QueryValueEx.return_value = (VERSION, 1)
        with patch.dict(sys.modules, winreg=registry):
            self.assertEqual(u.registration("chroma"), VERSION)
            registry.OpenKey.assert_called_once_with(registry.HKEY_CURRENT_USER, r"Software\RustCore\Chroma\Installer")
            self.assertEqual(registry.QueryValueEx.call_args.args[-1], "Version")
        plan = dict(self.plan, asset=MSI)
        self.run.side_effect = ["OK", "{4014704B-0101-4E68-A283-F7B91861CDC1}\n" + VERSION, ""]
        self.assertEqual(u.validate_installer(plan, Path(MSI)), "Valid")
        self.assertIn("UpgradeCode", self.run.call_args.args[-1])
        with patch.object(u, "plain"), patch.object(u, "digest", return_value=None), \
             patch.object(u, "status", return_value={"running": False}):
            u.launch_installer(plan, Path(MSI), None)
        args = self.run.call_args.args
        self.assertEqual(args[0].name, "msiexec.exe")
        self.assertEqual(args[1:5], ("/i", Path(MSI), "/qn", "/norestart"))
        self.assertIn("MSIRESTARTMANAGERCONTROL=Disable", args)

    def test_upgrade_waits_for_manual_exit_then_rechecks_and_records(self):
        plan = dict(self.plan, running=True, close_pid=42, before="a" * 64, disk_version="1.0.3")
        cancel = Mock()
        cancel.is_set.return_value = cancel.wait.return_value = False
        self.run.side_effect = ["f" * 64, "OK", IDENTITY, "OK", ""]
        folder = Path("simulated")
        states = [{"running": True, "pid": 42}, {"running": False}, {"running": False}]
        with patch.object(u, "download"), patch.object(u, "locked_installer") as locked, \
             patch.object(u, "occupied", return_value=False), patch.object(u, "check_space"), \
             patch.object(u, "status", side_effect=states), patch.object(u, "request_exit") as close, \
             patch.object(u, "reopen") as reopen, patch.object(u, "registration", side_effect=["1.0.3", VERSION]), \
             patch.object(u, "disk_version", side_effect=["1.0.3", VERSION + ".0"]), patch.object(u, "plain"), \
             patch.object(u, "digest", side_effect=[plan["before"], "b" * 64, "b" * 64]), \
             patch.object(Path, "is_file", return_value=True), patch.object(u, "save") as save, \
             patch.dict(u.os.environ, RUSTPILOT_CLOSED_ONLY=""):
            u.native_update(plan, folder, Mock(), cancel, False)
        close.assert_not_called()
        reopen.assert_not_called()
        locked.assert_called_once_with(folder / EXE, SHA)
        self.assertIn("Get-AuthenticodeSignature", self.run.call_args_list[-2].args[-1])
        self.run.assert_called_with(folder / EXE, "/quiet", "/norestart", cwd=folder, timeout=900, installer="chroma")
        self.assertEqual(save.call_args.args[0], u.CACHE / "chroma/installed.json")
        self.assertEqual(save.call_args.args[1]["asset_sha256"], SHA)
        self.assertFalse(u.newer("chroma", plan, VERSION, save.call_args.args[1], "b" * 64))

    def test_bundle_failure_does_not_trigger_msi_retry(self):
        with patch.object(u.subprocess, "run", return_value=Mock(returncode=1618)) as process, \
             patch.object(u, "run", RUN), patch.object(u, "verify_suite_publisher", return_value="Valid"), \
             patch.object(u, "registration", return_value=None), patch.object(u, "plain"), \
             patch.object(u, "digest", return_value=None), patch.object(u, "status", return_value={"running": False}), \
             patch.object(u.time, "sleep") as sleep, self.assertRaises(u.InstallerError) as error:
            u.install_native(self.plan, Path(EXE))
        self.assertFalse(error.exception.msi)
        self.assertTrue(error.exception.bundle)
        process.assert_called_once()
        sleep.assert_not_called()

    def test_unsigned_or_reopened_at_last_check_cannot_install(self):
        self.run.side_effect = ["NotSigned"]
        with patch.object(u, "registration", return_value=None), patch.object(u, "launch_installer") as launch:
            with self.assertRaisesRegex(RuntimeError, "Installateur non signé " + VERSION):
                u.install_native(self.plan, Path(EXE))
            launch.assert_not_called()
        self.run.reset_mock()
        with patch.object(u, "plain"), patch.object(u, "status", return_value={"running": True}), \
             self.assertRaisesRegex(RuntimeError, "rouverte"):
            u.launch_installer(self.plan, Path(EXE), None)
        self.run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
