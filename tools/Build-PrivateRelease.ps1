#requires -Version 7.0
[CmdletBinding()]
param(
    [ValidatePattern('\A[a-f0-9]{64}\z')][string]$WebViewHash,
    [ValidatePattern('\Ahttps://(?:[a-z0-9-]+\.)*dl\.delivery\.mp\.microsoft\.com/filestreamingservice/files/[a-f0-9-]{36}/MicrosoftEdgeWebview2Setup\.exe\z')][string]$WebViewUrl,
    [ValidatePattern('\A[a-f0-9]{64}\z')][string]$PilotHash,
    [ValidatePattern('\A[a-f0-9]{64}\z')][string]$WorkerHash
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Test-PrivatePath([byte[]]$Bytes, [regex]$Pattern) {
    if ($Pattern.IsMatch([Text.Encoding]::UTF8.GetString($Bytes))) { return $true }
    # Une chaîne UTF-16 peut commencer sur un octet pair ou impair.
    foreach ($offset in 0, 1) {
        if ($Pattern.IsMatch([Text.Encoding]::Unicode.GetString($Bytes, $offset, $Bytes.Length - $offset))) { return $true }
    }
    return $false
}

$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$target = Join-Path $root 'target\private-release'
$triple = 'x86_64-pc-windows-msvc'
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
# En cas de chevauchement, rustc donne la priorité au dernier préfixe.
$paths = [ordered]@{}
$paths[$env:USERPROFILE] = '/user'
if ($env:RUSTUP_HOME) { $paths[$env:RUSTUP_HOME] = '/rustup' }
$paths[$cargoHome] = '/cargo'
$paths[$root] = '/rustapps'
$flags = foreach ($path in $paths.Keys) { "--remap-path-prefix=$path=$($paths[$path])" }

# Seul le processus Cargo reçoit ces réglages. Le shell et ses profils restent intacts.
$info = [Diagnostics.ProcessStartInfo]::new((Get-Command cargo.exe -CommandType Application).Source)
$info.WorkingDirectory = $root
$info.UseShellExecute = $false
$info.CreateNoWindow = $true
$info.Environment['CARGO_TARGET_DIR'] = $target
$info.Environment['CARGO_ENCODED_RUSTFLAGS'] = $flags -join [char]31
$info.Environment['RUSTC_WRAPPER'] = ''
$info.Environment['RUSTC_WORKSPACE_WRAPPER'] = ''
if ([bool]$WebViewHash -ne [bool]$WebViewUrl) { throw 'Adresse Microsoft et empreinte WebView2 requises ensemble.' }
if ($WebViewHash) {
    $info.Environment['RUSTAPPS_WEBVIEW2_SHA256'] = $WebViewHash
    $info.Environment['RUSTAPPS_WEBVIEW2_URL'] = $WebViewUrl
} else {
    [void]$info.Environment.Remove('RUSTAPPS_WEBVIEW2_SHA256')
    [void]$info.Environment.Remove('RUSTAPPS_WEBVIEW2_URL')
}
if ([bool]$PilotHash -ne [bool]$WorkerHash) { throw 'Les deux empreintes RustPilot sont requises.' }
if ($PilotHash) {
    $info.Environment['RUSTAPPS_PILOT_SHA256'] = $PilotHash
    $info.Environment['RUSTAPPS_WORKER_SHA256'] = $WorkerHash
} else {
    [void]$info.Environment.Remove('RUSTAPPS_PILOT_SHA256')
    [void]$info.Environment.Remove('RUSTAPPS_WORKER_SHA256')
}
foreach ($arg in 'build', '--locked', '--release', '--bins', '--target', $triple) { $info.ArgumentList.Add($arg) }
$build = [Diagnostics.Process]::Start($info)
try {
    $build.WaitForExit()
    if ($build.ExitCode -ne 0) { throw "Échec de compilation de RustApps ($($build.ExitCode))." }
} finally { $build.Dispose() }

$private = foreach ($path in $paths.Keys) { [regex]::Escape($path).Replace('\\', '[\\/]+') }
$pattern = [regex]::new('(?i)[a-z]:[\\/]+(?:Users|Documents and Settings)[\\/]+|' + ($private -join '|'))
foreach ($name in 'RustApps.exe', 'rustapps-cli.exe') {
    $file = Join-Path $target "$triple\release\$name"
    if (Test-PrivatePath ([IO.File]::ReadAllBytes($file)) $pattern) {
        throw "Chemin local détecté dans $name. Distribution interrompue."
    }
    Write-Output $file
}
