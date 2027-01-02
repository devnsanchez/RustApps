#requires -Version 7.3
# Public metadata only when requested. Never sign, renew or fetch installers.
[CmdletBinding()]
param(
    [ValidateRange(0, 89)][int]$WarningDays = 14,
    [switch]$RequireMargin,
    [switch]$CheckPublic,
    [long]$Now = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$directory = Join-Path $PSScriptRoot '../docs/approvals-v1'
$verifier = Join-Path $PSScriptRoot '../pilot/tools/Test-SuiteApproval.ps1'
# Use exactly the embedded verifier, excluding its network entry point.
$ast = [System.Management.Automation.Language.Parser]::ParseFile($verifier, [ref]$null, [ref]$null)
$definition = @($ast.FindAll({
    param($node)
    $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and
        $node.Name -ceq 'Assert-SuiteApproval'
}, $false))
if ($definition.Count -ne 1) { throw 'Contrôleur du catalogue introuvable.' }
. ([scriptblock]::Create($definition[0].Extent.Text))
$files = @(Get-ChildItem -LiteralPath $directory -Filter '*.txt' -File)
if (!$files.Count) { throw 'Catalogue vide.' }
$issues = 0
$products = @{
    chroma='RustCore-Chroma'; rustapps='RustApps'; rustmeeter='RustMeeter'
    luma='RustFlix'; sillage='RustChrome'; aurora='RustSteam'; dorion='RustCord'
    rustify='RustIfy'; rustrecord='RustRecord'; rustsynapse='RustSynapse'
}
if ($files.BaseName -cnotcontains 'rustapps') { throw 'Autorisation RustApps absente.' }
foreach ($file in $files) {
    try {
        $document = [IO.File]::ReadAllText($file.FullName, [Text.UTF8Encoding]::new($false,$true)).Replace("`r`n","`n")
        $fields = $document.Split(' ')
        if ($fields.Length -ne 11 -or $fields[1] -cne $file.BaseName -or
            $products[$file.BaseName] -cne $fields[2]) { throw 'Produit incorrect.' }
        $identity = $fields[1..7] -join ' '
        if ((Assert-SuiteApproval $identity $document $Now) -cne 'OK') { throw 'Signature incorrecte.' }
        if ($file.BaseName -ceq 'rustapps') {
            $registry = [IO.File]::ReadAllText((Join-Path $directory '../rustapps-msi-v1.txt')).TrimEnd("`r","`n")
            if ($registry -cne ($fields[3,4,6,7] -join ' ') -or $fields[5] -cne "RustApps-$($fields[3])-x64.msi") {
                throw 'Le registre et le catalogue ne désignent pas le même MSI.'
            }
        }
        if ($CheckPublic) {
            $repo = $products[$file.BaseName]
            $headers = @{ Accept = 'application/vnd.github+json' }
            if ($env:GH_TOKEN) { $headers.Authorization = "Bearer $env:GH_TOKEN" }
            $release = Invoke-RestMethod -Uri "https://api.github.com/repos/devnsanchez/$repo/releases/latest" -Headers $headers -MaximumRedirection 0 -TimeoutSec 30
            $assets = @($release.assets | Where-Object name -CEQ $fields[5])
            if ($release.tag_name -cne $fields[4] -or $release.draft -ne $false -or $release.prerelease -ne $false -or
                $assets.Count -ne 1 -or $assets[0].state -cne 'uploaded' -or
                $assets[0].size -ne [long]$fields[6] -or $assets[0].digest -cne "sha256:$($fields[7])" -or
                $assets[0].browser_download_url -cne "https://github.com/devnsanchez/$repo/releases/download/$($fields[4])/$($fields[5])") {
                throw 'Publication GitHub différente du fichier autorisé.'
            }
        }
        $expiry = [long]$fields[9]
        $date = [DateTimeOffset]::FromUnixTimeSeconds($expiry).ToString('yyyy-MM-dd HH:mm')
        $label = "$($file.BaseName) $($fields[3]) · validité jusqu’au $date UTC"
        if ($expiry - $Now -le $WarningDays * 86400) {
            Write-Warning "$label · renouvellement à préparer"
            if ($RequireMargin) { $issues++ }
        } else { Write-Output $label }
    } catch {
        Write-Warning "$($file.Name) · $($_.Exception.Message)"
        $issues++
    }
}
if ($issues) { throw "$issues autorisation(s) à vérifier." }
