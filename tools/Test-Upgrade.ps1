#requires -Version 7.4
# Uniquement sur un poste jetable GitHub. Aucun profil de l'utilisateur n'est utilisé.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:GITHUB_REPOSITORY -cne 'devnsanchez/RustApps' -or $env:GITHUB_REF -cne 'refs/heads/main' -or
    $env:EXPECTED -cnotmatch '^[a-f0-9]{64}$' -or $env:RUSTAPPS_DATA) { throw 'Poste de test GitHub requis.' }
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\RustApps'
$pilot = Join-Path $installDir 'RustPilot\rustpilot.exe'
$profile = Join-Path $env:LOCALAPPDATA 'RustApps'
$registry = 'HKCU:\Software\RustApps\Installer'
if ((Test-Path -LiteralPath $installDir) -or (Test-Path -LiteralPath $profile) -or
    (Test-Path -LiteralPath $registry)) { throw 'Poste déjà utilisé.' }
$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if ($version -notmatch '^\d+\.\d+\.\d+$' -or [version]$version -le [version]'1.2.7' -or $env:EXPECTED -in @(
        '86fb4c7eb535f5ffc558ae0b270a9afa8a6c5716d292fd8c5f827b9c28f44b9e',
        'a2397a69b8f57fbc6f1217020e2c15b8783b8ad629e454cc8a820fd4b538e6c7',
        'f227605f6d92ebee38c9b6a57cfd20ef6ae1e359d40da20785dab3f04b3d1b50',
        '4bd5c5d4880ca4fa70720e6210d6be82d61bcfd52b207e81c2b6c8f39e86d6e9'
    )) { throw 'Version ou empreinte non admissible.' }
$msi = Join-Path $env:RUNNER_TEMP 'candidate.msi'
. (Join-Path $PSScriptRoot 'Signing.ps1')
Assert-RustAppsSignature -Path $msi
$baseline = Join-Path $env:RUNNER_TEMP 'baseline.msi'
$fresh = $env:BASELINE -ceq 'fresh'
switch -CaseSensitive -Exact ($env:BASELINE) {
    'fresh' { Write-Output 'Installation neuve sans paquet historique.' }
    '1.2.1' {
        $baselineHash = '22c7950a4deddf37a6208afe6d57dc08e891303400b01e271f559a83f164b843'
        $baselineRevision = 'c096a6a7ac490efa639cdc013005a09a4f1203be'
    }
    '1.2.9' {
        $baselineHash = 'dfba37ee488e1fd0b8bb8eccf980f5da7714600bfaec48ed1a39dc4f6e308c4f'
        $baselineRevision = '855592f3259747ebf9c623b7db682ccd8e84352e'
    }
    default { throw 'Version de départ inconnue.' }
}
if (!$fresh) {
    Invoke-WebRequest -Uri "https://github.com/devnsanchez/RustApps/releases/download/windows-$baselineRevision/RustApps-$env:BASELINE-x64.msi" -OutFile $baseline
}
function Install-TestPackage([string]$Path, [string]$Digest, [string]$ExpectedVersion) {
    $stream = [IO.File]::Open($Path, 'Open', 'Read', 'Read')
    try {
        if ((Get-FileHash -InputStream $stream).Hash -ne $Digest) { throw 'Empreinte MSI incohérente.' }
        if ($Path -ne $baseline) { Assert-RustAppsSignature -Path $Path }
        $argsMsi = @('/i', ('"' + $Path + '"'), '/qn', '/norestart', 'REBOOT=ReallySuppress', 'MSIRESTARTMANAGERCONTROL=Disable')
        $process = Start-Process -FilePath "$env:SystemRoot\System32\msiexec.exe" -ArgumentList $argsMsi -WindowStyle Hidden -Wait -PassThru
        if ($process.ExitCode -ne 0) { throw "Échec MSI $($process.ExitCode)" }
    } finally { $stream.Dispose() }
    if ((Get-ItemPropertyValue -LiteralPath $registry -Name Version) -ne $ExpectedVersion) { throw 'Registre MSI incohérent.' }
    if ($Path -ne $baseline) {
        $license = Join-Path $installDir 'RustPilot\LICENSE.txt'
        if ((Get-FileHash -LiteralPath $license).Hash -ne (Get-FileHash -LiteralPath "$PSScriptRoot\..\LICENSE").Hash -or
            (Test-Path -LiteralPath (Join-Path $installDir 'RustPilot\MicrosoftEdgeWebview2Setup.exe'))) {
            throw 'Contenu de la mise à niveau non conforme.'
        }
        foreach ($file in 'RustApps.exe','rustapps-cli.exe','RustPilot\rustpilot.exe','RustPilot\RustApps-Update.exe','self-update.ps1') {
            Assert-RustAppsSignature -Path (Join-Path $installDir $file)
        }
    }
    $link = Join-Path ([Environment]::GetFolderPath('Programs')) 'RustApps.lnk'
    if (!(Test-Path -LiteralPath $link -PathType Leaf)) { throw 'Raccourci Démarrer absent.' }
    $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
    if ($shortcut.TargetPath -ne (Join-Path $installDir 'RustApps.exe') -or $shortcut.Arguments -or
        $shortcut.WorkingDirectory.TrimEnd('\') -ne $installDir) { throw 'Cible du raccourci incorrecte.' }
    $status = & $pilot status rustapps | ConvertFrom-Json
    if ($LASTEXITCODE -or !$status.installed -or $status.running -or !$status.online) { throw 'Installation incomplète.' }
    $catalog = & $pilot list rustapps state | ConvertFrom-Json
    if ($LASTEXITCODE -or $catalog.name -ne 'state') { throw 'Catalogue absent.' }
    $state = & $pilot rustapps state | ConvertFrom-Json
    if ($LASTEXITCODE -or $state.version -ne $ExpectedVersion) { throw 'CLI incohérente.' }
    Write-Output "RustApps $ExpectedVersion OK"
}
$marker = Join-Path $profile 'test-profil.txt'
if (!$fresh) {
    Install-TestPackage $baseline $baselineHash $env:BASELINE
    Set-Content -LiteralPath $marker -Value 'test' -NoNewline
}
Install-TestPackage $msi $env:EXPECTED $version
if (!$fresh -and (Get-Content -LiteralPath $marker -Raw) -ne 'test') { throw 'Profil non conservé.' }
if ($fresh -and (Test-Path -LiteralPath $marker)) { throw 'Fichier inattendu dans le profil neuf.' }
$repos = @{ luma='RustFlix'; sillage='RustChrome'; chroma='RustCore-Chroma' }
foreach ($id in $repos.Keys) {
    $status = & $pilot status $id | ConvertFrom-Json
    if ($LASTEXITCODE -or $status.app -ne $id -or $status.running) { throw "État incorrect pour $id" }
    $null = & $pilot list $id state
    if ($LASTEXITCODE) { throw "Catalogue absent pour $id" }
    $p = & $pilot update $id --check | ConvertFrom-Json
    if ($LASTEXITCODE) { throw "Contrôle impossible pour $id" }
    $repo = $repos[$id]
    $file = if ($id -eq 'sillage') { "RustChrome-Setup-$($p.version)-x64.exe" } else { "RustPilot-$id-$($p.version)-windows-x64.msi" }
    if ($p.app -cne $id -or $p.repo -cne $repo -or !$p.native -or $p.pending -or !$p.install -or
        $p.version -notmatch '^\d+\.\d+\.\d+$' -or $p.sha256 -cnotmatch '^[a-f0-9]{64}$' -or
        $p.commit -cnotmatch '^[a-f0-9]{40}$' -or $p.asset -cne $file -or
        $p.url -cne "https://github.com/devnsanchez/$repo/releases/download/windows-$($p.commit)/$file") {
        throw "Offre non conforme pour $id"
    }
    Write-Output "$repo $($p.version) $($p.sha256)"
}
cargo test --locked --release --manifest-path pilot/Cargo.toml --target-dir target/pilot-tests -- rustapps::tests::isolated_msi_diagnostic --ignored --exact
if ($LASTEXITCODE) { throw 'Diagnostic de démarrage en échec.' }
$final = & $pilot status rustapps | ConvertFrom-Json
if ($LASTEXITCODE -or !$final.installed -or !$final.online -or $final.running) { throw 'État final non confirmé.' }
