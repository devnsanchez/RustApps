$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$path = $env:RUSTAPPS_MSI
$auth = Get-AuthenticodeSignature -LiteralPath $path
if ($auth.Status -ne 'Valid') { throw 'Signature MSI invalide' }
$installer = New-Object -ComObject WindowsInstaller.Installer
$db = $installer.OpenDatabase($path, 0)
$view = $db.OpenView('SELECT * FROM Property')
$view.Execute()
$props = @{}
while ($row = $view.Fetch()) { $props[$row.StringData(1)] = $row.StringData(2) }
$view.Close()
@{
    code = $props.ProductCode
    version = $props.ProductVersion
    name = $props.ProductName
    publisher = $auth.SignerCertificate.GetNameInfo('SimpleName', $false)
} | ConvertTo-Json -Compress
