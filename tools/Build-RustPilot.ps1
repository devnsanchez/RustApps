#requires -Version 7.0
<#
  Construit une variante locale facultative dans dist\pilot, en dehors du pilote installé.
  Aucun accès en écriture au dépôt RustPilot, à la configuration de Codex ou à une application.
#>
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$project = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$origin = (Resolve-Path -LiteralPath (Join-Path $project '..\CLI MCP RUST')).Path
$work = Join-Path $project 'target\rustpilot-plus'
$destination = Join-Path $project 'dist\pilot'
$catalogue = Join-Path $project 'manifests\rustpilot.json'
$installed = Join-Path $env:USERPROFILE '.cargo\bin\rustpilot.exe'
$originalHash = (Get-FileHash -LiteralPath $installed).Hash
if (Test-Path -LiteralPath (Join-Path $origin 'src\rustapps.rs')) {
    & $installed status rustapps
    & $installed list rustapps state
    if ($LASTEXITCODE -ne 0) {throw 'Le dépôt a évolué mais le pilote installé ne reconnaît pas encore RustApps.'}
    Write-Output "RustApps est déjà intégré. Aucune variante supplémentaire n’est requise."
    return
}
$apps = @('rustmeeter', 'luma', 'sillage', 'rustsynapse', 'aurora')
foreach ($dir in 'target', 'target\rustpilot-plus','target\rustpilot-plus\src','target\rustpilot-plus\catalog',
    'target\rustpilot-plus\check','target\rustpilot-plus\check\pilot','dist','dist\pilot') {
    $folder = [IO.Directory]::CreateDirectory((Join-Path $project $dir))
    if ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Dossier de sortie redirigé. Vérifier $folder." }
}
function Set-SourceAnchor([string]$Text,[string]$Anchor,[string]$Replacement) {
    if ($Text.IndexOf($Anchor,[StringComparison]::Ordinal) -lt 0 -or
        $Text.IndexOf($Anchor,[StringComparison]::Ordinal) -ne $Text.LastIndexOf($Anchor,[StringComparison]::Ordinal)) {
        throw "Version de RustPilot incompatible. Examiner $Anchor avant de reconstruire."
    }
    return $Text.Replace($Anchor,$Replacement)
}
function Copy-PilotFile([string]$From,[string]$To) {
    if ((Test-Path -LiteralPath $To) -and ((Get-Item -LiteralPath $To).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Sortie redirigée. Vérifier $To."
    }
    Copy-Item -LiteralPath $From -Destination $To -Force
}
foreach ($file in 'Cargo.toml','Cargo.lock','src\main.rs','src\client.rs','src\mcp.rs','src\meter_status.rs','src\rustpilot.rs','src\sillage_channel.rs') {
    Copy-PilotFile (Join-Path $origin $file) (Join-Path $work $file)
}
foreach ($app in $apps) {
    Copy-PilotFile (Join-Path $origin "catalog\$app.json") (Join-Path $work "catalog\$app.json")
}
Copy-PilotFile $catalogue (Join-Path $work 'catalog\rustapps.json')
$mainFile = Join-Path $work 'src\main.rs'
$main = [IO.File]::ReadAllText($mainFile)
# Le pilote commun fournit déjà RustApps. La variante distribuée avec la bibliothèque
# limite son catalogue aux cinq connecteurs historiques et à la CLI du même paquet.
$main = Set-SourceAnchor $main 'const APPS: [&str; 8]' 'const APPS: [&str; 6]'
if ($main.Contains('mod chroma_cli;')) {
    $main = Set-SourceAnchor $main 'mod chroma_cli;' ''
}
foreach ($excluded in 'chroma','dorion') {
    $main = Set-SourceAnchor $main "mod $excluded;" ''
    $main = Set-SourceAnchor $main ('"' + $excluded + '",') ''
    # Les cinq branches à retirer sont le catalogue, le chemin, le statut, le lancement et l'appel.
    $branch = [regex]::new('(?m)^[ \t]*"' + $excluded + '" => [^\r\n]+,\r?$')
    if ($branch.Matches($main).Count -ne 5) {throw "Examiner les branches de $excluded dans le pilote commun."}
    $main = $branch.Replace($main,'')
}
$main = Set-SourceAnchor $main 'env!("CARGO_MANIFEST_DIR")' 'env!("RUSTPILOT_ORIGIN")'
$main = Set-SourceAnchor $main 'rustapps::gui(&local, projects)' 'rustapps::sibling("RustApps.exe")?'
$main = Set-SourceAnchor $main 'rustapps::status(&exe)' 'rustapps::status()'
$main = Set-SourceAnchor $main 'rustapps::start(&exe)' 'rustapps::start()'
$main = Set-SourceAnchor $main 'rustapps::call(&exe, action, args)' 'rustapps::forward(action, args)'
$main = Set-SourceAnchor $main '_ => client::invoke(app, &exe, action, args),' @'
_ if entry["write"] == true => rustapps::forward("connectors.write",
            &json!({"app":app,"command":action,"params":args})),
        _ => client::invoke(app, &exe, action, args),
'@
$main = Set-SourceAnchor $main 'RustSteam, RustApps, Dorion et ChromaApps' 'RustSteam et RustApps'
[IO.File]::WriteAllText($mainFile,$main)
$clientFile = Join-Path $work 'src\client.rs'
$client = Set-SourceAnchor ([IO.File]::ReadAllText($clientFile)) 'env!("CARGO_MANIFEST_DIR")' 'env!("RUSTPILOT_ORIGIN")'
[IO.File]::WriteAllText($clientFile,$client)
$mcpFile = Join-Path $work 'src\mcp.rs'
$mcp = Set-SourceAnchor ([IO.File]::ReadAllText($mcpFile)) 'ces huit projets' 'ces six applications'
[IO.File]::WriteAllText($mcpFile,$mcp)
$bridge = @'
use super::*;
use std::{io::Write,os::windows::process::CommandExt};

pub(super) fn sibling(file:&str) -> Result<PathBuf,String> {
    let exe=std::env::current_exe().map_err(|e|e.to_string())?;
    let dist=exe.parent().and_then(Path::parent).ok_or("Dossier RustApps indisponible")?;
    Ok(dist.join(file))
}

fn invoke(words:&[&str],input:Option<&Value>) -> Reply {
    let path=sibling("rustapps-cli.exe")?;
    if !path.is_file(){return Err("rustapps-cli.exe est absent du dossier parent de pilot".into());}
    let bytes=input.map(serde_json::to_vec).transpose().map_err(|e|e.to_string())?;
    if bytes.as_ref().is_some_and(|b|b.len()>128*1024){return Err("Requête trop grande".into());}
    let mut child=Command::new(path).args(words).creation_flags(0x0800_0000)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().map_err(|e|e.to_string())?;
    if let Some(data)=bytes {
        child.stdin.take().ok_or("Canal RustApps indisponible")?.write_all(&data).map_err(|e|e.to_string())?;
    }
    let out=child.wait_with_output().map_err(|e|e.to_string())?;
    if !out.status.success(){
        let err=serde_json::from_slice::<Value>(&out.stderr).unwrap_or_default();
        return Err(err["error"].as_str().unwrap_or("Échec du canal RustApps").to_owned());
    }
    serde_json::from_slice(&out.stdout).map_err(|_|"Réponse RustApps incorrecte".into())
}

pub fn forward(action:&str,args:&Value) -> Reply {
    let expected=schema("rustapps",action)?;
    validate(&expected,args)?;
    let actual=invoke(&["list","rustapps",action],None)?;
    for key in ["name","write","args"] {
        if expected[key]!=actual[key] {
            return Err("Le catalogue de RustApps a changé. Reconstruire la variante locale avant de continuer.".into());
        }
    }
    invoke(&["rustapps",action,"-"],Some(args))
}

pub fn status()->Reply {
    let gui=sibling("RustApps.exe")?;
    let cli=sibling("rustapps-cli.exe")?;
    let mut row=json!({"app":"rustapps","installed":gui.is_file() && cli.is_file(),
        "actions":catalog("rustapps")?.as_array().unwrap().len(),"running":client::running(&gui)?,
        "online":false,"transport":"stdio"});
    match forward("state",&json!({})){
        Ok(state)=>{
            row["online"]=json!(true);
            row["instance"]=json!({"app":"rustapps","version":state["version"],"protocol":1});
        }
        Err(msg)=>row["detail"]=json!(msg),
    }
    Ok(row)
}

pub fn start()->Reply {
    let before=status()?;
    if before["running"]==true{return Ok(before);}
    if before["installed"]!=true || before["online"]!=true {
        return Err("Vérifier RustApps.exe et rustapps-cli.exe dans le dossier parent de pilot".into());
    }
    let gui=sibling("RustApps.exe")?;
    let mut child=Command::new(&gui).current_dir(gui.parent().unwrap())
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().map_err(|e|e.to_string())?;
    for _ in 0..50 {
        thread::sleep(Duration::from_millis(100));
        if client::running(&gui)? {return status();}
        if child.try_wait().map_err(|e|e.to_string())?.is_some(){break;}
    }
    Err("Lancement non confirmé. Relire rustpilot status rustapps.".into())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn no_write_on_read(){
        assert!(call("rustapps","apps.uninstall",&json!({"id":"x","confirm":"x"}),Some(false)).is_err());
        assert!(call("rustapps","developer.build",&json!({}),None).is_err());
        assert!(call("rustapps","state",&json!({"extra":true}),Some(false)).is_err());
    }
}
'@
[IO.File]::WriteAllText((Join-Path $work 'src\rustapps.rs'),$bridge)
$manifest = Join-Path $work 'Cargo.toml'
$previousOrigin = $env:RUSTPILOT_ORIGIN
$previousData = $env:RUSTAPPS_DATA
try {
    $env:RUSTPILOT_ORIGIN = $origin
    & cargo fmt --manifest-path $manifest
    if ($LASTEXITCODE -ne 0) {throw 'Formatage du pilote impossible.'}
    foreach ($operation in 'test','build') {
        & cargo $operation --locked --offline --release --manifest-path $manifest --target-dir (Join-Path $work 'target')
        if ($LASTEXITCODE -ne 0) {throw "RustPilot local en échec pendant $operation."}
    }
    $binary = Join-Path $work 'target\release\rustpilot.exe'
    $probe = Join-Path $work 'check\pilot\rustpilot.exe'
    Copy-PilotFile $binary $probe
    foreach ($file in 'rustapps-cli.exe','RustApps.exe') {
        $from = Join-Path $project "dist\$file"
        if (!(Test-Path -LiteralPath $from -PathType Leaf)) { $from = Join-Path $project "target\release\$file" }
        Copy-PilotFile $from (Join-Path $work "check\$file")
    }
    $env:RUSTAPPS_DATA = Join-Path $work 'check\data'
    $status = @(& $probe status | ConvertFrom-Json)
    if ($LASTEXITCODE -ne 0 -or $status.Count -ne 6 -or !$status[5].online -or !$status[5].installed) {
        throw 'Les six intégrations ne sont pas reconnues.'
    }
    foreach ($name in $apps + @('rustapps')) {
        $entry = & $probe list $name state | ConvertFrom-Json
        if ($LASTEXITCODE -ne 0 -or $entry.name -ne 'state' -or $entry.write) {throw "Échec de la lecture du catalogue $name."}
    }
    $info = '{}' | & $probe rustapps state - | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or !$info.version) {throw 'Réponse de la CLI RustApps invalide.'}
    $rpc = @(
        '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}'
        '{"jsonrpc":"2.0","method":"notifications/initialized"}'
        '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'
        '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"rustpilot_status","arguments":{"app":"rustapps"}}}'
        '{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"rustpilot_catalog","arguments":{"app":"rustapps","action":"state"}}}'
        '{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"rustapps_read","arguments":{"action":"state"}}}'
    )
    $response = @($rpc | & $probe mcp | ForEach-Object {ConvertFrom-Json -InputObject $_})
    if ($LASTEXITCODE -ne 0 -or $response.Count -ne 5 -or $response[1].result.tools.Count -ne 15 -or
        !$response[2].result.structuredContent.data.online -or $response[3].result.structuredContent.data.name -ne 'state' -or
        $response[4].result.structuredContent.data.version -ne $info.version) {
        throw 'Test MCP groupé en échec.'
    }
    $rpc[5] = '{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"rustapps_state","arguments":{}}}'
    $full = @($rpc | & $probe mcp --full | ForEach-Object {ConvertFrom-Json -InputObject $_})
    if ($LASTEXITCODE -ne 0 -or $full[4].result.structuredContent.data.version -ne $info.version) {
        throw 'Test MCP détaillé en échec.'
    }
    if ((Get-FileHash -LiteralPath $installed).Hash -ne $originalHash) {throw 'Le pilote actif a changé pendant la construction.'}
    $result = Join-Path $destination 'rustpilot.exe'
    Copy-PilotFile $binary $result
    [PSCustomObject]@{Fichier=$result; Applications=$status.Count; OutilsMCP=$response[1].result.tools.Count;
        OutilsDetailles=$full[1].result.tools.Count; VersionRustApps=$info.version; SHA256=(Get-FileHash -LiteralPath $result).Hash}
}
finally {
    $env:RUSTPILOT_ORIGIN=$previousOrigin
    $env:RUSTAPPS_DATA=$previousData
}
