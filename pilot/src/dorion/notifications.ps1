# Embedded by RustPilot's local RustCord adapter. No client or notification access.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$id = 'com.spikehd.dorion'
$user = [Microsoft.Win32.Registry]::CurrentUser
$key = "Software\Classes\AppUserModelId\$id"
$path = $env:RP_LINK
$exe = $env:RP_EXE
$icon = Join-Path ([IO.Path]::GetDirectoryName($exe)) 'icons\icon.ico'

function Get-Asset($field) {
    $sub = $user.OpenSubKey($key)
    $result = @{ value=$null; kind=$null }
    if (!$sub) { return $result }
    try {
        $result.value = $sub.GetValue($field,$null,'DoNotExpandEnvironmentNames')
        if ($null -ne $result.value) {
            $result.kind = $sub.GetValueKind($field).ToString()
            if ($result.kind -notin @('String','ExpandString')) { throw 'Type de registre inattendu.' }
        }
        return $result
    } finally { $sub.Dispose() }
}

function Set-Asset($field,$value,$kind = 'ExpandString') {
    $sub = $user.CreateSubKey($key)
    try {
        if ($null -eq $value) { $sub.DeleteValue($field,$false) }
        else { $sub.SetValue($field,$value,$kind) }
    } finally { $sub.Dispose() }
}

function Get-LinkId($file) {
    $shortcut = $shell.CreateShortcut($file)
    if ($shortcut.TargetPath -ne $exe -or $shortcut.Arguments) { throw 'Raccourci non standard conserve.' }
    $actual = [RustCordNotificationIdentity]::Read($file)
    if ($actual -and $actual -cne $id) { throw 'Identite differente, raccourci conserve.' }
    return $actual
}

function Get-Digest($file) {
    $stream = [IO.File]::OpenRead($file)
    $hash = [Security.Cryptography.SHA256]::Create()
    try { return [BitConverter]::ToString($hash.ComputeHash($stream)).Replace('-','').ToLowerInvariant() }
    finally { $stream.Dispose(); $hash.Dispose() }
}

function Get-Identity {
    $before = Get-Digest $path
    $app = Get-LinkId $path
    $label = Get-Asset 'DisplayName'
    $image = Get-Asset 'IconUri'
    $name = $label.value
    if ($null -ne $name -and $name -cnotin @('Dorion','RustCord')) { throw 'Nom personnalise conserve.' }
    $imageState = if ($null -eq $image.value) { 'absent' } elseif ($image.value -eq $icon) { 'RustCord' } else { 'custom' }
    $data = [Text.Encoding]::UTF8.GetBytes("$env:RP_CLIENT_HASH|$before|$app|$name|$($label.kind)|$($image.kind)|$($image.value)")
    $hash = [Security.Cryptography.SHA256]::Create()
    try { $fingerprint = [BitConverter]::ToString($hash.ComputeHash($data)).Replace('-','').ToLowerInvariant() }
    finally { $hash.Dispose() }
    return [ordered]@{
        start_aumid=$app; display_name=$name; shortcut_sha256=$before; fingerprint=$fingerprint
        name_kind=$label.kind; icon=$imageState
        current=($app -ceq $id -and $name -ceq 'RustCord' -and $label.kind -eq 'ExpandString' -and $imageState -ne 'absent')
    }
}

function Repair-Identity($state) {
    if ($env:RP_CONFIRM -cne $state.fingerprint) { throw 'Empreinte invalide. Relancer notifications.check.' }
    $repairLink = $state.start_aumid -cne $id
    $repairName = $state.display_name -cne 'RustCord' -or $state.name_kind -ne 'ExpandString'
    $repairIcon = $state.icon -eq 'absent'
    if ($state.current) {
        $state.changed = $false
        return $state
    }
    $token = [Guid]::NewGuid().ToString('N')
    $dir = Join-Path $env:RP_BACKUPS $token
    $null = [IO.Directory]::CreateDirectory($dir)
    $backup = Join-Path $dir 'shortcut.bak'
    [IO.File]::Copy($path,$backup)
    if ((Get-Digest $backup) -ne $state.shortcut_sha256) { throw 'Sauvegarde non confirmee.' }
    [IO.File]::WriteAllText((Join-Path $dir 'manifest.json'),($state | ConvertTo-Json -Compress))
    $stage = [IO.Path]::ChangeExtension($path,"$token.lnk")
    $published = $renamed = $addedIcon = $false
    try {
        if ($repairLink) {
            [IO.File]::Copy($backup,$stage)
            [RustCordNotificationIdentity]::Bind($stage)
            if ((Get-LinkId $stage) -cne $id) { throw 'Echec de la preparation du raccourci.' }
            $afterHash = Get-Digest $stage
        }
        if ((Get-Digest $exe) -ne $env:RP_CLIENT_HASH -or
            (Get-Identity).fingerprint -cne $state.fingerprint) { throw 'Installation modifiee entre-temps.' }
        if ($repairLink) {
            [IO.File]::Replace($stage,$path,[NullString]::Value)
            $published = $true
        }
        if ($repairName) {
            Set-Asset 'DisplayName' 'RustCord'
            $renamed = $true
        }
        if ($repairIcon) {
            Set-Asset 'IconUri' $icon
            $addedIcon = $true
        }
        $after = Get-Identity
        if (!$after.current -or ($published -and $after.shortcut_sha256 -ne $afterHash)) {
            throw 'Verification de la nouvelle identite en echec.'
        }
        $after.changed = $true
        $after.link_changed = $published
        $after.backup = $token
        return $after
    } catch {
        if ($addedIcon -and (Get-Asset 'IconUri').value -eq $icon) { Set-Asset 'IconUri' $null }
        if ($renamed -and (Get-Asset 'DisplayName').value -ceq 'RustCord') {
            Set-Asset 'DisplayName' $state.display_name $state.name_kind
        }
        if ($published -and (Get-Digest $path) -eq $afterHash) {
            [IO.File]::Copy($backup,$stage)
            [IO.File]::Replace($stage,$path,[NullString]::Value)
        }
        throw
    } finally { [IO.File]::Delete($stage) }
}

try {
    Add-Type -TypeDefinition ([Console]::In.ReadToEnd())
    $shell = New-Object -ComObject WScript.Shell
    if (![IO.File]::Exists($path)) { throw 'Raccourci RustCord absent.' }
    $state = Get-Identity
    if ($env:RP_MODE -ceq 'repair') { $state = Repair-Identity $state }
    $state | ConvertTo-Json -Compress
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
