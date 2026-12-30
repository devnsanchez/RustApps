#requires -Version 7.4
# Banc manuel pour le seul brouillon non signé de RustApps 1.2.14.
# Aucun réglage de sécurité, aucune publication et aucun poste local.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'X64' -or
    $env:GITHUB_REPOSITORY -cne 'devnsanchez/RustApps' -or $env:GITHUB_REF -cne 'refs/heads/main' -or
    $env:GITHUB_EVENT_NAME -cne 'workflow_dispatch' -or $env:GITHUB_SHA -cnotmatch '\A[a-f0-9]{40}\z' -or
    $env:GITHUB_WORKFLOW_REF -cne 'devnsanchez/RustApps/.github/workflows/qualifier-msi.yml@refs/heads/main' -or
    $env:EXPECTED -notmatch '\A[0-9a-f]{64}\z' -or $env:RUSTAPPS_DATA -or $env:GH_TOKEN -or $env:GITHUB_TOKEN) {
    throw 'Banc GitHub isolé requis, sans jeton ni profil personnalisé.'
}
$revision = git rev-parse HEAD
if ($LASTEXITCODE -or $revision -cne $env:GITHUB_SHA) { throw 'Révision incorrecte.' }
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\RustApps'
$pilot = Join-Path $installDir 'RustPilot\rustpilot.exe'
$profileDir = Join-Path $env:LOCALAPPDATA 'RustApps'
$registry = 'HKCU:\Software\RustApps\Installer'
if ((Test-Path -LiteralPath $installDir) -or (Test-Path -LiteralPath $profileDir) -or
    (Test-Path -LiteralPath $registry)) { throw 'Poste déjà utilisé.' }
$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if ($version -cne '1.2.14' -or $env:EXPECTED -in @(
        '86fb4c7eb535f5ffc558ae0b270a9afa8a6c5716d292fd8c5f827b9c28f44b9e',
        'a2397a69b8f57fbc6f1217020e2c15b8783b8ad629e454cc8a820fd4b538e6c7',
        'f227605f6d92ebee38c9b6a57cfd20ef6ae1e359d40da20785dab3f04b3d1b50',
        '4bd5c5d4880ca4fa70720e6210d6be82d61bcfd52b207e81c2b6c8f39e86d6e9'
    )) { throw 'Version ou empreinte non admissible.' }
$msi = Join-Path $env:RUNNER_TEMP 'RustApps-1.2.14-x64.msi'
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
    if (Test-Path -LiteralPath $baseline) { throw 'Destination déjà utilisée.' }
    Invoke-WebRequest -Uri "https://github.com/devnsanchez/RustApps/releases/download/windows-$baselineRevision/RustApps-$env:BASELINE-x64.msi" -OutFile $baseline
}

# Lire la base sans ouvrir de session d'installation. Le mode msiReadStreamBytes
# renvoie un caractère par octet. Écrire uniquement dans le dossier neuf du banc.
function Export-MsiStream($Database, [string]$Query, [string]$Destination) {
    $view = $Database.OpenView($Query)
    try {
        [void]$view.Execute()
        $row = $view.Fetch()
        if (!$row -or $row.DataSize(1) -le 0) { throw 'Flux MSI absent.' }
        $remaining = $row.DataSize(1)
        $output = [IO.File]::Open($Destination, 'CreateNew', 'Write', 'None')
        try {
            while ($remaining -gt 0) {
                $count = [Math]::Min(65536, $remaining)
                $chunk = $row.ReadStream(1, $count, 1)
                if ($chunk.Length -ne $count) { throw 'Flux MSI tronqué.' }
                $output.Write([Text.Encoding]::Latin1.GetBytes($chunk), 0, $count)
                $remaining -= $count
            }
        } finally { $output.Dispose() }
        if ($view.Fetch()) { throw 'Flux MSI ambigu.' }
    } finally { [void]$view.Close() }
}

function Get-PackageContent([string]$Path, [string]$ExpectedVersion, [hashtable]$Files) {
    $work = [IO.Directory]::CreateTempSubdirectory('RustApps-MSI-').FullName
    $payload = (New-Item -ItemType Directory -Path (Join-Path $work 'files')).FullName
    $cab = Join-Path $work 'cab1.cab'
    $icon = Join-Path $work 'RustApps.ico'
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $db = $null
    try {
        $db = $installer.OpenDatabase($Path, 0)
        if ($db.SummaryInformation(0).Property(7) -cnotmatch '^x64;') { throw 'Architecture MSI incorrecte.' }
        $identity = @{
            ProductName = 'RustApps'
            Manufacturer = 'RustApps'
            ProductVersion = $ExpectedVersion
            UpgradeCode = '{D5659D19-E1EC-4407-B0E6-CF8A8CF8FB78}'
            ARPPRODUCTICON = 'RustAppsIcon'
        }
        foreach ($key in $identity.Keys) {
            $view = $db.OpenView("SELECT Value FROM Property WHERE Property='$key'")
            try {
                [void]$view.Execute()
                $row = $view.Fetch()
                if (!$row -or $row.StringData(1) -cne $identity[$key]) { throw "Propriété incorrecte : $key." }
            } finally { [void]$view.Close() }
        }
        $view = $db.OpenView('SELECT `Name` FROM `_Tables` WHERE `Name`=''CustomAction''')
        try {
            [void]$view.Execute()
            if ($view.Fetch()) { throw 'Table CustomAction interdite.' }
        } finally { [void]$view.Close() }
        $view = $db.OpenView('SELECT `Shortcut`, `Directory_`, `Name`, `Target`, `Arguments`, `WkDir`, `Icon_` FROM `Shortcut`')
        try {
            [void]$view.Execute()
            $row = $view.Fetch()
            if (!$row -or $row.StringData(1) -cne 'StartApp' -or
                $row.StringData(2) -cne 'ProgramMenuFolder' -or $row.StringData(3) -cne 'RustApps' -or
                $row.StringData(4) -cne '[#DesktopExe]' -or $row.StringData(5) -or
                $row.StringData(6) -cne 'INSTALLFOLDER' -or $row.StringData(7) -cne 'RustAppsIcon' -or $view.Fetch()) {
                throw 'Raccourci du menu Démarrer incorrect.'
            }
        } finally { [void]$view.Close() }
        $view = $db.OpenView('SELECT Cabinet FROM Media')
        try {
            [void]$view.Execute()
            $row = $view.Fetch()
            if (!$row -or $row.StringData(1) -cne '#cab1.cab' -or $view.Fetch()) { throw 'Cabinet non conforme.' }
        } finally { [void]$view.Close() }
        $sizes = @{}
        $view = $db.OpenView('SELECT File, FileName, FileSize FROM File')
        try {
            [void]$view.Execute()
            while ($row = $view.Fetch()) {
                $id = $row.StringData(1)
                $name = ($row.StringData(2) -split '\|')[-1]
                if ($id -cnotin $Files.Keys -or $sizes.ContainsKey($id) -or $row.IntegerData(3) -le 0 -or
                    $name -cne [IO.Path]::GetFileName($Files[$id])) { throw 'Fichier MSI incorrect.' }
                $sizes[$id] = $row.IntegerData(3)
            }
            if ($sizes.Count -ne $Files.Count) { throw 'Table File incomplète.' }
        } finally { [void]$view.Close() }
        Export-MsiStream $db 'SELECT `Data` FROM `_Streams` WHERE `Name`=''cab1.cab''' $cab
        if ($ExpectedVersion -ceq $version) {
            Export-MsiStream $db 'SELECT `Data` FROM `Icon` WHERE `Name`=''RustAppsIcon''' $icon
            if ((Get-FileHash -LiteralPath $icon).Hash -ne (Get-FileHash -LiteralPath 'assets/RustApps.ico').Hash) {
                throw 'Icône du MSI différente de la révision testée.'
            }
        }
    } finally {
        if ($db) { [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($db) }
        [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($installer)
    }

    $expand = Join-Path $env:SystemRoot 'System32\expand.exe'
    $signature = Get-AuthenticodeSignature -LiteralPath $expand
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(?:^|, )O=Microsoft Corporation(?:,|$)') {
        throw 'Origine de expand.exe non confirmée.'
    }
    $null = & $expand $cab '-F:*' $payload
    if ($LASTEXITCODE -or @(Get-ChildItem -LiteralPath $payload -Force).Count -ne $Files.Count) {
        throw 'Extraction incomplète.'
    }
    $hashes = @{}
    foreach ($id in $Files.Keys) {
        $item = Get-Item -LiteralPath (Join-Path $payload $id) -Force
        if ($item.PSIsContainer -or $item.Name -cne $id -or $item.Length -ne $sizes[$id] -or
            ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "Entrée non conforme pour $id." }
        $hashes[$id] = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash
        if ($ExpectedVersion -ceq $version -and $Files[$id].EndsWith('.exe')) {
            $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($item.FullName)
            if ($info.FileVersion -notin @($version, "$version.0") -or $info.ProductName -cne 'RustApps' -or
                $info.ProductVersion -cne $version) { throw "Version incorrecte pour $id." }
        }
    }
    if ($ExpectedVersion -ceq $version) {
        $references = @{ RustAppsLicense='LICENSE'; UpdateScript='scripts/self-update.ps1' }
        $utf8 = [Text.UTF8Encoding]::new($false, $true)
        foreach ($id in $references.Keys) {
            $source = $utf8.GetString([IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $references[$id]).Path))
            $actual = $utf8.GetString([IO.File]::ReadAllBytes((Join-Path $payload $id)))
            if ($actual.Replace("`r`n", "`n") -cne $source.Replace("`r`n", "`n")) { throw "Source différente pour $id." }
        }
        $notices = Get-Content -LiteralPath (Join-Path $payload 'PilotNotices') -Raw
        if (!$notices.Contains('Bootloader Exception') -or !$notices.Contains('RustApps / THIRD_PARTY.md')) {
            throw 'Notices de distribution incomplètes.'
        }
    }
    return $hashes
}

function Install-TestPackage([string]$Path, [string]$Digest, [string]$ExpectedVersion) {
    $files = @{
        DesktopExe='RustApps.exe'; CliExe='rustapps-cli.exe'; UpdateScript='self-update.ps1'
        PilotExe='RustPilot\rustpilot.exe'; PilotWorker='RustPilot\RustApps-Update.exe'
        PilotNotices='RustPilot\Python-Tcl-Tk.txt'
    }
    $webview = 'RustPilot\MicrosoftEdgeWebview2Setup.exe'
    if ($ExpectedVersion -ceq $version) { $files.RustAppsLicense = 'RustPilot\LICENSE.txt' }
    else { $files.WebViewInstaller = $webview }
    $stream = [IO.File]::Open($Path, 'Open', 'Read', 'Read')
    try {
        if ((Get-FileHash -InputStream $stream -Algorithm SHA256).Hash -ne $Digest) { throw 'Empreinte MSI incohérente.' }
        $hashes = Get-PackageContent $Path $ExpectedVersion $files
        $argsMsi = @('/i', ('"' + $Path + '"'), '/qn', '/norestart', 'REBOOT=ReallySuppress', 'MSIRESTARTMANAGERCONTROL=Disable')
        $process = Start-Process -FilePath "$env:SystemRoot\System32\msiexec.exe" -ArgumentList $argsMsi -WindowStyle Hidden -Wait -PassThru
        if ($process.ExitCode -ne 0) { throw "Échec MSI $($process.ExitCode)" }
    } finally { $stream.Dispose() }
    if ((Get-ItemPropertyValue -LiteralPath $registry -Name Version) -ne $ExpectedVersion) { throw 'Registre MSI incohérent.' }
    if ($ExpectedVersion -ceq $version -and (Test-Path -LiteralPath (Join-Path $installDir $webview))) {
        throw 'Ancien installateur WebView encore présent.'
    }
    $installed = @(Get-ChildItem -LiteralPath $installDir -Recurse -Force -File)
    if ($installed.Count -ne $files.Count) { throw 'Inventaire installé inattendu.' }
    foreach ($id in $files.Keys) {
        $item = Get-Item -LiteralPath (Join-Path $installDir $files[$id]) -Force
        if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash -ne $hashes[$id]) {
            throw "Contenu installé différent pour $id."
        }
        Write-Output "$ExpectedVersion $id $($hashes[$id])"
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
if (!$fresh) {
    Install-TestPackage $baseline $baselineHash $env:BASELINE
    [void][IO.Directory]::CreateDirectory($profileDir)
    $proof = [guid]::NewGuid().ToString()
    Set-Content -LiteralPath $marker -Value $proof -NoNewline
}
Install-TestPackage $msi $env:EXPECTED $version
if (!$fresh -and (Get-Content -LiteralPath $marker -Raw) -cne $proof) { throw 'Profil non conservé.' }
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
$diagnostic = & cargo test --locked --release --manifest-path pilot/Cargo.toml --target-dir target/pilot-tests -- rustapps::tests::isolated_msi_diagnostic --ignored --exact
if ($LASTEXITCODE -or !($diagnostic -match 'test result: ok\. 1 passed; 0 failed;')) {
    throw 'Diagnostic de démarrage absent ou en échec.'
}
$diagnostic
$final = & $pilot status rustapps | ConvertFrom-Json
if ($LASTEXITCODE -or !$final.installed -or !$final.online -or $final.running) { throw 'État final non confirmé.' }
if (!$fresh -and (Get-Content -LiteralPath $marker -Raw) -cne $proof) { throw 'Profil modifié après diagnostic.' }
Write-Output "RustApps $version $env:BASELINE $revision $env:EXPECTED OK"
