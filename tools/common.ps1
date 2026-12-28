# What update-key.ps1 and release.ps1 share.
$root = Split-Path $PSScriptRoot
$git = (Get-Command git -ErrorAction SilentlyContinue).Source
$openssl = @(
    $(if ($git) { Join-Path (Split-Path (Split-Path $git)) 'mingw64\bin\openssl.exe' })
    'C:\Program Files\Git\mingw64\bin\openssl.exe'
    (Get-Command openssl -ErrorAction SilentlyContinue).Source
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $openssl) { throw 'This needs openssl, which comes with Git for Windows.' }
