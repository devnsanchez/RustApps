#requires -Version 7.4
# Tests hors ligne sur des fichiers texte. Ne lance ni programme de la suite ni MSI.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'UpgradeChecks.ps1')

function Assert-UpgradeRefusal([scriptblock]$Test, [string]$Expected) {
    try { & $Test } catch {
        if ($_.Exception.Message -notmatch $Expected) { throw }
        return
    }
    throw "Refus attendu ($Expected)."
}

$reference = Get-RustAppsBaseline1236
if ($reference.Files.Count -ne 7 -or $reference.Revision -cnotmatch '\A[a-f0-9]{40}\z' -or
    $reference.Sha256 -cnotmatch '\A[a-f0-9]{64}\z' -or $reference.Bytes -le 0) {
    throw 'Référence 1.2.36 incomplète.'
}
$root = [IO.Directory]::CreateTempSubdirectory('RustApps-Proof-').FullName
$pilotDir = Join-Path $root 'RustPilot'
$fixtures = @{}
$extra = Join-Path $root 'autre.txt'
try {
    [void][IO.Directory]::CreateDirectory($pilotDir)
    foreach ($name in $reference.Files.Keys) {
        if ($reference.Files[$name] -cnotmatch '\A[0-9A-F]{64}\z') { throw 'Empreinte invalide.' }
        $path = Join-Path $root $name
        [IO.File]::WriteAllText($path, "Témoin $name")
        $fixtures[$name] = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
    }
    Assert-RustAppsUpgradeFiles $root $fixtures
    foreach ($name in $fixtures.Keys) {
        $altered = $fixtures.Clone()
        $altered[$name] = '0' * 64
        Assert-UpgradeRefusal { Assert-RustAppsUpgradeFiles $root $altered } 'modifié'
    }
    [IO.File]::WriteAllText($extra, 'Témoin en trop')
    Assert-UpgradeRefusal { Assert-RustAppsUpgradeFiles $root $fixtures } 'Sept fichiers'
    [IO.File]::Delete($extra)
    [IO.File]::Delete((Join-Path $pilotDir 'LICENSE.txt'))
    Assert-UpgradeRefusal { Assert-RustAppsUpgradeFiles $root $fixtures } 'Sept fichiers'
} finally {
    [IO.File]::Delete($extra)
    foreach ($name in $fixtures.Keys) { [IO.File]::Delete((Join-Path $root $name)) }
    [IO.Directory]::Delete($pilotDir)
    [IO.Directory]::Delete($root)
}

$offer = @{
    native=$true; install=$true; pending=$false; current=$false; version='1.1.0'
    size=[long]42; sha256='a'*64; commit='b'*40
}
$offer.tag = "windows-$($offer.commit)"
foreach ($case in @(
    @('chroma','RustCore-Chroma','RustPilot-chroma-1.1.0-windows-x64-setup.exe'),
    @('chroma','RustCore-Chroma','RustPilot-chroma-1.1.0-windows-x64.msi'),
    @('sillage','RustChrome','RustChrome-Setup-1.1.0-x64.exe'),
    @('luma','RustFlix','RustPilot-luma-1.1.0-windows-x64.msi')
)) {
    $offer.app, $offer.repo, $offer.asset = $case
    $offer.url = "https://github.com/devnsanchez/$($offer.repo)/releases/download/$($offer.tag)/$($offer.asset)"
    Assert-RustAppsUpgradeOffer $offer.app ([pscustomobject]$offer)
    foreach ($key in 'app','repo','tag','url','commit','version','sha256','size','native','pending','current','install') {
        $invalid = $offer.Clone()
        $invalid[$key] = 'incorrect'
        Assert-UpgradeRefusal { Assert-RustAppsUpgradeOffer $offer.app ([pscustomobject]$invalid) } 'Offre non conforme'
    }
    $invalid = $offer.Clone()
    $invalid.asset += '.exe'
    $invalid.url += '.exe'
    Assert-UpgradeRefusal { Assert-RustAppsUpgradeOffer $offer.app ([pscustomobject]$invalid) } 'Offre non conforme'
}
Write-Output "Sept fichiers et quatre variantes d’offres vérifiés hors installation."
