# The parent supplies paths only via a JSON message on stdin, never as commands.
$ProgressPreference = 'SilentlyContinue'
$WarningPreference = 'SilentlyContinue'
$ErrorActionPreference = 'Stop'
$utf8 = New-Object Text.UTF8Encoding($false)
[Console]::InputEncoding = $utf8
[Console]::OutputEncoding = $utf8
$request = ConvertFrom-Json -InputObject ([Console]::In.ReadToEnd())
Add-Type -AssemblyName System.Drawing
$rows = New-Object 'Collections.Generic.List[object]'
$sources = New-Object 'Collections.Generic.List[object]'
$icons = @{}
$used = @{}
$roots = @{}
foreach ($drive in [IO.DriveInfo]::GetDrives()) {
    if ($drive.DriveType -in 'Fixed','Removable') { $roots[$drive.Name] = $true }
}

function Resolve-LocalPath([string]$path) {
    if (!$path) { return '' }
    try {
        $path = [Environment]::ExpandEnvironmentVariables($path.Trim().Trim('"')).Replace('/','\')
        if ($path -match '^[A-Za-z]:\\[^:]*$' -and $roots[$path.Substring(0,3)]) {
            return [IO.Path]::GetFullPath($path)
        }
    } catch {}
    return ''
}
function Get-ValidExe([string]$path) {
    if ($path -notmatch '\.exe$' -or
        $path -match '\\(?:unins[^\\]*|uninstall[^\\]*|update|updater|setup[^\\]*|[^\\]*setup(?:[_-][^\\]*)?|[^\\]*installer(?:[_-][^\\]*)?|crashpad_handler|cmd|powershell|pwsh|wscript|cscript|mshta|msiexec|rundll32|explorer|conhost|control)\.exe$' -or
        $path -match '\\(?:package cache|windows\\installer)\\') { return '' }
    if ([IO.File]::Exists($path)) { return $path }
    return ''
}
function Read-Icon([string]$path) {
    if (!$path) { return '' }
    if ($icons.ContainsKey($path)) { return $icons[$path] }
    $icon = $null; $bitmap = $null; $small = $null; $stream = $null
    $encoded = ''
    try {
        # A registry DisplayIcon may point to a setup program or a remover.
        # Never use that executable as the product's image.
        if ($path -match '\\(?:unins[^\\]*|setup[^\\]*|[^\\]*[-_]uninstall)\.' -or
            $path -notmatch '\.(png|ico|exe)$' -or ![IO.File]::Exists($path)) { return '' }
        if ($path -match '\.png$') {
            if (([IO.FileInfo]$path).Length -gt 2097152) { return '' }
            $bitmap = [Drawing.Bitmap]::FromFile($path)
        } elseif ($path -match '\.ico$') {
            if (([IO.FileInfo]$path).Length -gt 4194304) { return '' }
            $icon = [Drawing.Icon]::new($path,48,48)
            $bitmap = $icon.ToBitmap()
        } elseif ((Get-ValidExe $path) -or $path -match '\\Windows\\Installer\\[^\\]+\\[\w-]*Icon\.exe$') {
            $icon = [Drawing.Icon]::ExtractAssociatedIcon($path)
            if (!$icon) { return '' }
            $bitmap = $icon.ToBitmap()
        } else { return '' }
        if ($bitmap.Width -gt 48 -or $bitmap.Height -gt 48) {
            $small = New-Object Drawing.Bitmap($bitmap,48,48)
        } else { $small = $bitmap }
        $stream = New-Object IO.MemoryStream
        $small.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
        if ($stream.Length -le 12288) {
            $encoded = 'data:image/png;base64,' + [Convert]::ToBase64String($stream.ToArray())
        }
    } catch {} finally {
        if ($stream) { $stream.Dispose() }
        if ($small -and $small -ne $bitmap) { $small.Dispose() }
        if ($bitmap) { $bitmap.Dispose() }
        if ($icon) { $icon.Dispose() }
    }
    if ($encoded -ceq $generic) { $encoded = '' }
    $icons[$path] = $encoded
    return $encoded
}

# ExtractAssociatedIcon substitutes the current shell's generic EXE image if
# there is no embedded icon. Recognize it only when two distinct console tools
# agree. Read their icon resources without running either tool.
$generic = ''
if ($request.extended -or $request.inspect) {
    $fallback = Read-Icon "$env:SystemRoot\System32\where.exe"
    if ($fallback -and $fallback -ceq (Read-Icon "$env:SystemRoot\System32\find.exe")) {
        $generic = $fallback
        $icons.Clear()
    }
}

function Add-Binary([string]$exe,[string]$source,[string]$label='',[string]$iconPath='') {
    if (!$exe -or ![IO.File]::Exists($exe)) { return }
    $file = [IO.FileInfo]$exe
    $ver = [Diagnostics.FileVersionInfo]::GetVersionInfo($exe)
    if (!$label -and $ver.ProductName -match 'Windows.+|Windows$') { $label = $ver.FileDescription }
    if (!$label) { $label = $ver.ProductName }
    if (!$label) { $label = [IO.Path]::GetFileNameWithoutExtension($exe) }
    $version = $ver.ProductVersion
    if (!$version) { $version = $ver.FileVersion }
    $icon = Read-Icon $iconPath
    if (!$icon) { $icon = Read-Icon $exe }
    $item=@{
        source=$source; name=$label; path=$exe; location=$file.DirectoryName;
        version=$version; publisher=$ver.CompanyName; icon=$icon; binarySize=$file.Length;
    }
    $rows.Add($item)
    $used[$exe] = $true
}
function Add-Report([string]$source,[int]$before,[int]$fail=0) {
    $msg = ''
    if ($fail) { $msg = "$fail lecture(s) impossible(s)" }
    $sources.Add(@{name=$source; count=($rows.Count-$before); error=$msg})
}
function Send-Result {
    $out = @{apps=$rows.ToArray();sources=$sources.ToArray()}
    [Console]::Out.Write((ConvertTo-Json -InputObject $out -Depth 5 -Compress))
}

# The native detector supplies the same validated paths for Home, inventory and
# manual imports. Only use MSI codes to merge rows, never return this private map.
$suiteProducts=@{}
$rustCordHost=''
if ($request.inspect) {
    $path = Resolve-LocalPath $request.inspect
    if (!$path -or $path -notmatch '\.exe$' -or ![IO.File]::Exists($path)) { throw 'Exécutable local introuvable' }
}
foreach ($app in $request.pilotApps) {
    if ($request.inspect -and $app.path -ne $path) { continue }
    if ($app.pilot -eq 'dorion' -and $app.productCode -eq 'Dorion') { $rustCordHost=$app.path }
    foreach ($code in $app.productCodes) { $suiteProducts[$code]=$app.path }
    $app.PSObject.Properties.Remove('productCodes')
    $app.icon=Read-Icon $app.path
    $rows.Add($app)
    $used[$app.path]=$true
}
if ($request.inspect) {
    if (!$rows.Count) { Add-Binary $path 'Manuel' }
    Send-Result
    exit 0
}
Add-Report 'RustPilot' 0
foreach ($hive in 'CurrentUser','LocalMachine') {
    foreach ($bits in 64,32) {
        if ($bits -eq 64 -and ![Environment]::Is64BitOperatingSystem) { continue }
        $before=$rows.Count; $fails=0; $root=$null; $uninstall=$null
        $keyName = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall'
        try {
            $root = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive,"Registry$bits")
            $uninstall = $root.OpenSubKey($keyName)
            if ($uninstall) {
                foreach ($id in $uninstall.GetSubKeyNames()) {
                    $key = $null
                    try {
                        $key = $uninstall.OpenSubKey($id)
                        if (!$key) { continue }
                        $name = [string]$key.GetValue('DisplayName')
                        if (!$name.Trim()) { continue }
                        $kind='app'
                        if ($name -match '\b(redistributable|runtime|redistribuable|library|redistributables|framework|SDK|targeting pack|hosting bundle|toolset|workload|debugger|reference assemblies|assembly|toolchain|MSBuild|compilers?|profiling tools|Windows Desktop Targeting|Microsoft Visual C\+\+|Visual Studio Installer|Node\.js Core|VSIX|Microsoft\.NET|vcpp|merge modules)\b|^Microsoft (?:\.NET|ASP\.NET|Windows Desktop|Visual Studio Setup)|^Windows (?:Application Certification|App Certification|Kits|Software Development Kit)|^Python [\d.]+ (?:Add|Core|Debug|Development|Documentation|Executable|Launcher|pip|Standard|Tcl|Test|Utility)') {
                            $kind='dependency'
                        } elseif ($key.GetValue('SystemComponent') -eq 1 -or $key.GetValue('ParentKeyName') -or
                                $key.GetValue('ReleaseType') -match 'Update|Hotfix' -or
                                $name -match '\b(?:driver|drivers|pilote|pilotes|hotfix|firmware|Vulkan Run Time|KB\d{6,})\b') { $kind='system' }
                        $location = Resolve-LocalPath $key.GetValue('InstallLocation')
                        $display = [string]$key.GetValue('DisplayIcon')
                        $display = Resolve-LocalPath ($display -replace ',\s*-?\d+\s*$','')
                        $exe = Get-ValidExe $display
                        # Windows may expose the uninstall record under HKLM even
                        # when the binary and the suite marker belong to this user.
                        # Match the actual MSI ProductCode, never just the label.
                        if ($suiteProducts.ContainsKey($id) -and $key.GetValue('WindowsInstaller') -eq 1) {
                            $exe=$suiteProducts[$id]
                        }
                        if ($hive -eq 'CurrentUser' -and $id -in 'Dorion','RustCord' -and $rustCordHost -and
                            $display -in $rustCordHost,"$env:LOCALAPPDATA\Dorion\Dorion.exe") {
                            $exe=$rustCordHost
                            $name='RustCord'
                        }
                        if ($hive -eq 'CurrentUser' -and $id -eq 'Dorion-MenusFR' -and
                            $location -eq "$env:LOCALAPPDATA\DorionBandeau") { continue }
                        if ($name -eq 'Microsoft Edge' -and $location) {
                            $browser=Get-ValidExe "$location\msedge.exe"
                            if ($browser) { $exe=$browser }
                        }
                        if (!$exe -and $location) {
                            if ($name -match '^[\w .()-]+$') {
                                $exe = Get-ValidExe ([IO.Path]::Combine($location,"$name.exe"))
                            }
                        }
                        if (!$exe -and $display) {
                            $dir = [IO.Path]::GetDirectoryName($display)
                            if ($id -eq 'Steam' -and $display -match '\\steam\\uninstall.exe$') { $exe = Get-ValidExe "$dir\steam.exe" }
                            if ($name -match '^Voicemeeter,' -and $display -match '\\voicemeeter\\Voicemeeter8Setup.exe$') { $exe = Get-ValidExe "$dir\voicemeeter8x64.exe" }
                        }
                        if ($exe) {
                            $used[$exe]=$true
                            if (!$location) { $location=[IO.Path]::GetDirectoryName($exe) }
                        }
                        $icon=''
                        if ($request.extended) {
                            if ($display -match '\.(png|ico)$|\\Windows\\Installer\\[^\\]+\\[\w-]*Icon\.exe$') {
                                $icon = Read-Icon $display
                            }
                            if (!$icon -and $exe) { $icon = Read-Icon $exe }
                        }
                        $size=$null
                        $kb=$key.GetValue('EstimatedSize')
                        if ($kb -is [int] -and $kb -gt 0) { $size=1024L*$kb }
                        $rows.Add(@{
                            name=$name; source='Registre'; productCode=$id; view=$bits; scope=$hive;
                            version=[string]$key.GetValue('DisplayVersion'); publisher=[string]$key.GetValue('Publisher');
                            location=$location; path=$exe; kind=$kind; size=$size; icon=$icon;
                            homepage=[string]$key.GetValue('URLInfoAbout')
                        })
                    } catch { $fails++ } finally { if ($key) { $key.Dispose() } }
                }
            }
        } catch { $fails++ } finally {
            if ($uninstall) { $uninstall.Dispose() }
            if ($root) { $root.Dispose() }
        }
        $who='machine'
        if ($hive -eq 'CurrentUser') { $who='utilisateur' }
        Add-Report "Registre $who · $bits bits" $before $fails
    }
}
if (!$request.extended) { Send-Result; exit 0 }

$before=$rows.Count; $fails=0
try {
    $startNames=@{}
    try {
        foreach ($app in Get-StartApps) {
            $family,$appId = $app.AppID -split '!',2
            if ($appId -and !$startNames[$family]) {
                $startNames[$family]=@{name=$app.Name;id=$appId;aumid=$app.AppID}
            }
        }
    } catch { $fails++ }
    foreach ($pkg in Get-AppxPackage) {
        try {
            $start=$startNames[$pkg.PackageFamilyName]
            $name=$start.name
            $kind='app'
            if ($pkg.IsFramework -or $pkg.IsResourcePackage) { $kind='dependency' }
            elseif (!$name -and ($pkg.NonRemovable -or $pkg.SignatureKind -eq 'System')) { $kind='system' }
            if (!$name) { $name=$pkg.Name }
            $location=Resolve-LocalPath $pkg.InstallLocation
            $iconPath=''; $exe=''; $aumid=''
            if ($location -and $kind -eq 'app') {
                $manifestPath=[IO.Path]::Combine($location,'AppxManifest.xml')
                if ([IO.File]::Exists($manifestPath)) {
                    $xml=New-Object Xml.XmlDocument
                    $xml.XmlResolver=$null
                    $xml.Load($manifestPath)
                    $entries=@($xml.Package.Applications.Application)
                    $first=$entries[0]
                    if ($start) {
                        foreach ($entry in $entries) {
                            # Publish only a Start menu ID confirmed by this
                            # package's family and matching manifest entry.
                            if ($entry.Id -ceq $start.id -and
                                $start.aumid -ceq "$($pkg.PackageFamilyName)!$($entry.Id)") {
                                $first=$entry
                                $aumid=$start.aumid
                                break
                            }
                        }
                    }
                    if ($first -and $first.Executable) {
                        $full = Resolve-LocalPath "$location\$($first.Executable)"
                        if ($full.StartsWith("$location\",[StringComparison]::OrdinalIgnoreCase)) { $exe=Get-ValidExe $full }
                    }
                    $logo=[string]$first.VisualElements.Square44x44Logo
                    if (!$logo) { $logo=[string]$xml.Package.Properties.Logo }
                    if ($logo -and $logo -match '^[\w .\\/~-]+\.png$' -and !$logo.Contains('..')) {
                        # In Windows PowerShell, ChangeExtension(path,$null)
                        # appends a dot. That would miss every real scale variant.
                        $base="$location\$($logo.Substring(0,$logo.Length-4))"
                        foreach ($suffix in '.targetsize-48_altform-unplated','.targetsize-48','.targetsize-64_altform-unplated','.targetsize-64','.scale-125','.scale-150','.scale-200','','.scale-100','.targetsize-32_altform-unplated','.targetsize-32','.scale-400') {
                            if ([IO.File]::Exists("$base$suffix.png")) { $iconPath="$base$suffix.png"; break }
                        }
                    }
                }
            }
            $icon = Read-Icon $iconPath
            if (!$icon -and $exe) { $icon = Read-Icon $exe }
            $item=@{
                name=$name; source='Microsoft Store'; family=$pkg.PackageFamilyName; kind=$kind;
                publisher=[string]($pkg.Publisher -replace '^CN=','' -replace ',.*$','');
                version=$pkg.Version.ToString(); location=$location; path=$exe; icon=$icon
            }
            if ($aumid) { $item.appUserModelId = $aumid }
            $rows.Add($item)
        } catch { $fails++ }
    }
} catch { $fails++ }
Add-Report 'MSIX et Microsoft Store' $before $fails

$before=$rows.Count; $fails=0
try {
    $shell=New-Object -ComObject WScript.Shell
    foreach ($folder in 'Programs','CommonPrograms','DesktopDirectory','CommonDesktopDirectory') {
        $base=Resolve-LocalPath ([Environment]::GetFolderPath($folder))
        if (!$base -or ![IO.Directory]::Exists($base)) { continue }
        $links=Get-ChildItem -LiteralPath $base -Filter '*.lnk' -File -Depth ([int]($folder -like '*Programs')*4) -ErrorAction SilentlyContinue
        foreach ($link in $links) {
            try {
                if ($link.BaseName -match 'désinstall|uninstall|unins\d|maintenance|setup|installer|update|documentation') { continue }
                $shortcut=$shell.CreateShortcut($link.FullName)
                $exe=Resolve-LocalPath $shortcut.TargetPath
                if (!$exe -or $used[$exe] -or $exe -like "$env:SystemRoot\*" -or $exe -like '*\WindowsApps\*' -or $exe -match '\\(?:RazerAppEngine|msedge_proxy|chrome_proxy|lghub_system_tray)\.exe$') { continue }
                $exe=Get-ValidExe $exe
                if (!$exe) { continue }
                $image = Resolve-LocalPath ($shortcut.IconLocation -replace ',\s*-?\d+\s*$','')
                if ($image -notmatch '\.(ico|png)$') { $image='' }
                Add-Binary $exe 'Raccourcis' $link.BaseName $image
            } catch { $fails++ }
        }
    }
} catch { $fails++ }
Add-Report 'Raccourcis du menu Démarrer et du bureau' $before $fails

# Read only installed Rustyard receipts. Never run or source their contents.
$before=$rows.Count; $fails=0
$receipts=Resolve-LocalPath "$env:LOCALAPPDATA\rustyard\receipts"
if ($receipts -and [IO.Directory]::Exists($receipts)) {
    foreach ($receipt in Get-ChildItem -LiteralPath $receipts -File -Filter '*.toml' -ErrorAction SilentlyContinue) {
        try {
            if ($receipt.Length -gt 524288 -or $receipt.BaseName -notmatch '^[\w.-]+$') { continue }
            $receiptText=[IO.File]::ReadAllText($receipt.FullName)
            if ($receiptText -notmatch '(?m)^launch\s*=\s*[''"]([^''"]+)[''"]') { continue }
            $path=Resolve-LocalPath ($Matches[1].Replace('\\','\'))
            if (!$path.StartsWith("$env:LOCALAPPDATA\rustyard\apps\$($receipt.BaseName)\",[StringComparison]::OrdinalIgnoreCase)) { continue }
            $exe=Get-ValidExe $path
            if ($exe -and !$used[$exe]) { Add-Binary $exe 'Rustyard' }
        } catch { $fails++ }
    }
    Add-Report 'Rustyard · exécutables supplémentaires' $before $fails
}

$before=$rows.Count; $fails=0
foreach ($folder in $request.folders) {
    try {
        $base=Resolve-LocalPath $folder
        if (!$base -or $base.Length -le 3 -or ![IO.Directory]::Exists($base)) { $fails++; continue }
        foreach ($path in [IO.Directory]::EnumerateFiles($base,'*.exe')) {
            if ($rows.Count-$before -ge 500) { $fails++; break }
            $exe=Get-ValidExe $path
            if ($exe -and !$used[$exe]) { Add-Binary $exe 'Dossier portable' }
        }
    } catch { $fails++ }
}
Add-Report 'Dossiers portables' $before $fails
Send-Result
