#requires -Version 7.0
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$out = Join-Path $root 'update-out'
if ((Test-Path -LiteralPath $out) -and (Get-ChildItem -LiteralPath $out -Force)) {
    throw 'Le dossier update-out doit être vide.'
}
$target = Join-Path $root 'target'
Push-Location -LiteralPath $root
try {
    $metadata = & cargo metadata --format-version 1 --no-deps --locked
    if ($LASTEXITCODE -ne 0) { throw 'Impossible de lire la version Cargo.' }
    $package = ($metadata | ConvertFrom-Json).packages | Where-Object { $_.name -eq 'rustapps' }
    $version = $package.version
    if ($version -notmatch '^\d{1,3}\.\d{1,3}\.\d{1,5}$') { throw 'Version MSI invalide.' }
    # Lier le programme de démarrage au fichier Microsoft vérifié lors de cette fabrication.
    $bootstrapDir = Join-Path $target ("webview-" + [guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($bootstrapDir)
    $bootstrap = Join-Path $bootstrapDir 'MicrosoftEdgeWebview2Setup.exe'
    Invoke-WebRequest 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $bootstrap -MaximumRetryCount 3
    $guard = [IO.File]::Open($bootstrap, 'Open', 'Read', 'Read')
    try {
        $signature = Get-AuthenticodeSignature -LiteralPath $bootstrap
        if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '^CN=Microsoft Corporation, O=Microsoft Corporation,' -or
            (Get-Item -LiteralPath $bootstrap).VersionInfo.FileDescription -ne 'Microsoft Edge Update Setup') {
            throw 'Signature de Microsoft Edge WebView2 non vérifiée.'
        }
        $webviewHash = (Get-FileHash -InputStream $guard -Algorithm SHA256).Hash.ToLowerInvariant()
        & (Join-Path $PSScriptRoot 'Build-Pilot.ps1') -Dist $bootstrapDir
        $pilotHash = (Get-FileHash -LiteralPath (Join-Path $bootstrapDir 'rustpilot.exe')).Hash.ToLowerInvariant()
        $workerHash = (Get-FileHash -LiteralPath (Join-Path $bootstrapDir 'RustApps-Update.exe')).Hash.ToLowerInvariant()
        $files = @(& (Join-Path $PSScriptRoot 'Build-PrivateRelease.ps1') -WebViewHash $webviewHash -PilotHash $pilotHash -WorkerHash $workerHash)
        if ($files.Count -ne 2) { throw 'Les deux exécutables vérifiés sont requis.' }
        $bin = [IO.Path]::GetDirectoryName($files[0])
        foreach ($file in 'MicrosoftEdgeWebview2Setup.exe','rustpilot.exe','RustApps-Update.exe','Python-Tcl-Tk.txt') {
            Copy-Item -LiteralPath (Join-Path $bootstrapDir $file) -Destination $bin
        }
    } finally { $guard.Dispose() }

    # Utiliser la version validée de WiX sans modifier les outils globaux de la machine.
    $tools = Join-Path $target ("wix-ci-" + [guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($tools)
    $zip = Join-Path $tools 'wix.nupkg'
    $url = 'https://api.nuget.org/v3-flatcontainer/wix/5.0.2/wix.5.0.2.nupkg'
    $sha256 = 'f30ef0c74e2a986126539c5780be93ac24e8136eaf723b1937b26272703ae173'
    Invoke-WebRequest -Uri $url -OutFile $zip -MaximumRetryCount 3
    if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $sha256) {
        throw 'Empreinte du paquet NuGet WiX incorrecte.'
    }
    [IO.Compression.ZipFile]::ExtractToDirectory($zip, $tools)
    $wix = Join-Path $tools 'tools\net6.0\any\wix.dll'
    if (!(Test-Path -LiteralPath $wix -PathType Leaf)) { throw 'WiX absent du paquet.' }
    & (Join-Path $PSScriptRoot 'Installer.ps1') -Version $version -Dist $bin -Wix $wix
    [void][IO.Directory]::CreateDirectory($out)
    foreach ($name in 'RustApps.exe', 'rustapps-cli.exe', "RustApps-$version-x64.msi") {
        Copy-Item -LiteralPath (Join-Path $bin $name) -Destination $out
    }
    # La sortie tabulaire de PowerShell peut tronquer l’empreinte sur le serveur.
    # Comparer la copie à la sortie WiX et imprimer les 64 chiffres avant envoi.
    $package = "RustApps-$version-x64.msi"
    $digest = (Get-FileHash -LiteralPath (Join-Path $out $package) -Algorithm SHA256).Hash.ToLowerInvariant()
    $expected = (Get-Content -LiteralPath (Join-Path $bin "$package.sha256") -Raw -Encoding ascii).TrimEnd()
    if ($expected -cne "$digest  $package") { throw 'Copie du MSI non conforme.' }
    Write-Host "MSI SHA256 $digest"
} finally {
    Pop-Location
}
