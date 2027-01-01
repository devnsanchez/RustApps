# Contrôles propres au banc jetable du canal signé. Aucun téléchargement ni lancement.
function Get-RustAppsBaseline1236 {
    # Seul le paquet historique de départ peut être non signé.
    return @{
        Revision = '97633578abfa8dd3a972941d7192f90bf2362508'
        Bytes = 19968000
        Sha256 = '523910b0df60f61c5371cedf6c439c598fcc37ae992355e5cf5bc87e962f51e0'
        Files = @{
            'RustApps.exe' = 'AE01C1A18476B75B541BFDC4396D32ACD0AE6EEA7C1DB3975EC5CB9A5EBCE032'
            'rustapps-cli.exe' = '3A9C92FA63D00BDD5BDCF7AF841885874127DFD087C1437BF82FD4DC433C92B3'
            'self-update.ps1' = 'FB0E98DA0298D8E82F3CCCD437A272A86879C62AA25A61750A64E8D2F5DEE4B6'
            'RustPilot\rustpilot.exe' = '5930D9711697584D419D0CA25241D5B26A796A0348CC278E8AE1054C110BBAF9'
            'RustPilot\RustApps-Update.exe' = '8BFEA85311981111EB4D188B8CD39482814CE55D30B030962089617AB90A40B9'
            'RustPilot\Python-Tcl-Tk.txt' = '395C3A0314F33B28BA829883E983A7E93BC51B7DA5C5F54E1981C805F186943D'
            'RustPilot\LICENSE.txt' = '3253A1DEA1519523C1FDABCD1D1DA5C9FD4527D9BA44FB9B7761BBCB4E52272D'
        }
    }
}

function Assert-RustAppsUpgradeFiles([string]$Directory, [hashtable]$Hashes) {
    $files = (Get-RustAppsBaseline1236).Files.Keys
    foreach ($folder in $Directory, (Join-Path $Directory 'RustPilot')) {
        $item = Get-Item -LiteralPath $folder -Force -ErrorAction Stop
        if (!$item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Dossier de qualification incorrect.'
        }
    }
    $installed = @(Get-ChildItem -LiteralPath $Directory -Recurse -Force -File -ErrorAction Stop)
    if ($Hashes.Count -ne 7 -or $installed.Count -ne 7) { throw 'Sept fichiers RustApps requis.' }
    foreach ($item in $installed) {
        $relative = [IO.Path]::GetRelativePath($Directory, $item.FullName)
        if ($relative -cnotin $files -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            $Hashes[$relative] -cnotmatch '\A[0-9A-F]{64}\z' -or
            (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash -cne $Hashes[$relative]) {
            throw "Fichier installé inattendu ou modifié ($relative)."
        }
    }
}

function Assert-RustAppsUpgradeDiagnostic($ExitCode, [string[]]$Lines) {
    # Cargo retourne aussi zéro si le filtre --exact ne trouve plus le test.
    $report = @($Lines | Where-Object { ![string]::IsNullOrWhiteSpace($_) })
    if ($ExitCode -isnot [int] -or $ExitCode -ne 0 -or $report.Count -ne 3 -or
        $report[0] -cne 'running 1 test' -or
        $report[1] -cne 'test rustapps::tests::isolated_msi_diagnostic ... ok' -or
        $report[2] -cnotmatch '\Atest result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out; finished in [0-9]+(?:\.[0-9]+)?s\z') {
        throw 'Diagnostic de démarrage absent, ambigu ou en échec.'
    }
}

function Assert-RustAppsUpgradeProfile([string]$Marker, [bool]$Fresh, [string]$Proof) {
    if ($Fresh) {
        if (Test-Path -LiteralPath $Marker) { throw 'Fichier inattendu dans le profil neuf.' }
    } elseif (!$Proof -or !(Test-Path -LiteralPath $Marker -PathType Leaf) -or
        (Get-Content -LiteralPath $Marker -Raw) -cne $Proof) {
        throw 'Profil non conservé.'
    }
}

function Assert-RustAppsUpgradeOffer([string]$Id, $Offer) {
    $repo = @{ luma='RustFlix'; sillage='RustChrome'; chroma='RustCore-Chroma' }[$Id]
    $version = $Offer.version
    $names = switch -CaseSensitive ($Id) {
        'luma' { "RustPilot-luma-$version-windows-x64.msi" }
        'sillage' { "RustChrome-Setup-$version-x64.exe" }
        'chroma' {
            "RustPilot-chroma-$version-windows-x64.msi"
            "RustPilot-chroma-$version-windows-x64-setup.exe"
        }
        default { throw 'Produit inconnu.' }
    }
    if ($Offer.app -cne $Id -or $Offer.repo -cne $repo -or $Offer.asset -cnotin @($names) -or
        $Offer.native -isnot [bool] -or !$Offer.native -or $Offer.pending -isnot [bool] -or $Offer.pending -or
        $Offer.install -isnot [bool] -or !$Offer.install -or $Offer.current -isnot [bool] -or $Offer.current -or
        $Offer.size -isnot [long] -or $Offer.size -le 0 -or $version -cnotmatch '\A[0-9]+\.[0-9]+\.[0-9]+\z' -or
        $Offer.sha256 -cnotmatch '\A[a-f0-9]{64}\z' -or $Offer.commit -cnotmatch '\A[a-f0-9]{40}\z' -or
        $Offer.tag -cne "windows-$($Offer.commit)" -or
        $Offer.url -cne "https://github.com/devnsanchez/$repo/releases/download/windows-$($Offer.commit)/$($Offer.asset)") {
        throw "Offre non conforme pour $Id."
    }
}
