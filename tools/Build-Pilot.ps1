#requires -Version 7.0
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Dist)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Resolve-Path "$PSScriptRoot\..").Path
$Dist = (Resolve-Path -LiteralPath $Dist).Path
$target = Join-Path $root 'target\pilot-release'
$py = Join-Path $target 'venv\Scripts\python.exe'
Push-Location $root
try {
    if (!(Test-Path -LiteralPath $py)) {
        python -m venv "$target\venv"
        if ($LASTEXITCODE) {throw 'Python 3.14.11 avec Tk et ses licences requis pour la compilation.'}
    }
    & $py -m pip --disable-pip-version-check install --only-binary=:all: --require-hashes -r tools/pilot-requirements.txt | Out-Host
    if ($LASTEXITCODE) {throw 'Environnement de compilation incorrect.'}
    & $py -c "import tkinter, ssl, sys; assert sys.version_info >= (3, 11)"
    if ($LASTEXITCODE) {throw 'Tk ou SSL absent.'}
    & $py tools/pilot-notices.py "$Dist\Python-Tcl-Tk.txt"
    if ($LASTEXITCODE) {throw 'Licences de distribution incomplètes.'}
    # Les deux composants distribués font partie de la même version RustApps.
    $version = (Select-String -LiteralPath 'Cargo.toml' -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    if ($version -notmatch '\A\d{1,3}\.\d{1,3}\.\d{1,5}\z') { throw 'Version de produit incorrecte.' }
    $numbers = $version.Replace('.',',') + ',0'
    $rcPath = Join-Path $target 'pilot.rc'
    $icon = Join-Path $root 'assets\RustApps.ico'
    # Cargo ne surveille pas le contenu du .res fourni en argument à l'éditeur de liens.
    $iconHash = (Get-FileHash -LiteralPath $icon -Algorithm SHA256).Hash.Substring(0,16)
    $resPath = Join-Path $target "pilot-$version-$iconHash.res"
    $workerVersion = Join-Path $target 'worker-version.txt'
    @"
1 ICON "assets\\RustApps.ico"
1 VERSIONINFO
FILEVERSION $numbers
PRODUCTVERSION $numbers
FILEOS 0x40004
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "RustApps\0"
            VALUE "ProductName", "RustApps\0"
            VALUE "FileDescription", "RustApps - RustPilot\0"
            VALUE "OriginalFilename", "rustpilot.exe\0"
            VALUE "ProductVersion", "$version\0"
            VALUE "FileVersion", "$version\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"@ | Set-Content -LiteralPath $rcPath -Encoding ascii
    @"
VSVersionInfo(
  ffi=FixedFileInfo(filevers=($numbers), prodvers=($numbers), mask=0x3f, flags=0, OS=0x40004, fileType=1, subtype=0, date=(0,0)),
  kids=[StringFileInfo([StringTable('040904B0', [
    StringStruct('CompanyName', 'RustApps'),
    StringStruct('ProductName', 'RustApps'),
    StringStruct('FileDescription', 'RustApps - Update assistant'),
    StringStruct('OriginalFilename', 'RustApps-Update.exe'),
    StringStruct('ProductVersion', '$version'),
    StringStruct('FileVersion', '$version')])]),
    VarFileInfo([VarStruct('Translation', [1033,1200])])])
"@ | Set-Content -LiteralPath $workerVersion -Encoding ascii
    $kits = Get-ItemPropertyValue 'HKLM:\SOFTWARE\Microsoft\Windows Kits\Installed Roots' -Name KitsRoot10
    $rc = Get-ChildItem -Path (Join-Path $kits 'bin\10.*\x64\rc.exe') -File |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
    if (!$rc) { throw 'Compilateur de ressources du SDK Windows absent.' }
    & $rc.FullName /nologo /i $root /fo $resPath $rcPath
    if ($LASTEXITCODE) { throw 'Version ou icône du pilote manquante.' }
    & $py -m PyInstaller --clean --noconfirm --onefile --console --noupx --log-level WARN --name RustApps-Update --icon $icon --version-file $workerVersion --specpath $target --workpath "$target\build" --distpath $Dist --add-data "$root\assets\suite\rust*.png:icons" --add-data "$root\pilot\tools\Test-RustAppsPackage.ps1:." --add-data "$root\pilot\tools\Test-SuiteApproval.ps1:." "$root\pilot\tools\updater.py" | Out-Host
    if ($LASTEXITCODE) { throw 'Échec de compilation du module de mise à jour.' }
    $flags = $env:CARGO_ENCODED_RUSTFLAGS
    try {
        $env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$env:USERPROFILE=/user","--remap-path-prefix=$root=/rustapps") -join [char]31
        cargo rustc --locked --release --features embedded --manifest-path pilot/Cargo.toml --target-dir "$target\bin" -- -C "link-arg=$resPath" | Out-Host
        if ($LASTEXITCODE) { throw 'Échec de compilation du pilote.' }
    } finally { $env:CARGO_ENCODED_RUSTFLAGS = $flags }
    Copy-Item -LiteralPath "$target\bin\release\rustpilot.exe" -Destination $Dist -Force
    foreach ($file in 'rustpilot.exe','RustApps-Update.exe') {
        $metadata = (Get-Item -LiteralPath (Join-Path $Dist $file)).VersionInfo
        if ($metadata.ProductName -cne 'RustApps' -or $metadata.ProductVersion -cne $version -or
            $metadata.FileVersion -cne $version -or $metadata.OriginalFilename -cne $file) {
            throw "Identité de produit incorrecte pour $file."
        }
        $data = [IO.File]::ReadAllBytes((Join-Path $Dist $file))
        foreach ($text in @([Text.Encoding]::UTF8.GetString($data), [Text.Encoding]::Unicode.GetString($data),
                             [Text.Encoding]::Unicode.GetString($data,1,$data.Length - 1))) {
            if ($text.Contains($env:USERPROFILE, [StringComparison]::OrdinalIgnoreCase) -or
                $text.Contains($root, [StringComparison]::OrdinalIgnoreCase)) {throw "Chemin privé dans $file"}
        }
    }
    # Le pilote et son assistant sont testés depuis le MSI après contrôle de sécurité.
} finally {
    Pop-Location
}
