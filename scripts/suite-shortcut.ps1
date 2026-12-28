# Only manages .lnk files inside the RustApps subdirectory of the user's Programs folder.
$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [Text.UTF8Encoding]::new($false)
$request = ConvertFrom-Json -InputObject ([Console]::In.ReadToEnd())
$folder = [IO.Path]::Combine($request.programs, 'RustApps')
$marker = 'RustApps / ' + $request.id
if (![IO.Directory]::Exists($folder)) {
    if (!$request.target) { exit 0 }
    [void][IO.Directory]::CreateDirectory($folder)
}
if ([IO.File]::GetAttributes($folder) -band [IO.FileAttributes]::ReparsePoint) { throw 'Dossier redirige.' }
$file = [IO.Path]::Combine($folder, $request.name + '.lnk')
$exists = [IO.File]::Exists($file)
if (!$exists -and !$request.target) { exit 0 }
if ($exists -and ([IO.File]::GetAttributes($file) -band [IO.FileAttributes]::ReparsePoint)) { throw 'Lien existant.' }
$shell = New-Object -ComObject WScript.Shell
$link = $shell.CreateShortcut($file)
if ($exists -and $link.Description -ne $marker) { throw 'Raccourci personnel.' }
if (!$request.target) {
    [IO.File]::Delete($file)
    exit 0
}
$link.Description = $marker
$link.TargetPath = $request.target
$link.Arguments = ''
$link.WorkingDirectory = [IO.Path]::GetDirectoryName($request.target)
$link.IconLocation = $request.target + ',0'
$link.Save()
