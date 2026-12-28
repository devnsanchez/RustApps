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
    if ($LASTEXITCODE) {throw 'Licences Python/Tcl/Tk manquantes.'}
    $icon = Join-Path $root 'assets\RustApps.ico'
    & $py -m PyInstaller --clean --noconfirm --onefile --console --noupx --log-level WARN --name RustApps-Update --icon $icon --specpath $target --workpath "$target\build" --distpath $Dist --add-data "$root\assets\suite\rust*.png:icons" "$root\pilot\tools\updater.py" | Out-Host
    if ($LASTEXITCODE) { throw 'Échec de compilation du module de mise à jour.' }
    $flags = $env:CARGO_ENCODED_RUSTFLAGS
    try {
        $env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$env:USERPROFILE=/user","--remap-path-prefix=$root=/rustapps") -join [char]31
        cargo build --locked --release --features embedded --manifest-path pilot/Cargo.toml --target-dir "$target\bin" | Out-Host
        if ($LASTEXITCODE) { throw 'Échec de compilation du pilote.' }
    } finally { $env:CARGO_ENCODED_RUSTFLAGS = $flags }
    Copy-Item -LiteralPath "$target\bin\release\rustpilot.exe" -Destination $Dist -Force
    foreach ($file in 'rustpilot.exe','RustApps-Update.exe') {
        $data = [IO.File]::ReadAllBytes((Join-Path $Dist $file))
        foreach ($text in @([Text.Encoding]::UTF8.GetString($data), [Text.Encoding]::Unicode.GetString($data),
                             [Text.Encoding]::Unicode.GetString($data,1,$data.Length - 1))) {
            if ($text.Contains($env:USERPROFILE, [StringComparison]::OrdinalIgnoreCase) -or
                $text.Contains($root, [StringComparison]::OrdinalIgnoreCase)) {throw "Chemin privé dans $file"}
        }
    }
    # Smoke checks are offline and never create a window or probe an active session.
    $contract = & "$Dist\rustpilot.exe" list rustapps state | ConvertFrom-Json
    if ($LASTEXITCODE -or $contract.name -ne 'state') {throw 'Catalogue embarqué incorrect.'}
    $help = & "$Dist\RustApps-Update.exe" --help
    if ($LASTEXITCODE -or ($help -join ' ') -notmatch 'rustify') {throw 'Assistant incomplet.'}
} finally {
    Pop-Location
}
