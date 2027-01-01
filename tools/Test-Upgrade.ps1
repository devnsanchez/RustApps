#requires -Version 7.4
# Uniquement sur un poste jetable GitHub. Aucun profil de l'utilisateur n'est utilisé.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'X64' -or
    $env:GITHUB_REPOSITORY -cne 'devnsanchez/RustApps' -or $env:GITHUB_REF -cne 'refs/heads/main' -or
    $env:EXPECTED -cnotmatch '\A[a-f0-9]{64}\z' -or $env:RUSTAPPS_DATA) { throw 'Poste de test GitHub requis.' }
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\RustApps'
$pilot = Join-Path $installDir 'RustPilot\rustpilot.exe'
$profileDir = Join-Path $env:LOCALAPPDATA 'RustApps'
$registry = 'HKCU:\Software\RustApps\Installer'
if ((Test-Path -LiteralPath $installDir) -or (Test-Path -LiteralPath $profileDir) -or
    (Test-Path -LiteralPath $registry)) { throw 'Poste déjà utilisé.' }
$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if ($version -notmatch '\A[0-9]+\.[0-9]+\.[0-9]+\z' -or $version -in '1.2.33','1.2.34' -or
    [version]$version -le [version]'1.2.36' -or $env:EXPECTED -in @(
        '86fb4c7eb535f5ffc558ae0b270a9afa8a6c5716d292fd8c5f827b9c28f44b9e',
        'a2397a69b8f57fbc6f1217020e2c15b8783b8ad629e454cc8a820fd4b538e6c7',
        'f227605f6d92ebee38c9b6a57cfd20ef6ae1e359d40da20785dab3f04b3d1b50',
        '4bd5c5d4880ca4fa70720e6210d6be82d61bcfd52b207e81c2b6c8f39e86d6e9',
        '1a00dd46f54aad34cd28ecc8c5ce94cc914f0a525b95d66f66e026caa71d1ef4',
        '7160fc0c6c90cec55a354a5408f9d27ef5bc45cc77b9f1f15f21a958f8c6d3c8'
    )) { throw 'Version ou empreinte non admissible.' }
$msi = Join-Path $env:RUNNER_TEMP 'candidate.msi'
. (Join-Path $PSScriptRoot 'Signing.ps1')
. (Join-Path $PSScriptRoot 'UpgradeChecks.ps1')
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
    '1.2.36' {
        $reference = Get-RustAppsBaseline1236
        $baselineHash = $reference.Sha256
        $baselineRevision = $reference.Revision
    }
    default { throw 'Version de départ inconnue.' }
}
if (!$fresh) {
    if (Test-Path -LiteralPath $baseline) { throw 'Destination déjà utilisée.' }
    Invoke-WebRequest -Uri "https://github.com/devnsanchez/RustApps/releases/download/windows-$baselineRevision/RustApps-$env:BASELINE-x64.msi" -OutFile $baseline
}

# Le MSI est verrouillé par Install-TestPackage. Le lecteur de la révision
# contrôlée extrait les sept fichiers sans charger le code du paquet candidat.
function Get-RustAppsUpgradeContent([string]$Path, [string]$ExpectedVersion) {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $db = $null
    try {
        $db = $installer.OpenDatabase($Path, 0)
        if ($db.SummaryInformation(0).Property(7) -cnotmatch '^x64;') { throw 'Architecture MSI incorrecte.' }
        $identity = @{
            ProductName='RustApps'; Manufacturer='RustApps'; ProductVersion=$ExpectedVersion
            UpgradeCode='{D5659D19-E1EC-4407-B0E6-CF8A8CF8FB78}'; MSIRESTARTMANAGERCONTROL='Disable'
        }
        foreach ($field in @($identity.Keys) + 'ProductCode') {
            $view = $db.OpenView("SELECT Value FROM Property WHERE Property='$field'")
            try {
                [void]$view.Execute()
                $value = $view.Fetch().StringData(1)
                if ($field -eq 'ProductCode') {
                    if ($value -notmatch '\A\{[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}\}\z') { throw 'ProductCode incorrect.' }
                    $code = $value
                } elseif ($value -cne $identity[$field]) { throw "Propriété incorrecte ($field)." }
            } finally { [void]$view.Close() }
        }
    } finally {
        if ($db) { [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($db) }
        [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($installer)
    }
    $directory = [IO.Directory]::CreateTempSubdirectory('RustApps-Signed-').FullName
    $reader = Join-Path $PSScriptRoot '..\pilot\tools\rustify_msi.py'
    $extract = @'
from pathlib import Path
import runpy, sys
runpy.run_path(sys.argv[1])["extract_rustapps"](Path(sys.argv[2]), Path(sys.argv[3]), sys.argv[4])
'@
    python -I -B -c $extract $reader $Path $directory $ExpectedVersion
    if ($LASTEXITCODE) { throw 'Extraction du MSI impossible.' }
    $hashes = @{}
    foreach ($relative in (Get-RustAppsBaseline1236).Files.Keys) {
        $file = Join-Path $directory ([IO.Path]::GetFileName($relative))
        if ($Path -ceq $msi -and [IO.Path]::GetExtension($file) -in '.exe','.ps1') {
            Assert-RustAppsSignature -Path $file
        }
        if ($relative.EndsWith('.exe')) {
            $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($file)
            if ($info.ProductName -cne 'RustApps' -or $info.ProductVersion -cne $ExpectedVersion -or
                $info.FileVersion -notin $ExpectedVersion,"$ExpectedVersion.0") { throw "Identité incorrecte ($relative)." }
        }
        $hashes[$relative] = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
        if ($Path -ceq $baseline -and $hashes[$relative] -cne $reference.Files[$relative]) {
            throw "Paquet de départ modifié ($relative)."
        }
    }
    return @{ProductCode=$code; Hashes=$hashes}
}

function Install-TestPackage([string]$Path, [string]$Digest, [string]$ExpectedVersion) {
    $content = $null
    $stream = [IO.File]::Open($Path, 'Open', 'Read', 'Read')
    try {
        if ((Get-FileHash -InputStream $stream).Hash -ne $Digest) { throw 'Empreinte MSI incohérente.' }
        if ($Path -ceq $msi) {
            Assert-RustAppsSignature -Path $Path
            $content = Get-RustAppsUpgradeContent $Path $ExpectedVersion
            if ($env:BASELINE -ceq '1.2.36' -and $content.ProductCode -eq $baselineProduct) {
                throw 'ProductCode réutilisé.'
            }
        } elseif ($ExpectedVersion -ceq '1.2.36') {
            if ($stream.Length -ne $reference.Bytes) { throw 'Taille du MSI historique incorrecte.' }
            $content = Get-RustAppsUpgradeContent $Path $ExpectedVersion
            $script:baselineProduct = $content.ProductCode
        }
        $argsMsi = @('/i', ('"' + $Path + '"'), '/qn', '/norestart', 'REBOOT=ReallySuppress', 'MSIRESTARTMANAGERCONTROL=Disable')
        $process = Start-Process -FilePath "$env:SystemRoot\System32\msiexec.exe" -ArgumentList $argsMsi -WindowStyle Hidden -Wait -PassThru
        if ($process.ExitCode -ne 0) { throw "Échec MSI $($process.ExitCode)" }
    } finally { $stream.Dispose() }
    if ((Get-ItemPropertyValue -LiteralPath $registry -Name Version) -ne $ExpectedVersion) { throw 'Registre MSI incohérent.' }
    if ($content) {
        Assert-RustAppsUpgradeFiles $installDir $content.Hashes
        $installer = New-Object -ComObject WindowsInstaller.Installer
        try {
            if ($installer.ProductState($content.ProductCode) -ne 5 -or
                $installer.ProductInfo($content.ProductCode, 'VersionString') -cne $ExpectedVersion) {
                throw 'Enregistrement Windows Installer incorrect.'
            }
            if ($Path -ceq $msi -and $env:BASELINE -ceq '1.2.36' -and $installer.ProductState($baselineProduct) -ne -1) {
                throw 'Ancien produit toujours enregistré après la migration.'
            }
        } finally { [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($installer) }
    }
    if ($Path -ne $baseline) {
        # Conserver la référence extraite du candidat signé, pas celle du disque installé.
        $script:candidateHashes = $content.Hashes.Clone()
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
$marker = Join-Path $profileDir 'test-profil.txt'
$proof = ''
if (!$fresh) {
    Install-TestPackage $baseline $baselineHash $env:BASELINE
    [void][IO.Directory]::CreateDirectory($profileDir)
    $proof = [guid]::NewGuid().ToString()
    Set-Content -LiteralPath $marker -Value $proof -NoNewline
}
# Passage manuel par Windows Installer. Aucun accord de confiance n’est
# demandé à l’ancien assistant non signé pour authentifier le nouvel éditeur.
Install-TestPackage $msi $env:EXPECTED $version
Assert-RustAppsUpgradeProfile $marker $fresh $proof
foreach ($id in 'luma','sillage','chroma') {
    $status = & $pilot status $id | ConvertFrom-Json
    if ($LASTEXITCODE -or $status.app -ne $id -or $status.running) { throw "État incorrect pour $id" }
    $null = & $pilot list $id state
    if ($LASTEXITCODE) { throw "Catalogue absent pour $id" }
    $p = & $pilot update $id --check | ConvertFrom-Json
    if ($LASTEXITCODE) { throw "Contrôle impossible pour $id" }
    Assert-RustAppsUpgradeOffer $id $p
    Write-Output "$($p.repo) $($p.version) $($p.sha256)"
}
$diagnostic = & cargo test --locked --release --bin rustpilot --manifest-path pilot/Cargo.toml --target-dir target/pilot-tests -- rustapps::tests::isolated_msi_diagnostic --ignored --exact --format pretty --color never
Assert-RustAppsUpgradeDiagnostic $LASTEXITCODE $diagnostic
$diagnostic
Assert-RustAppsUpgradeFiles $installDir $candidateHashes
Assert-RustAppsUpgradeProfile $marker $fresh $proof
$final = & $pilot status rustapps | ConvertFrom-Json
if ($LASTEXITCODE -or !$final.installed -or !$final.online -or $final.running) { throw 'État final non confirmé.' }
