"""Vérification hors ligne des approbations avec deux clés RSA éphémères."""
import os
from pathlib import Path
import subprocess
import unittest


@unittest.skipUnless(os.name == "nt", "Windows PowerShell et CNG requis")
class SignedCatalogueTests(unittest.TestCase):
    def test_signed_approval_is_bound_to_the_exact_offer_and_validity_interval(self):
        source = Path(__file__).resolve().parents[1] / "tools/Test-SuiteApproval.ps1"
        shell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
        script = r"""
using namespace System.Security.Cryptography
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

# Extraire la fonction seule, sans executer le point d'entree du script.
$errors = $null
$ast = [Management.Automation.Language.Parser]::ParseFile($env:RP_SOURCE, [ref]$null, [ref]$errors)
if ($errors) { throw $errors[0] }
$functions = @($ast.EndBlock.Statements | Where-Object {
    $_ -is [Management.Automation.Language.FunctionDefinitionAst] -and $_.Name -ceq 'Assert-SuiteApproval'
})
if ($functions.Count -ne 1) { throw 'Expected one approval verifier.' }
$fn = $functions[0]
$pins = @($fn.Body.FindAll({
    param($node)
    $node -is [Management.Automation.Language.AssignmentStatementAst] -and
        $node.Left.Extent.Text -ceq '$publicKey'
}, $false))
if ($pins.Count -ne 1 -or $pins[0].Right.Extent.Text -cnotmatch "^'[A-Za-z0-9+/]+={0,2}'$") {
    throw 'Expected one literal public key.'
}

function New-Document([RSACng]$Signer, [string]$Body) {
    $bytes = [Text.Encoding]::ASCII.GetBytes($Body)
    $signature = $Signer.SignData($bytes, [HashAlgorithmName]::SHA256, [RSASignaturePadding]::Pss)
    return $Body + ' ' + [Convert]::ToBase64String($signature) + "`n"
}
function Assert-Rejected([string]$Case, [string]$Text, [string]$Offer, [long]$At) {
    try { $null = Assert-SuiteApproval -Identity $Offer -Document $Text -Now $At }
    catch { return }
    throw "Accepted an invalid approval ($Case)."
}

$trusted = [RSACng]::new(3072)
$foreign = [RSACng]::new(3072)
try {
    if (!$trusted.Key.IsEphemeral -or !$foreign.Key.IsEphemeral) { throw 'Expected ephemeral keys.' }
    # Substituer uniquement le litteral de cle publique dans la copie en memoire.
    $blob = $trusted.Key.Export([CngKeyBlobFormat]::GenericPublicBlob)
    $literal = $pins[0].Right.Extent
    $offset = $literal.StartOffset - $fn.Extent.StartOffset
    $code = $fn.Extent.Text.Remove($offset, $literal.Text.Length)
    . ([scriptblock]::Create($code.Insert($offset, "'" + [Convert]::ToBase64String($blob) + "'")))

    $fields = @('luma', 'RustFlix', '1.8.0', ('windows-' + 'a' * 40),
        'RustPilot-luma-1.8.0-windows-x64.msi', '50000', ('b' * 64))
    $offer = $fields -join ' '
    $issued = 1800000000L
    $expires = $issued + 90 * 86400
    $now = $issued + 100
    $body = "RustApps-v1 $offer $issued $expires"
    $valid = New-Document $trusted $body
    foreach ($at in $issued, $now, ($expires - 1)) {
        $result = Assert-SuiteApproval -Identity $offer -Document $valid -Now $at
        if ($result -isnot [string] -or $result -cne 'OK') { throw 'Expected exactly OK.' }
    }

    Assert-Rejected 'not yet issued' $valid $offer ($issued - 1)
    Assert-Rejected 'expired' $valid $offer $expires
    $long = New-Document $trusted "RustApps-v1 $offer $issued $($expires + 1)"
    Assert-Rejected 'over 90 days' $long $offer $now
    Assert-Rejected 'changed issue date' ($valid.Replace("$issued", "$($issued + 1)")) $offer $now
    Assert-Rejected 'changed expiry' ($valid.Replace("$expires", "$($expires - 1)")) $offer $now

    $changes = @('Luma', 'Rustflix', '1.8.1', ('windows-' + 'c' * 40),
        'RustPilot-luma-1.8.1-windows-x64.msi', '50001', ('d' * 64))
    for ($i = 0; $i -lt $fields.Count; $i++) {
        $other = $fields.Clone()
        $other[$i] = $changes[$i]
        $modified = $other -join ' '
        Assert-Rejected "wrong offer field $i" $valid $modified $now
        Assert-Rejected "modified signed field $i" ($valid.Replace($offer, $modified)) $modified $now
    }
    Assert-Rejected 'other key' (New-Document $foreign $body) $offer $now
    $sig = [Convert]::FromBase64String($valid.Substring($body.Length + 1))
    $sig[0] = $sig[0] -bxor 1
    Assert-Rejected 'changed signature' ($body + ' ' + [Convert]::ToBase64String($sig) + "`n") $offer $now

    # Signer aussi les formes non canoniques pour controler la syntaxe independamment de la signature.
    foreach ($invalid in "RustApps-v1  $offer $issued $expires", "RustApps-v1`t$offer $issued $expires",
        "RustApps-v1 $offer 0$issued $expires", "RustApps-v1 $offer $issued 0$expires",
        "rustapps-v1 $offer $issued $expires") {
        Assert-Rejected 'noncanonical signed body' (New-Document $trusted $invalid) $offer $now
    }
    $withoutLf = $valid.TrimEnd([char]10)
    Assert-Rejected 'missing LF' $withoutLf $offer $now
    Assert-Rejected 'CRLF' ($withoutLf + "`r`n") $offer $now
    Assert-Rejected 'extra LF' ($valid + "`n") $offer $now
    Assert-Rejected 'duplicate approval' ($valid + $valid) $offer $now
    Assert-Rejected 'leading BOM' ([string][char]0xfeff + $valid) $offer $now
    Assert-Rejected 'space in base64' ($valid.Insert($body.Length + 9, ' ')) $offer $now
    Assert-Rejected 'trailing space' ($withoutLf + " `n") $offer $now
    Write-Output 'verified'
} finally {
    $foreign.Dispose()
    $trusted.Dispose()
}
"""
        env = dict(SystemRoot=os.environ["SystemRoot"], RP_SOURCE=str(source),
                   PSModulePath=str(shell.parent / "Modules"))
        result = subprocess.run([shell, "-NoProfile", "-NonInteractive", "-Command", script],
                                env=env, stdin=subprocess.DEVNULL, capture_output=True,
                                timeout=45, creationflags=subprocess.CREATE_NO_WINDOW)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(), b"verified")
