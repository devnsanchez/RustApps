#requires -Version 5.1
<#
Contrôle du MSI final, sans installation ni exécution de son contenu.
Fournir le SHA-256 de la fabrication et un répertoire neuf contenant les
sept fichiers extraits du même MSI par 7-Zip, avec leurs identifiants WiX.
Toute erreur ou preuve manquante interrompt le contrôle. Aucun réglage de
Microsoft Defender n'est modifié. Ses mesures de protection restent actives.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Msi,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,5}\z')][string]$Version,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-fA-F]{64}\z')][string]$Sha256,
    [Parameter(Mandatory, ParameterSetName='Release')]
    [Parameter(Mandatory, ParameterSetName='Update')][string]$Extracted,
    [Parameter(Mandatory, ParameterSetName='Release')][string]$ReferenceScript,
    [Parameter(Mandatory, ParameterSetName='Update')][switch]$Update,
    [Parameter(Mandatory, ParameterSetName='Installed')][switch]$VerifyInstalled,
    [Parameter(Mandatory, ParameterSetName='Installed')]
    [Parameter(ParameterSetName='Update')][long]$PreviousEvent,
    [Parameter(Mandatory, ParameterSetName='Installed')]
    [Parameter(ParameterSetName='Update')][long]$PreviousTime
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$requiresSignature = [version]$Version -ge [version]'1.2.11'
$payload = [ordered]@{
    DesktopExe       = 'RustApps.exe'
    CliExe           = 'rustapps-cli.exe'
    PilotWorker      = 'RustApps-Update.exe'
    PilotNotices     = 'Python-Tcl-Tk.txt'
    PilotExe         = 'rustpilot.exe'
    UpdateScript     = 'self-update.ps1'
}
if ($requiresSignature) {
    $payload['RustAppsLicense'] = 'LICENSE.txt'
} else {
    $payload['WebViewInstaller'] = 'MicrosoftEdgeWebview2Setup.exe'
}

# La CI conserve les identifiants WiX. Le pilote extrait les noms finaux
# afin que Defender analyse aussi les extensions des fichiers installés.
$names = @{}
foreach ($id in $payload.Keys) {
    $names[$id] = if ($Update) { $payload[$id] } else { $id }
}
function Get-ReleasePath([string]$Path, [bool]$Directory) {
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.PSProvider.Name -ne 'FileSystem' -or $item.PSIsContainer -ne $Directory -or
        $item.FullName -notmatch '^[A-Za-z]:\\[^:]+$') { throw 'Chemin incorrect.' }
    $part = $item
    while ($null -ne $part) {
        if ($part.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Chemin redirigé.' }
        $part = if ($part -is [IO.DirectoryInfo]) { $part.Parent } else { $part.Directory }
    }
    return $item.FullName
}

function Get-ReleaseHashes {
    $package = Get-ReleasePath $Msi $false
    $directory = Get-ReleasePath $Extracted $true
    $entries = @(Get-ChildItem -LiteralPath $directory -Force)
    if ($entries.Count -ne $payload.Count) { throw 'Inventaire incomplet.' }
    $hashes = [ordered]@{ Msi = (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash }
    if ($hashes.Msi -ne $Sha256) { throw 'MSI différent.' }
    foreach ($id in $payload.Keys) {
        $entry = Get-Item -LiteralPath (Join-Path $directory $names[$id]) -Force
        if ($entry.PSIsContainer -or $entry.Name -cne $names[$id] -or !$entry.Length) {
            throw 'Contenu inattendu.'
        }
        $file = Get-ReleasePath $entry.FullName $false
        $hashes[$id] = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
    }
    return $hashes
}

function Assert-ReleaseDatabase {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $db = $null
    try {
        # Mode 0 = base en lecture seule. Ne jamais ouvrir de session MSI.
        $db = $installer.OpenDatabase($Msi, 0)
        $expected = @{
            ProductName = 'RustApps'
            Manufacturer = 'RustApps'
            ProductVersion = $Version
            UpgradeCode = '{D5659D19-E1EC-4407-B0E6-CF8A8CF8FB78}'
        }
        foreach ($key in $expected.Keys) {
            $view = $db.OpenView("SELECT Value FROM Property WHERE Property='$key'")
            try {
                [void]$view.Execute()
                $row = $view.Fetch()
                if (!$row -or $row.StringData(1) -cne $expected[$key]) { throw 'Identité incorrecte.' }
            } finally { [void]$view.Close() }
        }
        $view = $db.OpenView('SELECT `Name` FROM `_Tables` WHERE `Name`=''CustomAction''')
        try {
            [void]$view.Execute()
            if ($view.Fetch()) { throw 'Table CustomAction interdite.' }
        } finally { [void]$view.Close() }
        $view = $db.OpenView('SELECT `Shortcut`, `Directory_`, `Name`, `Target`, `Arguments`, `WkDir` FROM `Shortcut`')
        try {
            [void]$view.Execute()
            $row = $view.Fetch()
            if (!$row -or $row.StringData(1) -cne 'StartApp' -or
                $row.StringData(2) -cne 'ProgramMenuFolder' -or $row.StringData(3) -cne 'RustApps' -or
                $row.StringData(4) -cne '[#DesktopExe]' -or $row.StringData(5) -or
                $row.StringData(6) -cne 'INSTALLFOLDER' -or $view.Fetch()) {
                throw 'Raccourci du menu Démarrer incorrect.'
            }
        } finally { [void]$view.Close() }
        $view = $db.OpenView('SELECT File, FileName, FileSize FROM File')
        try {
            [void]$view.Execute()
            $seen = @{}
            while ($row = $view.Fetch()) {
                $id = $row.StringData(1)
                $name = ($row.StringData(2) -split '\|')[-1]
                if ($id -cnotin $payload.Keys -or $seen.ContainsKey($id) -or $name -cne $payload[$id]) {
                    throw 'Fichier MSI incorrect.'
                }
                $file = Get-Item -LiteralPath (Join-Path $Extracted $names[$id])
                if ($file.Length -ne $row.IntegerData(3)) { throw 'Taille incorrecte.' }
                $seen[$id] = $true
            }
            if ($seen.Count -ne $payload.Count) { throw 'Table File incomplète.' }
        } finally { [void]$view.Close() }
    } finally {
        if ($null -ne $db) { [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($db) }
        [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($installer)
    }
}

function Assert-MicrosoftFile([string]$File, [string]$OriginalName) {
    $signature = Get-AuthenticodeSignature -LiteralPath $File
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($File)
    if ($signature.Status -ne 'Valid' -or
        $signature.SignerCertificate.Subject -notmatch '(?:^|, )O=Microsoft Corporation(?:,|$)' -or
        $info.OriginalFilename -ne $OriginalName) { throw 'Origine Microsoft non confirmée.' }
}

function Get-RustAppsSigner($Signature) {
    $cert = $Signature.SignerCertificate
    if ($Signature.Status -ne 'Valid' -or $Signature.SignatureType -ne 'Authenticode' -or
        !$Signature.TimeStamperCertificate -or !$cert -or $cert.Subject -eq $cert.Issuer) {
        throw 'Signature Authenticode ou horodatage invalide.'
    }
    $eku = $cert.Extensions['2.5.29.37']
    if (!$eku -or '1.3.6.1.5.5.7.3.3' -notin $eku.EnhancedKeyUsages.Value) {
        throw 'Certificat de signature de code requis.'
    }
    $sha = [Security.Cryptography.SHA256]::Create()
    try { return [BitConverter]::ToString($sha.ComputeHash($cert.RawData)).Replace('-', '').ToLowerInvariant() }
    finally { $sha.Dispose() }
}

function Get-ExpectedRustAppsSigner {
    # L'identité de référence doit toujours provenir de l'extérieur du paquet.
    if ($Update) {
        $local = [Environment]::GetFolderPath('LocalApplicationData')
        $installed = Join-Path $local 'Programs\RustApps\self-update.ps1'
        if (Test-Path -LiteralPath $installed) {
            $installed = Get-ReleasePath $installed $false
            $lock = [IO.File]::Open($installed, 'Open', 'Read', 'Read')
            try {
                $signature = Get-AuthenticodeSignature -LiteralPath $installed
                if ($signature.Status -ne 'NotSigned') { return Get-RustAppsSigner $signature }
                # Une signature retirée ou un bloc abîmé ne doit jamais rouvrir
                # la procédure de transition depuis les anciennes versions.
                $current = Get-ItemPropertyValue -LiteralPath 'HKCU:\Software\RustApps\Installer' -Name Version
                if (!$current -or [version]$current -gt [version]'1.2.10' -or
                    [IO.File]::ReadAllText($installed) -match '# SIG #') { throw 'Signature installée absente.' }
            } finally { $lock.Dispose() }
        } elseif (Test-Path -LiteralPath 'HKCU:\Software\RustApps\Installer') {
            $current = Get-ItemPropertyValue -LiteralPath 'HKCU:\Software\RustApps\Installer' -Name Version
            if (!$current -or [version]$current -gt [version]'1.2.10') { throw 'Script signé installé absent.' }
        }
    }
    $pin = $env:RUSTAPPS_SIGNER_SHA256
    if ($pin -notmatch '\A[0-9a-fA-F]{64}\z') { throw 'Certificat de référence absent.' }
    return $pin.ToLowerInvariant()
}

function Get-ApprovedUnsignedRevision {
    # Exception de transition limitée au pilote de mise à jour et au canal
    # non signé. Les vérifications de fabrication restent intégralement signées.
    if (!$Update) { return }
    $catalogue = [version]$Version -gt [version]'1.2.39'
    if (!$catalogue -and $Version -notmatch '\A1\.2\.(1[5-9]|2[0-9]|3[0-8])\z') { return }
    $signature = Get-AuthenticodeSignature -LiteralPath $Msi
    if ($signature.Status -ne 'NotSigned') { return }
    $current = Get-ItemPropertyValue -LiteralPath 'HKCU:\Software\RustApps\Installer' -Name Version
    $legacy = $current -in '1.2.10','1.2.14','1.2.15','1.2.20','1.2.21','1.2.22','1.2.23','1.2.24','1.2.25','1.2.26','1.2.27','1.2.28','1.2.29','1.2.30','1.2.31','1.2.32','1.2.33','1.2.34','1.2.35','1.2.36','1.2.37'
    if (($catalogue -and ([version]$current -lt [version]'1.2.39' -or $current -cne ([version]$current).ToString(3))) -or
        (!$catalogue -and !$legacy) -or [version]$current -ge [version]$Version) {
        throw 'Installation de départ non autorisée.'
    }
    $local = [Environment]::GetFolderPath('LocalApplicationData')
    $root = Join-Path $local 'Programs\RustApps'
    $expectedScript = if ($current -eq '1.2.10') {
        '7b2aebe4c7d2d877864f9e92bca267aab24fb2766f830dfc92a8384f7a859525'
    } elseif ($catalogue -or $current -eq '1.2.37') {
        'c3ad165e3b2d47d3a23e68f545a2908c0f38d7eaaa5988aab193fffddad5259e'
    } else {
        'fb0e98da0298d8e82f3cccd437a272a86879c62aa25a61750a64e8d2f5dee4b6'
    }
    foreach ($rel in 'self-update.ps1','RustPilot\RustApps-Update.exe','rustapps-cli.exe') {
        $path = Get-ReleasePath (Join-Path $root $rel) $false
        if ((Get-AuthenticodeSignature -LiteralPath $path).Status -ne 'NotSigned') {
            throw 'Mise à jour non signée interdite sur cette installation.'
        }
        if ($rel -eq 'self-update.ps1' -and (Get-FileHash -LiteralPath $path).Hash -ne $expectedScript) {
            throw 'Script de départ non reconnu.'
        }
    }
    foreach ($id in 'DesktopExe','CliExe','PilotExe','PilotWorker','UpdateScript') {
        $path = Get-ReleasePath (Join-Path $Extracted $names[$id]) $false
        if ((Get-AuthenticodeSignature -LiteralPath $path).Status -ne 'NotSigned') {
            throw 'Signature absente, invalide ou partielle.'
        }
    }
    # Cette permission distincte du canal des Releases est écrite après revue
    # du MSI exact. Aucun chemin, hôte, argument ou réglage fourni par le client.
    $text = Read-RustAppsRegistry
    if ($text -cnotmatch '\A([0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,5}) windows-([0-9a-f]{40}) ([1-9][0-9]{0,9}) ([0-9a-f]{64})\r?\n?\z') {
        throw 'Référence du MSI absente.'
    }
    if ($Matches[1] -cne $Version -or [long]$Matches[3] -ne (Get-Item -LiteralPath $Msi).Length -or
        $Matches[4] -ne $Sha256 -or $Matches[4] -ne (Get-FileHash -LiteralPath $Msi).Hash) {
        throw 'Aucune autorisation pour ce MSI.'
    }
    $revision = $Matches[2]
    if ($catalogue) {
        # Le registre historique ne suffit jamais pour une nouvelle version.
        $identity = "rustapps RustApps $Version windows-$revision RustApps-$Version-x64.msi $($Matches[3]) $($Matches[4])"
        $verifier = Get-ReleasePath (Join-Path $PSScriptRoot 'Test-SuiteApproval.ps1') $false
        try {
            $receipt = & $verifier -Identity $identity
            if ($receipt -isnot [string] -or $receipt -cne 'OK') { throw 'Signature' }
        } catch { throw 'RUSTAPPS_CATALOGUE' }
    }
    return $revision
}

function Read-RustAppsRegistry {
    $endpoint = 'https://raw.githubusercontent.com/devnsanchez/RustApps/main/docs/rustapps-msi-v1.txt'
    $request = [Net.HttpWebRequest]::Create($endpoint)
    $request.AllowAutoRedirect = $false
    $request.UseDefaultCredentials = $false
    $request.Timeout = 15000
    $request.ReadWriteTimeout = 15000
    $response = $request.GetResponse()
    try {
        if ([int]$response.StatusCode -ne 200 -or $response.ResponseUri.AbsoluteUri -cne $endpoint) {
            throw 'Source du contrôle indisponible.'
        }
        $stream = $response.GetResponseStream()
        $buffer = New-Object byte[] 257
        $count = 0
        do {
            $n = $stream.Read($buffer, $count, $buffer.Length - $count)
            $count += $n
            if ($count -gt 256) { throw 'Réponse de contrôle trop longue.' }
        } while ($n -gt 0)
        return [Text.Encoding]::ASCII.GetString($buffer,0,$count)
    } finally { $response.Dispose() }
}

function Assert-RustAppsSignatures($Hashes) {
    $pin = Get-ExpectedRustAppsSigner
    foreach ($id in 'Msi', 'DesktopExe', 'CliExe', 'PilotExe', 'PilotWorker', 'UpdateScript') {
        $path = if ($id -eq 'Msi') { $Msi } else { Join-Path $Extracted $names[$id] }
        $copy = $null
        try {
            # Les entrées WiX de 7-Zip n'ont pas d'extension. Windows doit
            # pouvoir sélectionner le bon fournisseur Authenticode.
            if ($id -ne 'Msi' -and !$Update) {
                $temp = Get-ReleasePath ([IO.Path]::GetTempPath()) $true
                $file = [guid]::NewGuid().ToString('N') + [IO.Path]::GetExtension($payload[$id])
                $destination = Join-Path $temp $file
                [IO.File]::Copy($path, $destination, $false)
                $copy = $destination
                $path = $copy
            }
            $lock = [IO.File]::Open($path, 'Open', 'Read', 'Read')
            try {
                if ((Get-FileHash -InputStream $lock -Algorithm SHA256).Hash -ne $Hashes[$id]) {
                    throw 'Fichier modifié avant le contrôle de signature.'
                }
                $actual = Get-RustAppsSigner (Get-AuthenticodeSignature -LiteralPath $path)
                if ($actual -cne $pin) { throw 'Certificat de signature inattendu.' }
            } finally { $lock.Dispose() }
        } finally {
            if ($copy) { [IO.File]::Delete($copy) }
        }
    }
    return $pin
}

function Get-RustAppsScriptSource([string]$SignedScript) {
    # Le bloc final a déjà été validé par Windows. Seul le saut de ligne
    # ajouté par l'outil de signature et le bloc complet peuvent être ôtés.
    $block = '\n# SIG # Begin signature block\n(?:# [A-Za-z0-9+/]+={0,2}\n)+# SIG # End signature block\n?\z'
    if ($SignedScript -cnotmatch $block) { throw 'Bloc Authenticode inattendu.' }
    return $SignedScript -creplace $block, ''
}

function Assert-RustAppsLicense([string]$File) {
    if ((Get-Item -LiteralPath $File).Length -gt 8192) { throw 'Licence RustApps trop volumineuse.' }
    $utf8 = [Text.UTF8Encoding]::new($false, $true)
    $text = $utf8.GetString([IO.File]::ReadAllBytes($File)).Replace("`r`n", "`n")
    if ($text -cnotmatch '\AMIT License\n\nCopyright \(c\) [0-9]{4} devnsanchez[^\n]*\n\nPermission is hereby granted,' -or
        $text -cnotmatch 'THE SOFTWARE IS PROVIDED "AS IS"' -or
        $text -cnotmatch 'OTHER DEALINGS IN THE\s+SOFTWARE\.\n?\z' -or
        $text -match '[\x00-\x08\x0B-\x1F]') { throw 'Licence MIT de RustApps incorrecte.' }
    if (!$Update) {
        $repo = Split-Path -Parent (Split-Path -Parent $ReferenceScript)
        $source = Get-ReleasePath (Join-Path $repo 'LICENSE') $false
        $expected = $utf8.GetString([IO.File]::ReadAllBytes($source)).Replace("`r`n", "`n")
        if (![string]::Equals($expected, $text, [StringComparison]::Ordinal)) { throw 'Licence différente des sources.' }
    }
}

function Assert-ReleaseContent {
    $programs = @('DesktopExe', 'CliExe')
    if ($requiresSignature) { $programs += 'PilotExe','PilotWorker' }
    foreach ($id in $programs) {
        $info = [Diagnostics.FileVersionInfo]::GetVersionInfo((Join-Path $Extracted $names[$id]))
        if ($info.FileVersion -notin @($Version, "$Version.0")) { throw 'Version EXE incorrecte.' }
        if ($requiresSignature -and ($info.ProductName -cne 'RustApps' -or $info.ProductVersion -cne $Version)) {
            throw 'Identité de produit incorrecte.'
        }
    }
    if ($requiresSignature) {
        Assert-RustAppsLicense (Join-Path $Extracted $names.RustAppsLicense)
    } else {
        Assert-MicrosoftFile (Join-Path $Extracted $names.WebViewInstaller) 'MicrosoftEdgeUpdateSetup.exe'
    }
    # Le script de la prochaine version peut différer de la copie installée.
    # Sa comparaison aux sources est réservée à la fabrication.
    if ($Update) { return }
    $scriptFile = $ReferenceScript
    $utf8 = [Text.UTF8Encoding]::new($false, $true)
    $source = $utf8.GetString([IO.File]::ReadAllBytes($scriptFile)).Replace("`r`n", "`n")
    $embedded = $utf8.GetString([IO.File]::ReadAllBytes((Join-Path $Extracted 'UpdateScript'))).Replace("`r`n", "`n")
    if ($requiresSignature) { $embedded = Get-RustAppsScriptSource $embedded }
    if (![string]::Equals($source, $embedded, [StringComparison]::Ordinal)) { throw 'Script différent.' }
}

function Get-ReleaseScanner {
    $platform = Join-Path ([Environment]::GetFolderPath('CommonApplicationData')) 'Microsoft\Windows Defender\Platform'
    $directory = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'Windows Defender'
    if (Test-Path -LiteralPath $platform -PathType Container) {
        $latest = Get-ChildItem -LiteralPath $platform -Directory |
            Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+(-\d+)?$' } |
            Sort-Object { [version]($_.Name.Split('-')[0]) } -Descending | Select-Object -First 1
        if ($latest) { $directory = $latest.FullName }
    }
    $file = Get-ReleasePath (Join-Path $directory 'MpCmdRun.exe') $false
    Assert-MicrosoftFile $file 'MpCmdRun.exe'
    return $file
}

function Get-ReleaseProtection([string]$Destination = '') {
    $state = Get-CimInstance -Namespace 'root/Microsoft/Windows/Defender' -ClassName MSFT_MpComputerStatus
    if (!$state.AMServiceEnabled -or !$state.AntivirusEnabled -or !$state.RealTimeProtectionEnabled -or
        $state.AMRunningMode -ne 'Normal' -or $state.DefenderSignaturesOutOfDate -ne $false -or
        !$state.AntivirusSignatureVersion -or !$state.AMEngineVersion) { throw 'Protection indisponible.' }
    # Une analyse sans alerte est insuffisante si la menace précédemment
    # signalée sur RustApps est autorisée par la stratégie locale.
    $preferences = Get-CimInstance -Namespace 'root/Microsoft/Windows/Defender' -ClassName MSFT_MpPreference -Property ThreatIDDefaultAction_Ids,ThreatIDDefaultAction_Actions
    if (!$preferences) { throw 'RUSTAPPS_DEFENDER_POLICY' }
    $ids = @($preferences.ThreatIDDefaultAction_Ids | Where-Object { $null -ne $_ })
    $actions = @($preferences.ThreatIDDefaultAction_Actions | Where-Object { $null -ne $_ })
    if ($ids.Count -ne $actions.Count) { throw 'RUSTAPPS_DEFENDER_POLICY' }
    for ($i = 0; $i -lt $ids.Count; $i++) {
        if ($ids[$i] -eq 2147731250 -and $actions[$i] -notin 1,2,3,10) { throw 'RUSTAPPS_DEFENDER_ALLOW' }
    }
    # Une alerte sur ces mêmes chemins peut précéder le début de l'analyse.
    # Ne jamais reproduire les ressources ni les noms de menace dans le rapport.
    $detections = Get-CimInstance -Namespace 'root/Microsoft/Windows/Defender' -ClassName MSFT_MpThreatDetection -Property Resources
    foreach ($detection in $detections) {
        foreach ($resource in $detection.Resources) {
            if ($resource -and $Destination -and $resource.IndexOf("$Destination\", [StringComparison]::OrdinalIgnoreCase) -ge 0) {
                throw 'RUSTAPPS_DEFENDER_DESTINATION'
            }
            if ($resource -and ($resource.IndexOf($Msi, [StringComparison]::OrdinalIgnoreCase) -ge 0 -or
                $resource.IndexOf("$Extracted\", [StringComparison]::OrdinalIgnoreCase) -ge 0)) {
                throw 'RUSTAPPS_DEFENDER_PACKAGE'
            }
        }
    }
    return $state
}

function Invoke-ReleaseScanner([string]$File) {
    # Les sorties natives peuvent contenir des chemins locaux.
    $info = [Diagnostics.ProcessStartInfo]::new($scanner)
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.WorkingDirectory = [IO.Path]::GetDirectoryName($scanner)
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    if ($File.Contains('"')) { throw 'Chemin incorrect.' }
    $info.Arguments = '-Scan -ScanType 3 -File "' + $File + '"'
    $process = [Diagnostics.Process]::Start($info)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        if (!$process.WaitForExit(900000)) { throw 'Délai dépassé.' }
        [Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($stdout, $stderr))
        if ($process.ExitCode -ne 0 -or $stderr.Result.Trim() -or
            $stdout.Result -notmatch '(?im)found no threats\.\s*$|aucune menace (n.a été )?détectée') {
            throw 'Analyse refusée ou incomplète.'
        }
    } finally { $process.Dispose() }
}

function Assert-ReleaseEvents([long]$Bookmark, [string[]]$Paths, [long]$Since = 0, [long]$SinceTime = 0) {
    # Un code retour nul est également possible après une remédiation.
    $first = if ($Since) { $Since } else { $Bookmark }
    for ($retry = 0; $retry -lt 30; $retry++) {
        $events = @(Get-WinEvent -LogName $log -FilterXPath "*[System[EventRecordID >= $first]]")
        if ($Bookmark -notin $events.RecordId) { throw 'Journal incomplet.' }
        if ($Since) {
            # Relire aussi les événements pendant msiexec et vérifier que le journal
            # contient toujours le repère exact du dernier contrôle avant installation.
            $origin = @($events | Where-Object RecordId -eq $Since)
            if ($Since -ge $Bookmark -or $origin.Count -ne 1 -or
                $origin[0].TimeCreated.ToUniversalTime().Ticks -ne $SinceTime) {
                throw "Historique de l’installation incomplet."
            }
        }
        $done = @{}
        $seen = @{}
        foreach ($event in $events) {
            if ($event.RecordId -le $first) { continue }
            if ($event.Id -in @(
                1002,1005,1006,1007,1008,1015,1116,1117,1118,1119,1120,2000,2001,2002,2003,2010,2011,2012,2013,3002,5001,5010,5012
            )) { throw 'Alerte ou interruption.' }
            if ($event.RecordId -le $Bookmark -or $event.Id -notin 1000,1001) { continue }
            $fields = @{}
            foreach ($field in ([xml]$event.ToXml()).Event.EventData.Data) {
                $fields[$field.Name] = $field.'#text'
            }
            $id = $fields['Scan ID']
            if (!$id) { throw "Identifiant d’analyse manquant." }
            # Lecture du journal en ordre inverse. Chaque fin doit suivre
            # le démarrage du même contrôle, sur le fichier exact.
            if ($event.Id -eq 1001) { $done[$id] = $true }
            elseif ($done[$id] -and $fields['Scan Resources']) { $seen[$fields['Scan Resources']] = $true }
        }
        if (!@($Paths | Where-Object { !$seen["file:_$_"] }).Count) { return }
        Start-Sleep -Milliseconds 250
    }
    throw "Preuves de fin d’analyse manquantes."
}

function Get-InstalledHashes($Files) {
    if ((Get-FileHash -LiteralPath $Msi -Algorithm SHA256).Hash -ne $Sha256) { throw 'MSI différent.' }
    $hashes = @{}
    foreach ($name in $Files.Keys) {
        $file = Get-ReleasePath $Files[$name] $false
        $entry = Get-Item -LiteralPath $file -Force
        if ($entry.Name -cne $name -or !$entry.Length) { throw 'Composant installé incorrect.' }
        $hashes[$name] = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
    }
    return $hashes
}

function Confirm-InstalledFiles {
    if ($PreviousEvent -le 0 -or $PreviousTime -le 0 -or $PreviousEvent -ge $bookmark) {
        throw 'Preuve précédente absente.'
    }
    $files = [ordered]@{}
    foreach ($id in $payload.Keys) {
        $root = if ($id -in 'DesktopExe','CliExe','UpdateScript') { $Extracted } else { Join-Path $Extracted 'RustPilot' }
        $files[$payload[$id]] = Join-Path $root $payload[$id]
    }
    if ($files.Count -ne 7) { throw 'Inventaire installé incomplet.' }
    $before = Get-InstalledHashes $files
    foreach ($file in $files.Values) { Invoke-ReleaseScanner $file }
    Assert-ReleaseEvents $bookmark $files.Values $PreviousEvent $PreviousTime
    $after = Get-InstalledHashes $files
    foreach ($name in $files.Keys) {
        if ($before[$name] -cne $after[$name]) { throw 'Fichier installé modifié.' }
    }
    $state = Get-ReleaseProtection
    if ($initial.AntivirusSignatureVersion -cne $state.AntivirusSignatureVersion -or
        $initial.AMEngineVersion -cne $state.AMEngineVersion) { throw 'Nouvelle analyse requise.' }
    Assert-ReleaseEvents $bookmark $files.Values $PreviousEvent $PreviousTime
    # Ce résultat distinct ne peut pas servir de preuve avant installation.
    return [pscustomobject]@{
        Product = 'RustApps'
        Version = $Version
        SHA256 = $Sha256.ToLowerInvariant()
        Defender = 'OK'
        InstalledHashes = $after
        PreviousEvent = $PreviousEvent
        PreviousTime = $PreviousTime
        EngineVersion = $state.AMEngineVersion
        SignatureVersion = $state.AntivirusSignatureVersion
    }
}

$stage = 'version ou empreinte retirée'
try {
    if (([version]$Version).ToString(3) -in '1.2.2','1.2.3','1.2.4','1.2.7','1.2.33','1.2.34' -or $Sha256 -in @(
        '86fb4c7eb535f5ffc558ae0b270a9afa8a6c5716d292fd8c5f827b9c28f44b9e',
        'a2397a69b8f57fbc6f1217020e2c15b8783b8ad629e454cc8a820fd4b538e6c7',
        'f227605f6d92ebee38c9b6a57cfd20ef6ae1e359d40da20785dab3f04b3d1b50',
        '4bd5c5d4880ca4fa70720e6210d6be82d61bcfd52b207e81c2b6c8f39e86d6e9',
        '1a00dd46f54aad34cd28ecc8c5ce94cc914f0a525b95d66f66e026caa71d1ef4',
        '7160fc0c6c90cec55a354a5408f9d27ef5bc45cc77b9f1f15f21a958f8c6d3c8'
    )) { throw 'MSI retiré.' }
    $stage = 'paramètres locaux'
    if ([Environment]::OSVersion.Platform -ne 'Win32NT' -or [IO.Path]::GetExtension($Msi) -ne '.msi') { throw 'MSI Windows requis.' }
    $Msi = Get-ReleasePath $Msi $false
    $destinationRoot = ''
    if ($Update -or $VerifyInstalled) {
        # Contrôler aussi les alertes sur la destination avant toute écriture du MSI.
        $destinationRoot = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Programs\RustApps'
        if ($VerifyInstalled) { $Extracted = $destinationRoot }
    }
    $Extracted = Get-ReleasePath $Extracted $true
    $stage = 'état, signature, historique des détections ou journal de Microsoft Defender'
    $scanner = Get-ReleaseScanner
    $initial = Get-ReleaseProtection $destinationRoot
    $log = 'Microsoft-Windows-Windows Defender/Operational'
    $start = Get-WinEvent -LogName $log -MaxEvents 1
    $bookmark = $start.RecordId
    if ($VerifyInstalled) {
        $stage = 'contrôle des sept composants installés et du journal après installation'
        Confirm-InstalledFiles | ConvertTo-Json -Compress
        return
    }
    if ($PreviousEvent -or $PreviousTime) {
        # Une alerte tardive peut viser la première extraction, déjà supprimée.
        $history = @(Get-WinEvent -LogName $log -FilterXPath "*[System[EventRecordID >= $PreviousEvent]]")
        $origin = @($history | Where-Object RecordId -eq $PreviousEvent)
        if ($origin.Count -ne 1 -or $origin[0].TimeCreated.ToUniversalTime().Ticks -ne $PreviousTime) {
            throw 'Historique incomplet.'
        }
        foreach ($record in $history) {
            if ($record.Id -in 1006,1007,1008,1015,1116,1117,1118,1119,1120 -and
                $record.ToXml() -match 'RustApps|DesktopExe|PilotWorker|PilotExe|CliExe|WebViewInstaller|UpdateScript') {
                throw 'Alerte associée à RustApps pendant la mise à jour.'
            }
        }
    }
    $stage = 'empreinte initiale ou inventaire des sept fichiers'
    $before = Get-ReleaseHashes
    if ($requiresSignature) {
        $stage = 'signature Authenticode, horodatage ou certificat de RustApps'
        $approvedRevision = Get-ApprovedUnsignedRevision
        if (!$approvedRevision) { $signer = Assert-RustAppsSignatures $before }
    }
    $stage = 'identité, version, actions ou table des fichiers du MSI'
    Assert-ReleaseDatabase
    $stage = 'versions des exécutables, licence, signature WebView ou script embarqué'
    Assert-ReleaseContent
    $stage = 'analyse Microsoft Defender interrompue, incomplète ou en alerte'
    $paths = @($Msi) + @($payload.Keys | ForEach-Object { Join-Path $Extracted $names[$_] })
    foreach ($path in $paths) { Invoke-ReleaseScanner $path }
    Assert-ReleaseEvents $bookmark $paths
    $stage = 'suppression ou modification pendant le contrôle'
    $after = Get-ReleaseHashes
    foreach ($key in $before.Keys) {
        if ($before[$key] -ne $after[$key]) { throw 'Empreinte modifiée.' }
    }
    $stage = 'alerte ou état final de Microsoft Defender non confirmé'
    $state = Get-ReleaseProtection $destinationRoot
    Assert-ReleaseEvents $bookmark $paths
    $stage = 'moteur ou signatures Defender modifiés pendant le contrôle'
    if ($initial.AntivirusSignatureVersion -cne $state.AntivirusSignatureVersion -or
        $initial.AMEngineVersion -cne $state.AMEngineVersion) { throw 'Nouvelle analyse requise.' }
    $proof = [pscustomobject]@{
        Product = 'RustApps'
        Version = $Version
        SHA256 = $after.Msi.ToLowerInvariant()
        DesktopExeSHA256 = $after.DesktopExe.ToLowerInvariant()
        PayloadFiles = $payload.Count
        Defender = 'OK'
        EngineVersion = $state.AMEngineVersion
        SignatureVersion = $state.AntivirusSignatureVersion
        VerifiedUtc = [DateTime]::UtcNow.ToString('o')
    }
    if ($requiresSignature -and $approvedRevision) {
        $proof | Add-Member -NotePropertyName Authenticode -NotePropertyValue 'NotSigned'
        $proof | Add-Member -NotePropertyName ApprovedRevision -NotePropertyValue $approvedRevision
        if ([version]$Version -gt [version]'1.2.39') {
            $proof | Add-Member -NotePropertyName SignedCatalogue -NotePropertyValue 'v1'
        }
    } elseif ($requiresSignature) {
        $proof | Add-Member -NotePropertyName Authenticode -NotePropertyValue 'OK'
        $proof | Add-Member -NotePropertyName SignerSHA256 -NotePropertyValue $signer
    }
    if ($Update) {
        $hashes = @{}
        foreach ($id in $payload.Keys) { $hashes[$payload[$id]] = $after[$id].ToLowerInvariant() }
        $proof | Add-Member -NotePropertyName Hashes -NotePropertyValue $hashes
        $proof | Add-Member -NotePropertyName FirstEvent -NotePropertyValue $bookmark
        $proof | Add-Member -NotePropertyName FirstTime -NotePropertyValue $start.TimeCreated.ToUniversalTime().Ticks
        $proof | ConvertTo-Json -Compress
    } else { $proof }
} catch {
    if ($_.Exception.Message -cin 'RUSTAPPS_CATALOGUE','RUSTAPPS_DEFENDER_POLICY','RUSTAPPS_DEFENDER_ALLOW',
            'RUSTAPPS_DEFENDER_DESTINATION','RUSTAPPS_DEFENDER_PACKAGE') { throw $_.Exception.Message }
    throw "Contrôle RustApps interrompu ($stage)."
}
