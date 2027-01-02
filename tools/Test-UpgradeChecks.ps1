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

$report = @(
    'running 1 test'
    'test rustapps::tests::isolated_msi_diagnostic ... ok'
    'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 58 filtered out; finished in 12.35s'
)
Assert-RustAppsUpgradeDiagnostic 0 (@('') + $report + @(''))
Assert-UpgradeRefusal { Assert-RustAppsUpgradeDiagnostic 101 $report } 'Diagnostic'
Assert-UpgradeRefusal { Assert-RustAppsUpgradeDiagnostic $null $report } 'Diagnostic'
Assert-UpgradeRefusal { Assert-RustAppsUpgradeDiagnostic 0 @() } 'Diagnostic'
Assert-UpgradeRefusal { Assert-RustAppsUpgradeDiagnostic 0 ($report + $report) } 'Diagnostic'
Assert-UpgradeRefusal { Assert-RustAppsUpgradeDiagnostic 0 $report[0..1] } 'Diagnostic'
foreach ($change in @(
    @('running 1 test', 'running 0 tests'),
    @('isolated_msi_diagnostic', 'isolated_candidate_diagnostic'),
    @(' \.\.\. ok', ' ... ignored'),
    @('1 passed', '0 passed'),
    @('1 passed', '2 passed'),
    @('0 failed', '1 failed'),
    @('0 ignored', '1 ignored')
)) {
    $invalid = $report -creplace $change[0], $change[1]
    Assert-UpgradeRefusal { Assert-RustAppsUpgradeDiagnostic 0 $invalid } 'Diagnostic'
}

Assert-RustAppsSelfCopyResult 0 @('OK')
Assert-UpgradeRefusal { Assert-RustAppsSelfCopyResult 1 @('OK') } 'Copie temporaire'
Assert-UpgradeRefusal { Assert-RustAppsSelfCopyResult $null @('OK') } 'Copie temporaire'
Assert-UpgradeRefusal { Assert-RustAppsSelfCopyResult 0 @() } 'Copie temporaire'
Assert-UpgradeRefusal { Assert-RustAppsSelfCopyResult 0 @('OK','OK') } 'Copie temporaire'
Assert-UpgradeRefusal { Assert-RustAppsSelfCopyResult 0 @('ok') } 'Copie temporaire'

$reference = Get-RustAppsBaseline1239
$baselines = @((Get-RustAppsBaseline1236), (Get-RustAppsBaseline1237), (Get-RustAppsBaseline1238), $reference)
foreach ($baseline in $baselines) {
    if ($baseline.Files.Count -ne 7 -or $baseline.Revision -cnotmatch '\A[a-f0-9]{40}\z' -or
        $baseline.Sha256 -cnotmatch '\A[a-f0-9]{64}\z' -or $baseline.Bytes -le 0) {
        throw 'Référence de migration incomplète.'
    }
    foreach ($hash in $baseline.Files.Values) {
        if ($hash -cnotmatch '\A[0-9A-F]{64}\z') { throw 'Empreinte invalide.' }
    }
    if (Compare-Object @($baseline.Files.Keys) @($reference.Files.Keys) -CaseSensitive) {
        throw 'Fichiers des références de migration incompatibles.'
    }
}
foreach ($field in 'Revision', 'Sha256') {
    if (@($baselines | Select-Object -ExpandProperty $field -Unique).Count -ne $baselines.Count) {
        throw "Références de migration en double ($field)."
    }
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
    Assert-RustAppsUpgradeProfile $extra $true ''
    Assert-UpgradeRefusal { Assert-RustAppsUpgradeProfile $extra $false 'témoin' } 'Profil non conservé'
    [IO.File]::WriteAllText($extra, 'témoin')
    Assert-RustAppsUpgradeProfile $extra $false 'témoin'
    Assert-UpgradeRefusal { Assert-RustAppsUpgradeProfile $extra $true '' } 'profil neuf'
    [IO.File]::WriteAllText($extra, 'modifié')
    Assert-UpgradeRefusal { Assert-RustAppsUpgradeProfile $extra $false 'témoin' } 'Profil non conservé'
    [IO.File]::Delete($extra)
    [IO.File]::WriteAllText((Join-Path $pilotDir 'rustpilot.exe'), 'Témoin modifié après diagnostic')
    Assert-UpgradeRefusal { Assert-RustAppsUpgradeFiles $root $fixtures } 'modifié'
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
Write-Output "Diagnostic, profil, sept fichiers et quatre variantes d’offres vérifiés hors installation."
