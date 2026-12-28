[CmdletBinding()]
param([string]$Dist=(Join-Path $PSScriptRoot '..\dist'))
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$exe=Join-Path $Dist 'RustApps.exe'
$cli=Join-Path $Dist 'rustapps-cli.exe'
$previous=$env:RUSTAPPS_DATA
$env:RUSTAPPS_DATA=Join-Path $root ('target\diagnostic-'+[guid]::NewGuid().ToString('N'))
$profile=$env:RUSTAPPS_DATA
$timer=[Diagnostics.Stopwatch]::StartNew()
function Wait-RustAppsStage([string]$Stage) {
 $path=Join-Path $profile "diagnostic.$Stage.json"
 while(!(Test-Path -LiteralPath $path)){
 if((Test-Path (Join-Path $profile 'diagnostic.error.json')) -or $process.HasExited -or $timer.Elapsed.TotalSeconds -gt 100){throw "Échec pendant $Stage. Voir $profile"}
 Start-Sleep -Milliseconds 150
 }
 Get-Content -Raw -LiteralPath $path | ConvertFrom-Json
}
function Read-RustAppsMetrics([string]$Stage) {
 $report=& $cli benchmarks.start mode=live "leftPid=$($process.Id)" seconds=4 "scenario=$Stage" | ConvertFrom-Json
 if($LASTEXITCODE -ne 0){throw 'Échec de mesure'}
 $table=[ordered]@{}
 foreach ($metric in $report.metrics) { $table[$metric.key]=$metric.left }
 [pscustomobject]$table
}
try{
 $process=Start-Process -FilePath $exe -ArgumentList '--diagnostic' -PassThru -WindowStyle Hidden
 $idle=Wait-RustAppsStage 'idle'
 $idleMetrics=Read-RustAppsMetrics 'Repos'
 $scan=Wait-RustAppsStage 'scanning'
 $scanMetrics=Read-RustAppsMetrics 'Inventaire'
 $done=Wait-RustAppsStage 'done'
 if(!$process.WaitForExit(15000)){throw "Le diagnostic ne s'est pas fermé."}
 $watch=[Diagnostics.Stopwatch]::StartNew()
 $job=Start-Process -FilePath $cli -ArgumentList 'tick' -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $profile 'tick.log')
 $max=0
 while(!$job.HasExited){$max=[Math]::Max([long]$max,[long]$job.PeakWorkingSet64);Start-Sleep -Milliseconds 2;$job.Refresh()}
 $watch.Stop()
 if(!$done.loaded -or $done.overflow -or $done.rows -lt 1 -or $job.ExitCode -ne 0){throw 'Vérifications natives en échec.'}
 $data=[ordered]@{date=(Get-Date -Format o);idle=$idle;duringScan=$scan;done=$done;idleMetrics=$idleMetrics;scanMetrics=$scanMetrics;background=[ordered]@{ms=$watch.ElapsedMilliseconds;peakWorkingSetBytes=$max;code=$job.ExitCode}}
 $data|ConvertTo-Json -Depth 6 | Set-Content (Join-Path $root 'evidence\natif.json') -Encoding UTF8
 $data|ConvertTo-Json -Depth 6
}finally{$env:RUSTAPPS_DATA=$previous}
