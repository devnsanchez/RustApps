#requires -Version 7.0
[CmdletBinding()]
param([ValidateSet('All','Components','SignComponents','Application','Package')][string]$Stage = 'All')
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'Signing.ps1')
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$out = Join-Path $root 'update-out'
if ((Test-Path -LiteralPath $out) -and (Get-ChildItem -LiteralPath $out -Force)) {
    throw 'Le dossier update-out doit être vide.'
}
[void](Get-RustAppsSignerHash)
if ($Stage -eq 'All') {
    Assert-RustAppsSigningConfig
    $id = [guid]::NewGuid().ToString('N')
} else {
    if ($env:GITHUB_REPOSITORY -cne 'devnsanchez/RustApps' -or $env:GITHUB_REF -cne 'refs/heads/main' -or
        $env:GITHUB_RUN_ID -notmatch '\A\d+\z' -or $env:GITHUB_RUN_ATTEMPT -notmatch '\A\d+\z') {
        throw 'Construction par étapes réservée au workflow de livraison.'
    }
    $id = "$env:GITHUB_RUN_ID-$env:GITHUB_RUN_ATTEMPT"
}
$bin = Join-Path $root "target\signed-$id"
$bootstrap = Join-Path $bin 'prerequisite\MicrosoftEdgeWebview2Setup.exe'
$pilot = Join-Path $bin 'rustpilot.exe'
$worker = Join-Path $bin 'RustApps-Update.exe'
$desktop = Join-Path $bin 'RustApps.exe'
$cli = Join-Path $bin 'rustapps-cli.exe'
$scriptFile = Join-Path $bin 'self-update.ps1'
$tools = Join-Path $bin 'wix'
$wix = Join-Path $tools 'tools\net6.0\any\wix.dll'
$version = (Select-String -LiteralPath (Join-Path $root 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if ($version -notmatch '^\d{1,3}\.\d{1,3}\.\d{1,5}$' -or [version]$version -le [version]'1.2.10') { throw 'Version MSI invalide.' }

# Les outils de compilation n'héritent jamais des secrets de signature.
function Invoke-RustAppsBuild([scriptblock]$Build) {
    $store = $env:RUSTAPPS_ESIGNER_STORE
    $totp = $env:RUSTAPPS_ESIGNER_TOTP
    try {
        $env:RUSTAPPS_ESIGNER_STORE = $null
        $env:RUSTAPPS_ESIGNER_TOTP = $null
        & $Build
    } finally {
        $env:RUSTAPPS_ESIGNER_STORE = $store
        $env:RUSTAPPS_ESIGNER_TOTP = $totp
    }
}

Push-Location -LiteralPath $root
try {
    if ($Stage -in 'All','Components') {
        Invoke-RustAppsBuild {
            if (Test-Path -LiteralPath $bin) { throw 'Dossier de fabrication déjà utilisé.' }
            [void][IO.Directory]::CreateDirectory($bin)
            [void][IO.Directory]::CreateDirectory((Split-Path -Parent $bootstrap))
            $response = Invoke-WebRequest 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $bootstrap -PassThru -MaximumRetryCount 3
            $response.BaseResponse.RequestMessage.RequestUri.AbsoluteUri | Set-Content -LiteralPath "$bin\webview-url.txt" -Encoding ascii
            & (Join-Path $PSScriptRoot 'Build-Pilot.ps1') -Dist $bin
        }
    }
    if ($Stage -in 'All','SignComponents') {
        Invoke-RustAppsSigning -Path $pilot,$worker
    }
    if ($Stage -in 'All','Application') {
        Invoke-RustAppsBuild {
            # RustApps doit intégrer les empreintes des fichiers signés et horodatés.
            Assert-RustAppsSignature -Path $pilot,$worker
            $signature = Get-AuthenticodeSignature -LiteralPath $bootstrap
            if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '^CN=Microsoft Corporation, O=Microsoft Corporation,' -or
                (Get-Item -LiteralPath $bootstrap).VersionInfo.FileDescription -ne 'Microsoft Edge Update Setup') {
                throw 'Signature de Microsoft Edge WebView2 non vérifiée.'
            }
            $hashes = [ordered]@{}
            foreach ($path in $bootstrap,$pilot,$worker) {
                $hashes[[IO.Path]::GetFileName($path)] = (Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant()
            }
            $hashes | ConvertTo-Json | Set-Content -LiteralPath "$bin\components.json"
            $location = (Get-Content -LiteralPath "$bin\webview-url.txt" -Raw).Trim()
            $files = @(& (Join-Path $PSScriptRoot 'Build-PrivateRelease.ps1') -WebViewHash $hashes['MicrosoftEdgeWebview2Setup.exe'] -WebViewUrl $location -PilotHash $hashes['rustpilot.exe'] -WorkerHash $hashes['RustApps-Update.exe'])
            if ($files.Count -ne 2) { throw 'Les deux exécutables vérifiés sont requis.' }
            Copy-Item -LiteralPath $files -Destination $bin
            Copy-Item -LiteralPath (Join-Path $root 'scripts\self-update.ps1') -Destination $scriptFile
            [void][IO.Directory]::CreateDirectory($tools)
            $zip = Join-Path $tools 'wix.nupkg'
            Invoke-WebRequest 'https://api.nuget.org/v3-flatcontainer/wix/5.0.2/wix.5.0.2.nupkg' -OutFile $zip -MaximumRetryCount 3
            if ((Get-FileHash -LiteralPath $zip).Hash -ne 'f30ef0c74e2a986126539c5780be93ac24e8136eaf723b1937b26272703ae173') {
                throw 'Empreinte du paquet NuGet WiX incorrecte.'
            }
            [IO.Compression.ZipFile]::ExtractToDirectory($zip, $tools)
        }
    }
    if ($Stage -in 'All','Package') {
        $hashes = Get-Content -LiteralPath "$bin\components.json" -Raw | ConvertFrom-Json -AsHashtable
        foreach ($path in $bootstrap,$pilot,$worker) {
            if ($hashes[[IO.Path]::GetFileName($path)] -ne (Get-FileHash -LiteralPath $path).Hash) {
                throw 'Composant modifié après compilation.'
            }
        }
        if ((Get-FileHash -LiteralPath $scriptFile).Hash -ne (Get-FileHash -LiteralPath "$root\scripts\self-update.ps1").Hash) {
            throw 'Script de mise à jour différent des sources.'
        }
        Invoke-RustAppsSigning -Path $desktop,$cli,$scriptFile
        & (Join-Path $PSScriptRoot 'Installer.ps1') -Version $version -Dist $bin -Wix $wix
        $package = "RustApps-$version-x64.msi"
        $expected = (Get-Content -LiteralPath "$bin\$package.sha256" -Raw -Encoding ascii).TrimEnd()
        [void][IO.Directory]::CreateDirectory($out)
        foreach ($name in 'RustApps.exe','rustapps-cli.exe',$package) {
            Copy-Item -LiteralPath (Join-Path $bin $name) -Destination $out
            Assert-RustAppsSignature -Path (Join-Path $out $name)
        }
        $digest = (Get-FileHash -LiteralPath (Join-Path $out $package)).Hash.ToLowerInvariant()
        if ($expected -cne "$digest  $package") { throw 'Copie du MSI non conforme.' }
        Write-Host "MSI SHA256 $digest"
    }
} finally { Pop-Location }
