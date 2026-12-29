[CmdletBinding()]
param(
    [ValidatePattern('^\d{1,3}\.\d{1,3}\.\d{1,5}$')]
    [string]$Version,
    [string]$Dist = (Join-Path $PSScriptRoot '..\dist'),
    [string]$Wix = (Join-Path $PSScriptRoot '..\target\wix\tools\net6.0\any\wix.dll')
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'Signing.ps1')
$manifestVersion = (Select-String -LiteralPath (Join-Path $PSScriptRoot '..\Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if (!$Version) { $Version = $manifestVersion }
if ($Version -cne $manifestVersion -or $Version -notmatch '^\d{1,3}\.\d{1,3}\.\d{1,5}$') { throw 'Version différente du manifeste RustApps.' }
if ([version]$Version -le [version]'1.2.10') { throw 'Utiliser un nouveau numéro de version pour le MSI signé.' }
Assert-RustAppsSigningConfig
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$Dist = (Resolve-Path -LiteralPath $Dist).Path
foreach ($file in 'RustApps.exe','rustapps-cli.exe','rustpilot.exe','RustApps-Update.exe','Python-Tcl-Tk.txt','self-update.ps1') {
    if (!(Test-Path -LiteralPath (Join-Path $Dist $file) -PathType Leaf)) { throw "$file est introuvable dans $Dist" }
}
$msi = Join-Path $Dist "RustApps-$Version-x64.msi"
if ((Test-Path -LiteralPath $msi) -or (Test-Path -LiteralPath "$msi.sha256")) { throw 'MSI déjà présent.' }
$signed = @('RustApps.exe','rustapps-cli.exe','rustpilot.exe','RustApps-Update.exe','self-update.ps1') |
    ForEach-Object { Join-Path $Dist $_ }
$options = @('build', (Join-Path $PSScriptRoot 'RustApps.wxs'), '-arch', 'x64',
             '-d', "Version=$Version", '-d', "Root=$root", '-d', "Dist=$Dist",
             '-pdbtype','none', '-o', $msi)
$locks = [Collections.Generic.List[IO.FileStream]]::new()
try {
    foreach ($file in $signed) { $locks.Add([IO.File]::Open($file, 'Open', 'Read', 'Read')) }
    Assert-RustAppsSignature -Path $signed
    $license = Join-Path $root 'LICENSE'
    $notices = Join-Path $Dist 'Python-Tcl-Tk.txt'
    foreach ($path in $license,$notices) { $locks.Add([IO.File]::Open($path, 'Open', 'Read', 'Read')) }
    if (!(Get-Content -LiteralPath $notices -Raw -Encoding utf8).Contains([IO.File]::ReadAllText($license).Trim())) {
        throw 'Licence RustApps absente des notices.'
    }
    foreach ($app in 'RustApps.exe','rustapps-cli.exe','rustpilot.exe','RustApps-Update.exe') {
        $metadata = (Get-Item -LiteralPath (Join-Path $Dist $app)).VersionInfo
        if ($metadata.ProductName -cne 'RustApps' -or $metadata.ProductVersion -cne $Version -or $metadata.FileVersion -cne $Version) {
            throw "Nom de produit ou version incorrecte pour $app."
        }
    }
    if (!(Test-Path -LiteralPath $Wix -PathType Leaf)) { throw 'WiX Toolset 5 introuvable.' }
    $info = [Diagnostics.ProcessStartInfo]::new((Get-Command dotnet.exe -CommandType Application | Select-Object -First 1).Source)
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    foreach ($key in 'RUSTAPPS_ESIGNER_STORE','RUSTAPPS_ESIGNER_TOTP') { [void]$info.Environment.Remove($key) }
    foreach ($arg in (@($Wix) + $options)) { $info.ArgumentList.Add($arg) }
    $build = [Diagnostics.Process]::Start($info)
    try {
        $build.WaitForExit()
        if ($build.ExitCode -ne 0) { throw "Échec de WiX ($($build.ExitCode))" }
    } finally { $build.Dispose() }
} finally { foreach ($lock in $locks) { $lock.Dispose() } }
Invoke-RustAppsSigning -Path $msi
$hash = (Get-FileHash -LiteralPath $msi -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  $([IO.Path]::GetFileName($msi))" | Set-Content -LiteralPath "$msi.sha256" -Encoding ascii
[PSCustomObject]@{Installer=$msi; SHA256=$hash; Bytes=(Get-Item -LiteralPath $msi).Length}
