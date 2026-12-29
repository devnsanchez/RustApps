#requires -Version 7.0
# Tests hors ligne de la politique. Ne demande jamais une signature.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'Signing.ps1')

function Assert-RustAppsRefusal([scriptblock]$Check, [string]$Expected) {
    try { & $Check } catch {
        if ($_.Exception.Message -notmatch $Expected) { throw }
        return
    }
    throw "Le refus attendu ne s'est pas produit ($Expected)."
}

$old = $env:RUSTAPPS_SIGNER_SHA256
try {
    $env:RUSTAPPS_SIGNER_SHA256 = $null
    Assert-RustAppsRefusal { Get-RustAppsSignerHash } 'Certificat public requis'
    Assert-RustAppsRefusal { & "$PSScriptRoot\Build-Update.ps1" } 'Certificat public requis'
    Assert-RustAppsRefusal { & "$PSScriptRoot\Installer.ps1" } 'Certificat public requis'
    # Témoin signé par Microsoft, indépendant de tout certificat RustApps.
    $sdk = Get-RustAppsSignTool
    $signature = Get-AuthenticodeSignature -LiteralPath $sdk
    $env:RUSTAPPS_SIGNER_SHA256 = Get-RustAppsCertificateHash $signature.SignerCertificate
    Assert-RustAppsSignature -Path $sdk
    $unsigned = Join-Path $PSScriptRoot '..\scripts\self-update.ps1'
    Assert-RustAppsRefusal { Assert-RustAppsSignature -Path $unsigned } 'Signature Authenticode'
    $env:RUSTAPPS_SIGNER_SHA256 = 'f' * 64
    Assert-RustAppsRefusal { Assert-RustAppsSignature -Path $sdk } 'Signature Authenticode'
    $env:RUSTAPPS_SIGNER_SHA256 = '0' * 64
    Assert-RustAppsRefusal { Get-RustAppsSignerHash } 'Certificat public requis'
    foreach ($name in 'Signing','Installer','Build-Update','Build-Pilot','Build-PrivateRelease','Test-Upgrade','Test-Release') {
        $tokens = $null
        $errors = $null
        [void][Management.Automation.Language.Parser]::ParseFile("$PSScriptRoot\$name.ps1",[ref]$tokens,[ref]$errors)
        if ($errors.Count) { throw "Syntaxe invalide dans $name.ps1" }
    }
    Write-Output 'Politique Authenticode vérifiée sans clé privée.'
} finally { $env:RUSTAPPS_SIGNER_SHA256 = $old }
