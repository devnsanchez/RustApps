[CmdletBinding()]
param(
    [ValidatePattern('^\d{1,3}\.\d{1,3}\.\d{1,5}$')]
    [string]$Version = '1.2.11',
    [string]$Dist = (Join-Path $PSScriptRoot '..\dist'),
    [string]$Wix = (Join-Path $PSScriptRoot '..\target\wix\tools\net6.0\any\wix.dll')
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'Signing.ps1')
if ([version]$Version -le [version]'1.2.10') { throw 'Utiliser un nouveau numéro de version pour le MSI signé.' }
Assert-RustAppsSigningConfig
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$Dist = (Resolve-Path -LiteralPath $Dist).Path
foreach ($file in 'RustApps.exe','rustapps-cli.exe','rustpilot.exe','RustApps-Update.exe','Python-Tcl-Tk.txt','self-update.ps1','MicrosoftEdgeWebview2Setup.exe') {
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
    $bootstrap = Join-Path $Dist 'MicrosoftEdgeWebview2Setup.exe'
    $locks.Add([IO.File]::Open($bootstrap, 'Open', 'Read', 'Read'))
    $microsoft = Get-AuthenticodeSignature -LiteralPath $bootstrap
    if ($microsoft.Status -ne 'Valid' -or $microsoft.SignerCertificate.Subject -notmatch '(^|, )O=Microsoft Corporation(,|$)' -or
        (Get-Item -LiteralPath $bootstrap).VersionInfo.OriginalFilename -ne 'MicrosoftEdgeUpdateSetup.exe') {
        throw 'Installateur Microsoft non vérifié.'
    }
    foreach ($app in 'RustApps.exe','rustapps-cli.exe') {
        if ((Get-Item -LiteralPath (Join-Path $Dist $app)).VersionInfo.FileVersion -notin $Version,"$Version.0") {
            throw 'Version de compilation incorrecte.'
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
