#requires -Version 7.4
# Banc manuel pour le seul brouillon non signé de RustApps 1.2.41.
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
if ($version -cne '1.2.41' -or $env:EXPECTED -in @(
        '86fb4c7eb535f5ffc558ae0b270a9afa8a6c5716d292fd8c5f827b9c28f44b9e',
        'a2397a69b8f57fbc6f1217020e2c15b8783b8ad629e454cc8a820fd4b538e6c7',
        'f227605f6d92ebee38c9b6a57cfd20ef6ae1e359d40da20785dab3f04b3d1b50',
        '4bd5c5d4880ca4fa70720e6210d6be82d61bcfd52b207e81c2b6c8f39e86d6e9',
        '1a00dd46f54aad34cd28ecc8c5ce94cc914f0a525b95d66f66e026caa71d1ef4',
        '7160fc0c6c90cec55a354a5408f9d27ef5bc45cc77b9f1f15f21a958f8c6d3c8'
    )) { throw 'Version ou empreinte non admissible.' }
. (Join-Path $PSScriptRoot 'UpgradeChecks.ps1')
$msi = Join-Path $env:RUNNER_TEMP 'RustApps-1.2.41-x64.msi'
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
    '1.2.14' {
        $baselineHash = 'cd5a2023b5eeabbaeccd762ce5505f6122be14ee653e1b9caf474b4f1252a4ca'
        $baselineRevision = 'c8a893f3b27841f93a95984e66c9d2e9c9de87f8'
    }
    '1.2.15' {
        $baselineHash = '14a645da41aeac4fb5c19908ed20edd8805be24fd983a6db5278c4a1b6ef4e0c'
        $baselineRevision = '41a28ec87fe4912e2bd4b1c5b9a68dd24727a1f9'
    }
    '1.2.20' {
        $baselineHash = '952c85502995f88ae00f5df15bdf09d3f4d43b474e178b14c54b852a30879c85'
        $baselineRevision = '884b2a6efcc22ee514ef285dc6bfbd1a7212c3c9'
    }
    '1.2.22' {
        $baselineHash = '681f1ad07d702ddd5197a0b1bb8b4d3bfad049513e148add5240d37a7f14af4e'
        $baselineRevision = '1bc39acc753a6e34ef0762e5d915bad78767107f'
    }
    '1.2.21' {
        $baselineHash = '8ba2eb1d8480413352698822067a94b9f863a76c7f948ff2a85c052597952349'
        $baselineRevision = 'b5d6a3824a081d03accd4e08fb9b7d35f7d22225'
    }
    '1.2.23' {
        $baselineHash = 'e0201d6a3916589eb59282ceac15086bd2f1cc60f8d794fc1134a133882a58e8'
        $baselineRevision = '1cbba06e8889f31bedd1951d81fcb8ac5bac15c9'
    }
    '1.2.24' {
        $baselineHash = '57591e03a23a81071314072b06fd03737c93cf4943dc8fca9a7cac15e038e684'
        $baselineRevision = 'b19a8e7a6414fdcce999e069966dec19815e2834'
    }
    '1.2.25' {
        $baselineHash = 'a812b9e50c04613cd67c71dcce761a8df2176f63e85c230a024ee673b4e906cf'
        $baselineRevision = '1a0b9edd7edfc14202256fcbe85f40435e175054'
    }
    '1.2.26' {
        $baselineHash = 'd5c3d5f98d912a39cdce05d81732637bc7bd5dde6d402fbfeb7d588e3dc8ce78'
        $baselineRevision = '8f5e5413fd0e3976eedfb66311181e468441cc1c'
    }
    '1.2.27' {
        $baselineHash = 'f8d872649005d51fcc17289b88c6e398393a137fdfa141107acaeb0a1ca79ed8'
        $baselineRevision = 'ccce7e57f040571e983f598d2dfa0da88cb2ef4c'
    }
    '1.2.28' {
        $baselineHash = '6fbb8115bbf909d22ad8c54b4e570bcd6413c1c183af0ba05c666e5f86c53dd6'
        $baselineRevision = '691bb74eaf1d16755fb6bf72b066c77cbb536a24'
    }
    '1.2.29' {
        $baselineHash = 'a7f2666356320b5a1e1bf2f75de4ee73c7dd26a55bb5c02b251169501e62e636'
        $baselineRevision = '4bc0325d17f5d1cf7f6af1ab489feaf548ffd44c'
    }
    '1.2.30' {
        $baselineHash = 'bc7389a52ca040f2050669c0556b19115393192cd487cb401fa912dfb0788aec'
        $baselineRevision = '48b7106bdfeaf98b3a8a6c489be211a621000b7a'
    }
    '1.2.31' {
        $baselineHash = '449fb790c78d18832509ab9d23aa104253b480bf7e24789cde8e6ad4aa7516f3'
        $baselineRevision = '2146649f6a612eef2936d072dc59b553801a8a2d'
    }
    '1.2.32' {
        $baselineHash = '796e3db8f1bd2aabd05aaacc0737ec8a4dc64ba4688b7dbc1c6cbecc1e0c822c'
        $baselineRevision = '4bd3285ee4ab8b8d931d4730fd8a7c03b67f68c1'
    }
    '1.2.35' {
        $baselineHash = 'dd673fe526ca54468970914fd4283b1bd56f9d1671887b2c2f597346725c8247'
        $baselineRevision = 'c3b69337cfcb90d3c72f8dccaecfbf89e6430ab5'
    }
    '1.2.36' {
        $reference = Get-RustAppsBaseline1236
        $baselineHash = $reference.Sha256
        $baselineRevision = $reference.Revision
    }
    '1.2.37' {
        $reference = Get-RustAppsBaseline1237
        $baselineHash = $reference.Sha256
        $baselineRevision = $reference.Revision
    }
    '1.2.38' {
        $reference = Get-RustAppsBaseline1238
        $baselineHash = $reference.Sha256
        $baselineRevision = $reference.Revision
    }
    '1.2.39' {
        $reference = Get-RustAppsBaseline1239
        $baselineHash = $reference.Sha256
        $baselineRevision = $reference.Revision
    }
    '1.2.40' {
        $reference = Get-RustAppsBaseline1240
        $baselineHash = $reference.Sha256
        $baselineRevision = $reference.Revision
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
        $view = $db.OpenView("SELECT Value FROM Property WHERE Property='ProductCode'")
        try {
            [void]$view.Execute()
            $code = $view.Fetch().StringData(1)
            if ($code -notmatch '\A\{[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}\}\z') {
                throw 'ProductCode absent ou incorrect.'
            }
        } finally { [void]$view.Close() }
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
        if ($Files.ContainsKey('RustAppsLicense') -and $Files[$id].EndsWith('.exe')) {
            $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($item.FullName)
            if ($info.FileVersion -notin @($ExpectedVersion, "$ExpectedVersion.0") -or $info.ProductName -cne 'RustApps' -or
                $info.ProductVersion -cne $ExpectedVersion) { throw "Version incorrecte pour $id." }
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
    return @{ ProductCode=$code; Hashes=$hashes }
}

function Install-TestPackage([string]$Path, [string]$Digest, [string]$ExpectedVersion) {
    $files = @{
        DesktopExe='RustApps.exe'; CliExe='rustapps-cli.exe'; UpdateScript='self-update.ps1'
        PilotExe='RustPilot\rustpilot.exe'; PilotWorker='RustPilot\RustApps-Update.exe'
        PilotNotices='RustPilot\Python-Tcl-Tk.txt'
    }
    $webview = 'RustPilot\MicrosoftEdgeWebview2Setup.exe'
    if ($ExpectedVersion -in '1.2.1', '1.2.9') { $files.WebViewInstaller = $webview }
    else { $files.RustAppsLicense = 'RustPilot\LICENSE.txt' }
    $stream = [IO.File]::Open($Path, 'Open', 'Read', 'Read')
    try {
        if ((Get-FileHash -InputStream $stream -Algorithm SHA256).Hash -ne $Digest) { throw 'Empreinte MSI incohérente.' }
        $content = Get-PackageContent $Path $ExpectedVersion $files
        $hashes = $content.Hashes
        if ($ExpectedVersion -cin '1.2.36','1.2.37','1.2.38','1.2.39','1.2.40') {
            if ($stream.Length -ne $reference.Bytes) { throw "Taille du MSI $ExpectedVersion incorrecte." }
            foreach ($id in $files.Keys) {
                if ($hashes[$id] -cne $reference.Files[$files[$id]]) { throw "Contenu $ExpectedVersion incorrect pour $id." }
            }
        }
        if ($ExpectedVersion -ne $version) { $script:baselineProduct = $content.ProductCode }
        elseif (!$fresh -and $content.ProductCode -eq $baselineProduct) { throw 'ProductCode réutilisé.' }
        $argsMsi = @('/i', ('"' + $Path + '"'), '/qn', '/norestart', 'REBOOT=ReallySuppress', 'MSIRESTARTMANAGERCONTROL=Disable')
        $process = Start-Process -FilePath "$env:SystemRoot\System32\msiexec.exe" -ArgumentList $argsMsi -WindowStyle Hidden -Wait -PassThru
        if ($process.ExitCode -ne 0) { throw "Échec MSI $($process.ExitCode)" }
    } finally { $stream.Dispose() }
    # 5 = installé pour ce compte, -1 = produit inconnu de Windows Installer.
    # Vérifier la suppression réelle de la version de départ avant le diagnostic.
    $installer = New-Object -ComObject WindowsInstaller.Installer
    try {
        if ($installer.ProductState($content.ProductCode) -ne 5 -or
            $installer.ProductInfo($content.ProductCode, 'VersionString') -cne $ExpectedVersion) {
            throw 'Enregistrement Windows Installer incorrect.'
        }
        if ($ExpectedVersion -ceq $version -and !$fresh -and $installer.ProductState($baselineProduct) -ne -1) {
            throw 'Ancien produit toujours enregistré après la mise à niveau.'
        }
    } finally { [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($installer) }
    if ((Get-ItemPropertyValue -LiteralPath $registry -Name Version) -ne $ExpectedVersion) { throw 'Registre MSI incohérent.' }
    if ($files.ContainsKey('RustAppsLicense') -and (Test-Path -LiteralPath (Join-Path $installDir $webview))) {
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
    if ($ExpectedVersion -ceq $version) {
        $script:candidateHashes = @{}
        foreach ($id in $files.Keys) { $script:candidateHashes[$files[$id]] = $hashes[$id] }
        Assert-RustAppsUpgradeFiles $installDir $candidateHashes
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
Install-TestPackage $msi $env:EXPECTED $version
Assert-RustAppsUpgradeProfile $marker $fresh $proof
# Les neuf installateurs publics et le MSI testé sont verrouillés indépendamment.
# Chaque job consulte les trois dépôts renommés. Le worker télécharge et vérifie
# chaque paquet sans l'installer.
$packages = [ordered]@{
    aurora = @{
        baseline='1.2.21'; repo='RustSteam'; version='1.0.11'; tag='windows-054a15e407840f7af3ef1d10ae6868ae105cdbaa'
        asset='RustPilot-aurora-1.0.11-windows-x64.msi'; size=23871488
        sha256='6062b72886c0440073279457d376249c42254499f22710c3a2f65f1e1235b57e'
    }
    rustrecord = @{
        baseline='1.2.22'; repo='RustRecord'; version='0.3.0'; tag='v0.3.0'
        asset='RustRecord-0.3.0-x64.msi'; size=3162112
        sha256='863c4b900a1c912721c64990a758fa321d3e6dc7cf75cf5a0c46e641d19715a0'
    }
    rustify = @{
        baseline='fresh'; repo='RustIfy'; version='1.1.1'; tag='v1.1.1'
        asset='RustIfy-v1.1.1-x86_64-pc-windows-msvc.msi'; size=22483099
        sha256='cd64487a8727c93a41a4e3b418ba929fd28b22d140e7cdb3b17bd9c3488a553e'
    }
    dorion = @{
        baseline='1.2.23'; repo='RustCord'; version='7.1.14'; tag='windows-d77ac29d6a6b782458a90db649afe1b118cde0f8'
        asset='RustPilot-dorion-7.1.14-windows-x64-setup.exe'; size=5258285
        sha256='aa86a461557cb37762d61c661f5a088a42373403811a608c3c7b075b0c19bd55'
    }
    rustmeeter = @{
        baseline='1.2.29'; repo='RustMeeter'; version='1.2.1'; tag='v1.2.1'
        asset='RustMeeter-1.2.1-windows-x64-setup.exe'; size=2805816
        sha256='683b5456ca7aa6eeb4a84c7afa7210bd4ccb46d2b60bcb6c44b7bf3e03be9428'
    }
    rustsynapse = @{
        baseline='1.2.1'; repo='RustSynapse'; version='1.2.0'; tag='windows-a515c768d0b427a8e0453151ea6beebb74c1f19f'
        asset='RustPilot-rustsynapse-1.2.0-windows-x64.msi'; size=5242880
        sha256='1349c4e6bba10371145514d56887cdfab66fb7a4b523a3ccac29061f4fdbfb18'
    }
    luma = @{
        baseline='1.2.9'; repo='RustFlix'; version='1.7.0'; tag='windows-6b3f34eae52b0cd6111e394cc3c584e0a924cb51'
        asset='RustPilot-luma-1.7.0-windows-x64.msi'; size=50102272
        sha256='8db9ba8c0aa39c80246831d713b6e822431793135e9c137d04d1197ed19ad041'
    }
    chroma = @{
        baseline='1.2.14'; repo='RustCore-Chroma'; version='1.1.1'; tag='windows-0de9ba81929d92bee24c0de22830915ab78fc623'
        asset='RustPilot-chroma-1.1.1-windows-x64-setup.exe'; size=3524046
        sha256='35330dc4d54be29bee0a60beb54cd83c18e7280af9d46143afbaeb871036ef15'
    }
    sillage = @{
        baseline='1.2.27'; repo='RustChrome'; version='1.0.6'; tag='windows-bee1e64559d5d85072648b4c9bcb1a9cd101275a'
        asset='RustChrome-Setup-1.0.6-x64.exe'; size=458246717
        sha256='f6f17a61a6022cfefeef80a2e05ae2f93ac37245bceffc137f8144eac9ab1787'
    }
}
function Assert-OfficialOffer([string]$Id, $Result) {
    $expected = $packages[$Id]
    if ($Result.version -cmatch '\A[0-9]+\.[0-9]+\.[0-9]+\z' -and [version]$Result.version -gt [version]$expected.version) {
        # Le banc de migration peut être relancé après une livraison de client.
        # Exiger le même document signé que le pilote avant de tester le binaire.
        $identity = Get-RustAppsClientIdentity $Id $expected $Result
        $tag = $identity.Split(' ')[3]
        $verifier = Join-Path $PSScriptRoot '../pilot/tools/Test-SuiteApproval.ps1'
        $receipt = & $verifier -Identity $identity
        if ($receipt -isnot [string] -or $receipt -cne 'OK') { throw 'Autorisation absente.' }
        $expected = @{repo=$expected.repo; version=$Result.version; tag=$tag; asset=$Result.asset
            size=$Result.size; sha256=$Result.sha256}
    }
    $url = "https://github.com/devnsanchez/$($expected.repo)/releases/download/$($expected.tag)/$($expected.asset)"
    if ($Result -isnot [pscustomobject] -or $Result.app -cne $Id -or $Result.repo -cne $expected.repo -or
        $Result.version -cne $expected.version -or $Result.asset -cne $expected.asset -or $Result.url -cne $url -or
        $Result.size -isnot [long] -or $Result.size -ne $expected.size -or $Result.sha256 -cne $expected.sha256) {
        throw "Offre officielle incorrecte pour $Id."
    }
    if ($Id -in 'rustmeeter','rustify','rustrecord') {
        if ($Result.commit -cne $expected.tag) { throw "Tag incorrect pour $Id." }
    } elseif ($Result.commit -cne $expected.tag.Substring(8)) { throw "Révision incorrecte pour $Id." }
}

function Assert-AppAbsent([string]$Id) {
    $status = & $pilot status $Id | ConvertFrom-Json
    if ($LASTEXITCODE -or $status.app -cne $Id -or $status.installed -isnot [bool] -or $status.installed -or
        $status.running -isnot [bool] -or $status.running) { throw "État inattendu pour $Id." }
}

$worker = Join-Path $installDir 'RustPilot\RustApps-Update.exe'
$lock = [IO.File]::Open($worker, 'Open', 'Read', 'Read')
try {
    if ((Get-FileHash -InputStream $lock -Algorithm SHA256).Hash -cne $candidateHashes['RustPilot\RustApps-Update.exe']) {
        throw 'Le worker installé a changé.'
    }
    if ($env:BASELINE -cin '1.2.39','1.2.40') {
        # L'auto-mise à jour s'exécute hors du dossier que Windows Installer remplace.
        # Reproduire le chemin créé par RustPilot, sans lancer de mise à jour.
        $stamp = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() * 1000000L
        $name = "RustApps-Update-$PID-$stamp"
        if ($name -cnotmatch '\ARustApps-Update-[1-9][0-9]*-[1-9][0-9]{18}\z') {
            throw 'Nom de dossier temporaire incorrect.'
        }
        $folder = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) $name)
        if ($folder.Name -cne $name -or ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Dossier de copie incorrect.'
        }
        $copy = Join-Path $folder.FullName 'RustApps-Update.exe'
        [IO.File]::Copy($worker, $copy, $false)
        $guard = [IO.File]::Open($copy, 'Open', 'Read', 'Read')
        try {
            if ((Get-FileHash -InputStream $guard -Algorithm SHA256).Hash -cne $candidateHashes['RustPilot\RustApps-Update.exe']) {
                throw 'Copie temporaire différente du worker installé.'
            }
            $reply = @(& $copy --verify-self-copy)
            Assert-RustAppsSelfCopyResult $LASTEXITCODE $reply
            Write-Output 'Copie temporaire de mise à jour vérifiée'
        } finally { $guard.Dispose() }
    }
    $verified = @{}
    $updated = 'rustify','rustmeeter','luma','chroma'
    foreach ($id in $packages.Keys) {
        # Couvrir le passage au catalogue signé et la dernière migration publique.
        $verify = $env:BASELINE -cin '1.2.38','1.2.39','1.2.40' -or $packages[$id].baseline -ceq $env:BASELINE
        if ($env:BASELINE -ceq '1.2.36' -and $id -cin $updated) { $verify = $true }
        if ($id -ceq 'luma' -and $env:BASELINE -cin '1.2.35','1.2.37') { $verify = $true }
        if ($env:BASELINE -ceq '1.2.35' -and $id -in 'rustsynapse','sillage','rustrecord') { $verify = $true }
        if ($id -ceq 'luma' -and $env:BASELINE -ceq '1.2.32') { $verify = $true }
        if ($id -ceq 'sillage' -and $env:BASELINE -ceq '1.2.31') { $verify = $true }
        if ($env:BASELINE -ceq '1.2.30' -and $id -in 'rustsynapse','aurora','rustify','chroma','sillage') { $verify = $true }
        if ($id -ceq 'rustmeeter' -and $env:BASELINE -ceq '1.2.20') { $verify = $true }
        if ($id -ceq 'luma' -and $env:BASELINE -ceq '1.2.28') { $verify = $true }
        if ($id -ceq 'sillage' -and $env:BASELINE -ceq '1.2.26') { $verify = $true }
        if ($id -ceq 'sillage' -and $env:BASELINE -ceq '1.2.15') { $verify = $true }
        if ($id -ceq 'luma' -and $env:BASELINE -ceq '1.2.25') { $verify = $true }
        if ($id -ceq 'luma' -and $env:BASELINE -ceq '1.2.24') { $verify = $true }
        if (!$verify -and $id -notin 'luma','sillage','chroma') { continue }
        Assert-AppAbsent $id
        $catalog = & $pilot list $id state | ConvertFrom-Json
        if ($LASTEXITCODE -or $catalog.name -cne 'state') { throw "Catalogue absent pour $id." }
        # Exercise the installed pilot and worker on the disposable host only.
        # No client is installed. No session may receive a shutdown request.
        if ($id -ceq 'luma') {
            $closed = & $pilot stop $id 4294967295 --confirm | ConvertFrom-Json
            if ($LASTEXITCODE -or $closed.app -cne $id -or $closed.running -isnot [bool] -or
                $closed.running -or $closed.alreadyStopped -isnot [bool] -or !$closed.alreadyStopped) {
                throw 'État de session fermée non confirmé.'
            }
            Assert-AppAbsent $id
            Write-Output 'Arrêt sans session active vérifié'
        }
        $plan = & $pilot update $id --check | ConvertFrom-Json
        if ($LASTEXITCODE -or !$plan.native -or $plan.pending -or !$plan.install -or $plan.current) {
            throw "Installation native indisponible pour $id."
        }
        Assert-OfficialOffer $id $plan
        if (!$verify) { continue }

        $result = & $worker --verify-official-only $id | ConvertFrom-Json
        if ($LASTEXITCODE -or $result.verified -isnot [bool] -or !$result.verified -or
            $result.signed -isnot [bool] -or $result.signed -or $result.installed -isnot [bool] -or $result.installed) {
            throw "Contrôle de préinstallation non confirmé pour $id."
        }
        Assert-OfficialOffer $id $result
        foreach ($field in 'version','commit','asset','url','size','sha256') {
            if ($plan.$field -cne $result.$field) { throw "Changement de publication pour $id." }
        }
        Assert-AppAbsent $id
        $verified[$id] = $true
        Write-Output "$($result.url) $($result.size) octets SHA-256 $($result.sha256) vérifié sans installation"
    }
    if (!$verified.Count) { throw 'Aucun paquet officiel testé sur ce poste.' }
    if ($env:BASELINE -cin '1.2.38','1.2.39','1.2.40' -and $verified.Count -ne 9) {
        throw "Les neuf clients doivent être vérifiés après migration depuis la $env:BASELINE."
    }
    if ($env:BASELINE -ceq '1.2.37' -and !$verified['luma']) {
        throw 'Contrôle de RustFlix absent après migration depuis la 1.2.37.'
    }
    if ($env:BASELINE -ceq '1.2.36') {
        foreach ($id in $updated) {
            if (!$verified[$id]) { throw "Contrôle de $id absent après migration depuis la 1.2.36." }
        }
    }
} finally { $lock.Dispose() }
$diagnostic = & cargo test --locked --release --bin rustpilot --manifest-path pilot/Cargo.toml --target-dir target/pilot-tests -- rustapps::tests::isolated_msi_diagnostic --ignored --exact --format pretty --color never
Assert-RustAppsUpgradeDiagnostic $LASTEXITCODE $diagnostic
$diagnostic
Assert-RustAppsUpgradeFiles $installDir $candidateHashes
Assert-RustAppsUpgradeProfile $marker $fresh $proof
$final = & $pilot status rustapps | ConvertFrom-Json
if ($LASTEXITCODE -or !$final.installed -or !$final.online -or $final.running) { throw 'État final non confirmé.' }
Write-Output "RustApps $version $env:BASELINE $revision $env:EXPECTED OK"
