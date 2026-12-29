#requires -Version 7.0
# Authenticode pour la fabrication. Aucun certificat ni secret dans le dépôt.
function Get-RustAppsSignerHash {
    $pin = $env:RUSTAPPS_SIGNER_SHA256
    if ($pin -notmatch '\A[0-9a-fA-F]{64}\z' -or $pin -match '\A0+\z') {
        throw 'Certificat public requis. Définir RUSTAPPS_SIGNER_SHA256 selon docs/SIGNATURE.md.'
    }
    return $pin.ToLowerInvariant()
}

function Get-RustAppsCertificateHash($Certificate) {
    return $Certificate.GetCertHashString([Security.Cryptography.HashAlgorithmName]::SHA256).ToLowerInvariant()
}

function Get-RustAppsSignTool {
    $kits = Get-ItemPropertyValue 'HKLM:\SOFTWARE\Microsoft\Windows Kits\Installed Roots' -Name KitsRoot10
    $tool = Get-ChildItem -Path (Join-Path $kits 'bin\10.*\x64\signtool.exe') -File |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
    if (!$tool) { throw 'SignTool x64 absent du SDK Windows.' }
    $signature = Get-AuthenticodeSignature -LiteralPath $tool.FullName
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(^|, )O=Microsoft Corporation(,|$)') {
        throw 'SignTool non vérifié.'
    }
    return $tool.FullName
}

function Assert-RustAppsSignature {
    param([Parameter(Mandatory)][string[]]$Path)
    $pin = Get-RustAppsSignerHash
    $tool = Get-RustAppsSignTool
    foreach ($file in $Path) {
        $item = Get-Item -LiteralPath $file -Force -ErrorAction Stop
        if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            $item.Extension -notin '.exe','.msi','.ps1') { throw 'Fichier de signature inattendu.' }
        $guard = [IO.File]::Open($item.FullName, 'Open', 'Read', 'Read')
        try {
            $s = Get-AuthenticodeSignature -LiteralPath $item.FullName
            if ($s.Status -ne 'Valid' -or $s.SignatureType -ne 'Authenticode' -or !$s.TimeStamperCertificate -or
                !$s.SignerCertificate -or $s.SignerCertificate.Subject -eq $s.SignerCertificate.Issuer -or
                (Get-RustAppsCertificateHash $s.SignerCertificate) -cne $pin -or
                '1.3.6.1.5.5.7.3.3' -notin @($s.SignerCertificate.EnhancedKeyUsageList.ObjectId)) {
                throw "Signature Authenticode, éditeur ou horodatage invalide pour $($item.Name)."
            }
            & $tool verify /q /pa /all /tw $item.FullName | Out-Null
            if ($LASTEXITCODE -ne 0) { throw "Échec de vérification SignTool pour $($item.Name)." }
        } finally { $guard.Dispose() }
    }
}

function Get-RustAppsLocalCertificate {
    $pin = Get-RustAppsSignerHash
    $found = @(Get-ChildItem -LiteralPath Cert:\CurrentUser\My -CodeSigningCert | Where-Object {
        $_.HasPrivateKey -and (Get-RustAppsCertificateHash $_) -ceq $pin -and
        $_.Subject -ne $_.Issuer -and $_.NotBefore -le (Get-Date) -and $_.NotAfter -gt (Get-Date) -and $_.Verify()
    })
    if ($found.Count -ne 1) { throw 'Certificat public de signature de code absent, expiré ou sans clé disponible.' }
    return $found[0]
}

function Get-RustAppsJsign {
    $cache = Join-Path $PSScriptRoot '..\target\signing-tools'
    [void][IO.Directory]::CreateDirectory($cache)
    $jar = Join-Path $cache 'jsign-7.7.jar'
    if (!(Test-Path -LiteralPath $jar)) {
        Invoke-WebRequest 'https://github.com/ebourg/jsign/releases/download/7.7/jsign-7.7.jar' -OutFile $jar
    }
    if ((Get-FileHash -LiteralPath $jar).Hash -ne '61045bff112a523422fc0a8aa90b45c3606666608ad07b180809adc25dea4db1') {
        throw 'Empreinte de Jsign incorrecte.'
    }
    return (Get-Item -LiteralPath $jar).FullName
}

function Assert-RustAppsSigningConfig {
    [void](Get-RustAppsSignerHash)
    [void](Get-RustAppsSignTool)
    if ($env:RUSTAPPS_SIGNING_PROVIDER -eq 'esigner') {
        if ($env:RUSTAPPS_ESIGNER_ID -notmatch '\A[A-Za-z0-9._-]{1,128}\z' -or
            $env:RUSTAPPS_ESIGNER_STORE -notmatch '\A[^|\r\n]+\|[^\r\n]+\z' -or
            [string]::IsNullOrWhiteSpace($env:RUSTAPPS_ESIGNER_TOTP)) {
            throw 'Accès eSigner incomplet. Consulter docs/SIGNATURE.md.'
        }
        [void](Get-Command java.exe -CommandType Application -ErrorAction Stop)
        [void](Get-RustAppsJsign)
    } elseif (!$env:GITHUB_ACTIONS -and (!$env:RUSTAPPS_SIGNING_PROVIDER -or $env:RUSTAPPS_SIGNING_PROVIDER -eq 'windows')) {
        [void](Get-RustAppsLocalCertificate)
    } else { throw 'Fournisseur de signature non configuré.' }
}

function Invoke-RustAppsSigning {
    param([Parameter(Mandatory)][string[]]$Path)
    Assert-RustAppsSigningConfig
    $files = @(foreach ($file in $Path) {
        $item = Get-Item -LiteralPath $file -Force -ErrorAction Stop
        if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            $item.Name -cnotmatch '\A(RustApps\.exe|rustapps-cli\.exe|rustpilot\.exe|RustApps-Update\.exe|self-update\.ps1|RustApps-\d+\.\d+\.\d+-x64\.msi)\z' -or
            (Get-AuthenticodeSignature -LiteralPath $item.FullName).Status -ne 'NotSigned') {
            throw 'Fichier de signature inattendu ou déjà signé.'
        }
        $item.FullName
    })
    if ($env:RUSTAPPS_SIGNING_PROVIDER -eq 'esigner') {
        $jar = Get-RustAppsJsign
        $java = (Get-Command java.exe -CommandType Application | Select-Object -First 1).Source
        # Aucun secret en argument. L’outil lit les deux variables dans son processus.
        $options = @('-jar', $jar, 'sign', '--storetype', 'ESIGNER', '--alias', $env:RUSTAPPS_ESIGNER_ID,
                     '--storepass', 'env:RUSTAPPS_ESIGNER_STORE', '--keypass', 'env:RUSTAPPS_ESIGNER_TOTP',
                     '--alg', 'SHA-256', '--tsmode', 'RFC3161', '--tsaurl', 'http://ts.ssl.com')
        & $java @options @files *> $null
        if ($LASTEXITCODE -ne 0) { throw 'Signature eSigner ou horodatage en échec.' }
    } else {
        $tool = Get-RustAppsSignTool
        $cert = Get-RustAppsLocalCertificate
        # /sha1 sélectionne uniquement le certificat. Les deux condensats utilisent SHA-256.
        & $tool sign /q /s My /sha1 $cert.Thumbprint /fd SHA256 /tr 'http://timestamp.digicert.com' /td SHA256 @files
        if ($LASTEXITCODE -ne 0) { throw 'Signature Windows ou horodatage en échec.' }
    }
    Assert-RustAppsSignature -Path $files
}
