# What the scripts for keys and releases share.
Add-Type -AssemblyName System.Core, System.Security
$root = Split-Path $PSScriptRoot
$safe = Join-Path $HOME 'Oxide update key' # outside the project, which is public
$git = (Get-Command git -ErrorAction SilentlyContinue).Source
$openssl = @(
    $(if ($git) { Join-Path (Split-Path (Split-Path $git)) 'mingw64\bin\openssl.exe' })
    'C:\Program Files\Git\mingw64\bin\openssl.exe'
    (Get-Command openssl -ErrorAction SilentlyContinue).Source
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $openssl) { throw 'This needs openssl, which comes with Git for Windows.' }

# Makes a key. Its secret half goes to $File, locked by Windows: only programs of this Windows account on this computer
# can open it. Gives the public half, in the form that openssl and Oxide read.
function New-WindowsKey([string]$File) {
    $how = New-Object Security.Cryptography.CngKeyCreationParameters
    $how.ExportPolicy = [Security.Cryptography.CngExportPolicies]::AllowPlaintextExport
    $key = [Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::ECDsaP256, [NullString]::Value, $how) # without a name Windows does not keep it
    $secret = $key.Export([Security.Cryptography.CngKeyBlobFormat]::Pkcs8PrivateBlob)
    try { [IO.File]::WriteAllBytes($File, [Security.Cryptography.ProtectedData]::Protect($secret, $null, 'CurrentUser')) }
    finally { [Array]::Clear($secret, 0, $secret.Length) }
    Get-PublicHalf $key
}
function Get-PublicHalf([Security.Cryptography.CngKey]$Key) {
    $point = $Key.Export([Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob) # 8 bytes about the kind of key, then x and y
    [byte[]]((0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00, 0x04) + $point[8..71])
}

function Open-WindowsKey([string]$File) {
    $secret = [Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($File), $null, 'CurrentUser')
    try { [Security.Cryptography.CngKey]::Import($secret, [Security.Cryptography.CngKeyBlobFormat]::Pkcs8PrivateBlob) }
    finally { [Array]::Clear($secret, 0, $secret.Length) }
}

# Signs with such a key.
function Get-WindowsSignature([string]$File, [byte[]]$Body) {
    $signer = New-Object Security.Cryptography.ECDsaCng (Open-WindowsKey $File)
    $signer.HashAlgorithm = [Security.Cryptography.CngAlgorithm]::Sha256
    $pair = $signer.SignData($Body)
    # Windows gives two numbers of 32 bytes. Everybody else wants them as DER: without zeros in front, but never negative.
    $both = foreach ($from in 0, 32) {
        $n = [byte[]]$pair[$from..($from + 31)]
        $skip = 0
        while ($skip -lt 31 -and $n[$skip] -eq 0) { $skip++ }
        $n = [byte[]]$n[$skip..31]
        if ($n[0] -ge 0x80) { $n = [byte[]](, 0 + $n) }
        2, $n.Length + $n
    }
    [byte[]]((0x30, $both.Length) + $both)
}
