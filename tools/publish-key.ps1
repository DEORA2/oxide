# Makes the key that signs releases, once. Nobody has to type anything, then or later: Windows locks the secret half, so
# that only this Windows account on this computer can use it. Whoever can use the account can publish with it as well.
# If Windows is installed anew or the computer is lost, this key is gone. Then the spare key, which has a password and
# can be copied (tools\update-key.ps1), signs the next version: tools\release.ps1 -Spare
# -Replace makes a new key although the program knows one whose secret half is lost.
[CmdletBinding()]
param([switch]$Replace)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'common.ps1')
$secret = Join-Path $safe 'publish.key'
$public = Join-Path $root 'assets\publish-key.der'
$known = (Test-Path $public) -and (Get-Item $public).Length
if (Test-Path $secret) {
    if ($known) { throw "There is a key already: $secret. A new one would lock out every Oxide that knows only the old one." }
    [IO.File]::WriteAllBytes($public, (Get-PublicHalf (Open-WindowsKey $secret)))
    Write-Host "The key was there already. Its public half is back in $public."
    return
}
if ($known -and -not $Replace) { throw "The program knows a key already ($public), but its secret half is not at $secret. If it is lost for good, use -Replace, and sign the next version with the spare key: tools\release.ps1 -Spare" }
New-Item -ItemType Directory -Force $safe | Out-Null
$half = New-WindowsKey "$secret.new"
# Does it work, and do both halves belong together? Before anything relies on it.
$try = New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) "oxide-key-$PID")
try {
    $body = [Text.Encoding]::UTF8.GetBytes('Oxide')
    [IO.File]::WriteAllBytes("$try\public", $half)
    [IO.File]::WriteAllBytes("$try\body", $body)
    [IO.File]::WriteAllBytes("$try\signature", (Get-WindowsSignature "$secret.new" $body))
    & $openssl dgst -sha256 -verify "$try\public" -keyform DER -signature "$try\signature" "$try\body" | Out-Null
    if ($LASTEXITCODE) { Remove-Item "$secret.new"; throw 'The new key does not work. Nothing was changed.' }
} finally { Remove-Item -Recurse $try }
Move-Item "$secret.new" $secret
[IO.File]::WriteAllBytes($public, $half)
Write-Host "Done.`n  Secret half: $secret (locked by Windows for $env:USERNAME)`n  Public half: $public (part of the program, everybody may see it)"
