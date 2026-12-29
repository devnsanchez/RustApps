[CmdletBinding()]
param(
    [ValidatePattern('^\d{1,3}\.\d{1,3}\.\d{1,5}$')]
    [string]$Version = '1.2.9',
    [string]$Dist = (Join-Path $PSScriptRoot '..\dist'),
    [string]$Wix = (Join-Path $PSScriptRoot '..\target\wix\tools\net6.0\any\wix.dll')
)
$ErrorActionPreference = 'Stop'
if ([version]$Version -in [version]'1.2.2', [version]'1.2.3', [version]'1.2.4', [version]'1.2.7') { throw 'Version de RustApps retirée.' }
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$Dist = (Resolve-Path -LiteralPath $Dist).Path
foreach ($file in 'RustApps.exe','rustapps-cli.exe','rustpilot.exe','RustApps-Update.exe','Python-Tcl-Tk.txt') {
    if (!(Test-Path -LiteralPath (Join-Path $Dist $file) -PathType Leaf)) { throw "$file est introuvable dans $Dist" }
}
$msi = Join-Path $Dist "RustApps-$Version-x64.msi"
$options = @('build', (Join-Path $PSScriptRoot 'RustApps.wxs'), '-arch', 'x64',
             '-d', "Version=$Version", '-d', "Root=$root", '-d', "Dist=$Dist",
             '-pdbtype','none', '-o', $msi)
if (Test-Path -LiteralPath $Wix -PathType Leaf) { & dotnet $Wix @options }
elseif (Get-Command wix.exe -ErrorAction SilentlyContinue) { & wix.exe @options }
else { throw "WiX Toolset 5 introuvable. Indiquer le chemin de wix.dll avec -Wix." }
if ($LASTEXITCODE -ne 0) { throw "Échec de WiX ($LASTEXITCODE)" }
$hash = (Get-FileHash -LiteralPath $msi -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  $([IO.Path]::GetFileName($msi))" | Set-Content -LiteralPath "$msi.sha256" -Encoding ascii
[PSCustomObject]@{Installer=$msi; SHA256=$hash; Bytes=(Get-Item -LiteralPath $msi).Length}
