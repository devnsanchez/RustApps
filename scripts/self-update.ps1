# Contrôle local d'un nouveau MSI. L'empreinte doit provenir d'une source indépendante.
[CmdletBinding(SupportsShouldProcess=$true,ConfirmImpact='High')]
param(
    [Parameter(Mandatory)][string]$Package,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$Sha256,
    [switch]$Apply,
    [switch]$Silent
)
$ErrorActionPreference='Stop'
if ($Sha256 -in @(
    '86fb4c7eb535f5ffc558ae0b270a9afa8a6c5716d292fd8c5f827b9c28f44b9e',
    'a2397a69b8f57fbc6f1217020e2c15b8783b8ad629e454cc8a820fd4b538e6c7',
    'f227605f6d92ebee38c9b6a57cfd20ef6ae1e359d40da20785dab3f04b3d1b50',
    '4bd5c5d4880ca4fa70720e6210d6be82d61bcfd52b207e81c2b6c8f39e86d6e9',
    '1a00dd46f54aad34cd28ecc8c5ce94cc914f0a525b95d66f66e026caa71d1ef4',
    '7160fc0c6c90cec55a354a5408f9d27ef5bc45cc77b9f1f15f21a958f8c6d3c8'
)) { throw 'MSI RustApps retiré. Installation refusée.' }
$upgradeCode='{D5659D19-E1EC-4407-B0E6-CF8A8CF8FB78}'
$installed=Get-ItemPropertyValue -LiteralPath 'HKCU:\Software\RustApps\Installer' -Name Version -ErrorAction SilentlyContinue
if (!$installed) { $installed='0.0.0' }
$msi=(Resolve-Path -LiteralPath $Package).Path
if ($msi -notmatch '^[A-Za-z]:\\.+\.msi$') { throw 'Un paquet MSI local est requis.' }
function Get-PackageIdentity([string]$file) {
    $wi=New-Object -ComObject WindowsInstaller.Installer
    $db=$wi.OpenDatabase($file,0)
    $info=@{}
    foreach ($prop in 'ProductName','Manufacturer','UpgradeCode','ProductVersion') {
        $query="SELECT Value FROM Property WHERE Property='$prop'"
        $view=$db.OpenView($query)
        $view.Execute()
        $row=$view.Fetch()
        if (!$row) { throw "Paquet incomplet ($prop)." }
        $info[$prop]=$row.StringData(1)
        $view.Close()
        [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($row)
        [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($view)
    }
    [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($db)
    [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($wi)
    return $info
}
function Get-VerifiedSigningCertificate([string]$File) {
    $sig=Get-AuthenticodeSignature -LiteralPath $File
    if ($sig.Status -ne 'Valid' -or $sig.SignatureType -ne 'Authenticode' -or !$sig.TimeStamperCertificate -or
        !$sig.SignerCertificate -or $sig.SignerCertificate.Subject -eq $sig.SignerCertificate.Issuer) {
        throw 'Signature de code ou horodatage invalide. Mise à jour suspendue.'
    }
    $hash=[Security.Cryptography.SHA256]::Create()
    try { return [BitConverter]::ToString($hash.ComputeHash($sig.SignerCertificate.RawData)).Replace('-','').ToLowerInvariant() }
    finally { $hash.Dispose() }
}
$guard=[IO.File]::Open($msi,'Open','Read','Read')
try {
    if ((Get-FileHash -LiteralPath $msi -Algorithm SHA256).Hash -ne $Sha256) { throw 'Empreinte SHA-256 incorrecte. Installation refusée.' }
    $signer=Get-VerifiedSigningCertificate $PSCommandPath
    if ((Get-VerifiedSigningCertificate $msi) -cne $signer) { throw 'Certificat différent du certificat de RustApps installé.' }
    $identity=Get-PackageIdentity $msi
    if ($identity.ProductName -ne 'RustApps' -or $identity.Manufacturer -ne 'RustApps' -or $identity.UpgradeCode -ne $upgradeCode) { throw 'Paquet étranger à RustApps.' }
    $next=[version]$identity.ProductVersion
    if ($next.ToString(3) -in '1.2.2','1.2.3','1.2.4','1.2.7','1.2.33','1.2.34') { throw 'Version RustApps retirée. Installation refusée.' }
    if ($next -le [version]$installed) { throw 'La version proposée doit être plus récente que la version installée.' }
    $active=@(Get-Process -Name RustApps,rustapps-cli -ErrorAction SilentlyContinue)
    $result=[ordered]@{VersionActuelle=$installed; VersionProposee=$next.ToString(); ProcessusActifs=$active.Count; Applique=$false}
    if ($Apply -and $PSCmdlet.ShouldProcess($msi,"Mettre à jour RustApps vers $next")) {
        if (Get-Process -Name RustApps,rustapps-cli -ErrorAction SilentlyContinue) { throw 'Mise à jour différée. Fermez RustApps et ses processus CLI normalement.' }
        # Utiliser uniquement le contrôleur déjà installé. Le MSI candidat ne fournit
        # aucun code à cette vérification. Il reste verrouillé pendant le contrôle.
        $worker=Join-Path $env:LOCALAPPDATA 'Programs\RustApps\RustPilot\RustApps-Update.exe'
        if (!(Test-Path -LiteralPath $worker -PathType Leaf)) { throw 'Contrôleur RustApps absent.' }
        $workerGuard=[IO.File]::Open($worker,'Open','Read','Read')
        try {
            if ((Get-VerifiedSigningCertificate $worker) -cne $signer) { throw 'Signature du contrôleur incohérente.' }
            $reply=& $worker rustapps --verify-msi $msi $Sha256
        } finally { $workerGuard.Dispose() }
        if ($LASTEXITCODE -ne 0) { throw 'Contrôle Microsoft Defender interrompu.' }
        $proof=$reply | ConvertFrom-Json
        if ($proof.Authenticode -cne 'OK' -or $proof.SignerSHA256 -cne $signer) {
            throw 'Contrôle des signatures Authenticode incomplet.'
        }
        if ($proof.Defender -cne 'OK' -or $proof.Product -cne 'RustApps' -or $proof.SHA256 -ne $Sha256 -or
            $proof.Version -cne $next.ToString() -or $proof.PayloadFiles -ne 7) {
            throw 'Contrôle Microsoft Defender incomplet. Installation suspendue.'
        }
        if (Get-Process -Name RustApps,rustapps-cli -ErrorAction SilentlyContinue) { throw 'RustApps a été rouvert. Installation suspendue.' }
        if ((Get-ItemPropertyValue -LiteralPath 'HKCU:\Software\RustApps\Installer' -Name Version) -ne $installed) {
            throw 'Version locale modifiée pendant la vérification.'
        }
        $installer=Join-Path $env:SystemRoot 'System32\msiexec.exe'
        $arguments=@('/i', ('"'+$msi+'"'), '/norestart','REBOOT=ReallySuppress','MSIRESTARTMANAGERCONTROL=Disable')
        if ($Silent) {
            $process=Start-Process -FilePath $installer -ArgumentList ($arguments+@('/qn')) -WindowStyle Hidden -PassThru -Wait
        } else {
            $process=Start-Process -FilePath $installer -ArgumentList $arguments -PassThru -Wait
        }
        if ($process.ExitCode -notin 0,3010) { throw "Windows Installer a renvoyé le code $($process.ExitCode)." }
        $current=Get-ItemPropertyValue -LiteralPath 'HKCU:\Software\RustApps\Installer' -Name Version
        if ([version]$current -ne $next) { throw 'Impossible de confirmer la version après installation.' }
        $result.Applique=$true
        $result.RedemarrageRequis=($process.ExitCode -eq 3010)
    }
    [PSCustomObject]$result
} finally {
    $guard.Dispose()
}
