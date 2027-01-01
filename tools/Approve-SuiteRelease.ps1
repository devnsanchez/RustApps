#requires -Version 7.0
using namespace System.Security.Cryptography
using namespace System.Management.Automation.Language

<#
.SYNOPSIS
Prépare une autorisation de publication pour un installateur Windows déjà examiné.
.PARAMETER Reviewed
Confirme la provenance du fichier, les tests, les contrôles de sécurité et
l'accord explicite de diffusion de cette version. Aucune publication Git.
#>
[CmdletBinding(PositionalBinding=$false)]
param(
    [Parameter(Mandatory)]
    [ValidateSet('luma','chroma','sillage','dorion','rustmeeter','rustrecord',
        'rustsynapse','rustify','aurora','rustapps', IgnoreCase=$false)]
    [string]$App,
    [Parameter(Mandatory)]
    [ValidatePattern('\A(?:0|[1-9][0-9]{0,4})(?:\.(?:0|[1-9][0-9]{0,4})){2}\z')]
    [string]$Version,
    [Parameter(Mandatory)][string]$Installer,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-fA-F]{64}\z')][string]$Sha256,
    [Parameter(Mandatory)][switch]$Reviewed
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or !$Reviewed) { throw 'Windows et validation explicite de la publication requis.' }

function Get-ApprovalPath([string]$Path, [bool]$Directory) {
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.PSProvider.Name -ne 'FileSystem' -or $item.PSIsContainer -ne $Directory -or
        $item.FullName -notmatch '\A[A-Za-z]:\\[^:]+\z') { throw 'Chemin local incorrect.' }
    for ($part = $item; $null -ne $part; ) {
        if ($part.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Chemin redirigé.' }
        $part = if ($part -is [IO.DirectoryInfo]) { $part.Parent } else { $part.Directory }
    }
    return $item.FullName
}

function Assert-ApprovalProtection {
    $ns = 'root/Microsoft/Windows/Defender'
    $state = Get-CimInstance -Namespace $ns -ClassName MSFT_MpComputerStatus
    if (!$state.AMServiceEnabled -or !$state.AntivirusEnabled -or !$state.RealTimeProtectionEnabled -or
        $state.AMRunningMode -ne 'Normal' -or $state.DefenderSignaturesOutOfDate -ne $false -or
        !$state.AntivirusSignatureVersion -or !$state.AMEngineVersion) { throw 'Protection indisponible.' }
    $prefs = Get-CimInstance -Namespace $ns -ClassName MSFT_MpPreference
    $ids = @($prefs.ThreatIDDefaultAction_Ids | Where-Object { $null -ne $_ })
    $actions = @($prefs.ThreatIDDefaultAction_Actions | Where-Object { $null -ne $_ })
    if ($ids.Count -ne $actions.Count) { throw 'Règles de protection illisibles.' }
    for ($i = 0; $i -lt $ids.Count; $i++) {
        if ([long]$ids[$i] -eq 2147731250L -and [int]$actions[$i] -notin 1,2,3,10) {
            throw 'Autorisation de menace incompatible avec la diffusion.'
        }
    }
    $active = Get-CimInstance -Namespace $ns -ClassName MSFT_MpThreat -Filter 'ThreatID = 2147731250'
    foreach ($threat in $active) {
        if ($threat.IsActive -ne $false) { throw 'Menace active. Diffusion suspendue.' }
    }
}

function Get-ReviewedOffer([string]$Tools, [string]$File, [string]$Digest) {
    # Le pilote reconstitue lui-même le nom, le dépôt, le tag et l’URL. Le chemin
    # et les arguments restent des données distinctes du programme Python.
    $code = @'
import json, os, sys, urllib.error, urllib.request
from pathlib import Path

tools, key, version, name, sha = sys.argv[1:]
sys.path.insert(0, tools)
os.environ["LOCALAPPDATA"] = tools
import updater as u

path = Path(name)
if key == "rustapps":
    floor = "1.2.39"
elif key == "chroma":
    u.require(u.chroma_bundle(key, path.name), "Bundle Chroma requis.")
    floor = u.OFFICIAL_CHROMA_BUNDLE.version
else:
    floor = u.OFFICIAL_INSTALLERS[key].version
u.require(tuple(map(int, version.split("."))) > tuple(map(int, floor.split("."))), "Version trop ancienne.")
u.check_installer_release(key, version, sha)
u.require(path.is_file() and u.digest(path) == sha, "Empreinte locale différente.")
offer = u.release(key, u.latest(key, record_limit=False))
u.require(offer and offer.get("native") is True and offer["version"] == version
          and offer["asset"] == path.name and offer["size"] == path.stat().st_size
          and offer["sha256"] == sha, "La publication diffère du fichier examiné.")
plan = dict(app=key, repo=u.APPS[key].repo, **offer)
identity = u.catalogue_identity(plan, path)
if key == "rustify":
    u.check_rustify_sums(plan)

# Contrôler aussi le document public pour détecter une copie de travail en retard.
class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        raise RuntimeError("Redirection interdite.")

url = f"https://raw.githubusercontent.com/devnsanchez/RustApps/main/docs/approvals-v1/{key}.txt"
try:
    with urllib.request.build_opener(NoRedirect()).open(url, timeout=15) as response:
        u.require(response.status == 200 and response.geturl() == url, "Réponse inattendue.")
        raw = response.read(1025)
        u.require(0 < len(raw) <= 1024, "Document public invalide.")
        previous = raw.decode("ascii")
except urllib.error.HTTPError as error:
    if error.code != 404 or error.geturl() != url:
        raise
    previous = None
print(json.dumps(dict(identity=identity, previous=previous)))
'@
    $python = Get-Command python.exe -CommandType Application | Select-Object -First 1
    $info = [Diagnostics.ProcessStartInfo]::new($python.Source)
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    foreach ($arg in '-B','-I','-S','-X','utf8','-c',$code,$Tools,$App,$Version,$File,$Digest) {
        $info.ArgumentList.Add($arg)
    }
    $process = [Diagnostics.Process]::Start($info)
    try {
        $out = $process.StandardOutput.ReadToEndAsync()
        $err = $process.StandardError.ReadToEndAsync()
        if (!$process.WaitForExit(120000)) {
            $process.Kill()
            throw 'Délai de vérification de la publication dépassé.'
        }
        if ($process.ExitCode -ne 0 -or $err.Result -or $out.Result.Length -gt 4096) {
            throw 'Vérifiez la version, le fichier, son empreinte et la publication GitHub stable.'
        }
        return ($out.Result | ConvertFrom-Json -AsHashtable)
    } finally { $process.Dispose() }
}

function Assert-ApprovalProgress([string]$Identity, [string]$Previous, [long]$Now) {
    # Une autorisation expirée reste une preuve de version. Vérifier sa signature
    # à la date d’émission autorise le renouvellement des mêmes octets seulement.
    $record = [regex]::Match($Previous, '\ARustApps-v1 ((?:\S+ ){6}\S+) ([1-9][0-9]{9}) ')
    if (!$record.Success) { throw 'Autorisation antérieure illisible.' }
    $old = $record.Groups[1].Value
    $issued = [long]$record.Groups[2].Value
    $fields = $old.Split(' ')
    if ($issued -gt $Now -or $fields[0] -cne $App -or $fields[1] -cne $Identity.Split(' ')[1] -or
        (Assert-SuiteApproval -Identity $old -Document $Previous -Now $issued) -cne 'OK') {
        throw 'Autorisation antérieure inattendue.'
    }
    if ([version]$fields[2] -gt [version]$Version -or
        ([version]$fields[2] -eq [version]$Version -and $old -cne $Identity)) {
        throw 'Retour en arrière ou réutilisation différente de la même version.'
    }
}

$root = Split-Path -Parent $PSScriptRoot
$tools = Get-ApprovalPath (Join-Path $root 'pilot/tools') $true
$verifier = Get-ApprovalPath (Join-Path $tools 'Test-SuiteApproval.ps1') $false
$updater = Get-ApprovalPath (Join-Path $tools 'updater.py') $false
$file = Get-ApprovalPath $Installer $false
$digest = $Sha256.ToLowerInvariant()
$docs = Get-ApprovalPath (Join-Path $root 'docs') $true
$folder = Join-Path $docs 'approvals-v1'
$target = Join-Path $folder "$App.txt"
Assert-ApprovalProtection
$locks = [Collections.Generic.List[IO.FileStream]]::new()
try {
    foreach ($path in $file,$verifier,$updater) {
        $locks.Add([IO.File]::Open($path, 'Open', 'Read', 'Read'))
    }
    $errors = $null
    $ast = [Parser]::ParseFile($verifier, [ref]$null, [ref]$errors)
    $functions = @($ast.EndBlock.Statements | Where-Object {
        $_ -is [FunctionDefinitionAst] -and $_.Name -ceq 'Assert-SuiteApproval'
    })
    if ($errors -or $functions.Count -ne 1) { throw 'Contrôleur du catalogue invalide.' }
    $fn = $functions[0]
    $pins = @($fn.Body.FindAll({
        param($node)
        $node -is [AssignmentStatementAst] -and $node.Left.Extent.Text -ceq '$publicKey'
    }, $false))
    if ($pins.Count -ne 1 -or $pins[0].Right.Extent.Text -cnotmatch "^'[A-Za-z0-9+/]+={0,2}'$") {
        throw 'Clé publique de référence absente.'
    }
    . ([scriptblock]::Create($fn.Extent.Text))
    $offer = Get-ReviewedOffer $tools $file $digest
    $identity = $offer.identity
    $issued = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    if ($null -ne $offer.previous) { Assert-ApprovalProgress $identity $offer.previous $issued }
    [void][IO.Directory]::CreateDirectory($folder)
    $null = Get-ApprovalPath $folder $true
    $locks.Add([IO.FileStream]::new("$target.lock", [IO.FileMode]::CreateNew, [IO.FileAccess]::Write,
        [IO.FileShare]::None, 1, [IO.FileOptions]::DeleteOnClose))
    if (Test-Path -LiteralPath $target) {
        $null = Get-ApprovalPath $target $false
        if ((Get-Item -LiteralPath $target).Length -gt 1024) { throw 'Autorisation locale trop longue.' }
        $existing = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($target))
        Assert-ApprovalProgress $identity $existing $issued
    }
    Assert-ApprovalProtection
    $body = "RustApps-v1 $identity $issued $($issued + 90 * 86400)"
    $provider = [CngProvider]::MicrosoftSoftwareKeyStorageProvider
    $key = [CngKey]::Open('RustApps.SuiteApproval.v1', $provider, [CngKeyOpenOptions]::Silent)
    try {
        if ($key.IsMachineKey -or $key.IsEphemeral -or $key.Provider.Provider -cne $provider.Provider -or
            $key.Algorithm.Algorithm -cne 'RSA' -or $key.KeySize -ne 3072 -or
            $key.KeyUsage -ne [CngKeyUsages]::Signing -or $key.ExportPolicy -ne [CngExportPolicies]::None -or
            [Convert]::ToBase64String($key.Export([CngKeyBlobFormat]::GenericPublicBlob)) -cne $pins[0].Right.Extent.Text.Trim("'")) {
            throw 'Clé de signature incorrecte.'
        }
        $rsa = [RSACng]::new($key)
        try {
            $signature = $rsa.SignData([Text.Encoding]::ASCII.GetBytes($body),
                [HashAlgorithmName]::SHA256, [RSASignaturePadding]::Pss)
        } finally { $rsa.Dispose() }
    } finally { $key.Dispose() }
    $document = $body + ' ' + [Convert]::ToBase64String($signature) + [char]10
    $result = Assert-SuiteApproval $identity $document ([DateTimeOffset]::UtcNow.ToUnixTimeSeconds())
    if ($result -isnot [string] -or $result -cne 'OK' -or (Get-FileHash -LiteralPath $file).Hash -ne $digest) {
        throw 'Contrôle final de la publication refusé.'
    }
    $temporary = Join-Path $folder ([IO.Path]::GetRandomFileName())
    $stream = [IO.File]::Open($temporary, 'CreateNew', 'Write', 'None')
    try {
        try {
            $bytes = [Text.Encoding]::ASCII.GetBytes($document)
            $stream.Write($bytes, 0, $bytes.Length)
            $stream.Flush($true)
        } finally { $stream.Dispose() }
        [IO.File]::Move($temporary, $target, $true)
    } finally { [IO.File]::Delete($temporary) }
    Write-Output "Autorisation vérifiée pour $App $Version dans docs/approvals-v1/$App.txt"
} finally {
    foreach ($stream in $locks) { $stream.Dispose() }
}
