#requires -Version 5.1
# One signed, expiring release per product. The remote document supplies
# neither a URL nor installer arguments. Never load a key from the network.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Identity)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Assert-SuiteApproval([string]$Identity, [string]$Document, [long]$Now) {
    $publicKey = 'UlNBMQAMAAADAAAAgAEAAAAAAAAAAAAAAQABzO/ExQmDU2QBffqnwZogKu6x7w/KvGr1gfB+3XUh7WD3QvDFkBG6YvupDJiFJTwBbxhdJOcBaGZNU2ciCmMD5Muxqo35F86nQ5kE8G4eNyhmXF8/dmRZJOB6uJcht/3MCuOfL9kn5pX72qVz5o5MQ2Dnl8n14sLAOeHDivw/G00mv7cVkZUyByZEXLDK+fiNEmlV7XGZRPQ+J6S+JE19XMB/WivtK3nrbLAtZKRcOcgpXjnRTAe7IUZ/tIkJeAYRouoiB5Zs4vBsKhJWXbXnOY+cYi20DLunouZmHNwC6sfCSwZ17nh1a50x6jgkv9+1Ze77EZwZIqSSOfeBZq6FC4+dg1q3rxjkaE2deFtvLlS9xSsqELK5KVvyW+gcdQcl3DzTOxTkmC9wrsJV8rfZaMeV1EqDJx4XuQAE/cooAO5FM3XpZK+fsCgoZs2CgkkVqo6kH3u2UjaN87HFHV9dm1jeJfQ3RFk41drCYFFAuOrOMdyyK5WRXJH2s8YmhwDJ'
    if ($Identity -cnotmatch '\A[a-z]+ [A-Za-z-]+ [0-9]+\.[0-9]+\.[0-9]+ (?:windows-[0-9a-f]{40}|v[0-9]+\.[0-9]+\.[0-9]+) [A-Za-z0-9._-]+\.(?:exe|msi) [1-9][0-9]{0,9} [a-f0-9]{64}\z' -or
        $Document.Length -gt 1024 -or $Document -cmatch '[^\x20-\x7e\n]') { throw 'Invalid catalogue format.' }
    $pattern = '\A(RustApps-v1 ' + [regex]::Escape($Identity) + ' ([1-9][0-9]{9}) ([1-9][0-9]{9})) ([A-Za-z0-9+/]{512})\n\z'
    $entry = [regex]::Match($Document, $pattern)
    if (!$entry.Success) { throw 'No exact release approval.' }
    $issued = [long]$entry.Groups[2].Value
    $expires = [long]$entry.Groups[3].Value
    if ($issued -gt $Now -or $expires -le $Now -or $expires - $issued -gt 90 * 86400) {
        throw 'Release approval outside its validity period.'
    }
    $data = [Text.Encoding]::ASCII.GetBytes($entry.Groups[1].Value)
    $signature = [Convert]::FromBase64String($entry.Groups[4].Value)
    $key = [Security.Cryptography.CngKey]::Import([Convert]::FromBase64String($publicKey),
        [Security.Cryptography.CngKeyBlobFormat]::GenericPublicBlob)
    try {
        $rsa = [Security.Cryptography.RSACng]::new($key)
        try {
            if ($rsa.KeySize -ne 3072 -or !$rsa.VerifyData($data, $signature,
                    [Security.Cryptography.HashAlgorithmName]::SHA256,
                    [Security.Cryptography.RSASignaturePadding]::Pss)) { throw 'Invalid catalogue signature.' }
        } finally { $rsa.Dispose() }
    } finally { $key.Dispose() }
    return 'OK'
}

function Read-SuiteApproval([string]$Product) {
    if ($Product -cnotin @('luma','chroma','sillage','dorion','rustmeeter','rustrecord',
            'rustsynapse','rustify','aurora','rustapps')) { throw 'Unknown product.' }
    $url = "https://raw.githubusercontent.com/devnsanchez/RustApps/main/docs/approvals-v1/$Product.txt"
    $request = [Net.HttpWebRequest]::Create($url)
    $request.AllowAutoRedirect = $false
    $request.UseDefaultCredentials = $false
    $request.Timeout = 15000
    $request.ReadWriteTimeout = 15000
    $response = $request.GetResponse()
    try {
        if ([int]$response.StatusCode -ne 200 -or $response.ResponseUri.AbsoluteUri -cne $url -or
            $response.ContentLength -gt 1024) { throw 'Unexpected catalogue response.' }
        $stream = $response.GetResponseStream()
        $buffer = New-Object byte[] 1025
        $size = 0
        do {
            $count = $stream.Read($buffer, $size, $buffer.Length - $size)
            $size += $count
            if ($size -gt 1024) { throw 'Oversized catalogue.' }
        } while ($count -gt 0)
        return [Text.Encoding]::ASCII.GetString($buffer, 0, $size)
    } finally { $response.Dispose() }
}

$document = Read-SuiteApproval ($Identity.Split(' ')[0])
Assert-SuiteApproval $Identity $document ([DateTimeOffset]::UtcNow.ToUnixTimeSeconds())
