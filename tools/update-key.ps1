# Makes the key that signs Oxide's updates. Run it once, in a terminal of your own: powershell -ExecutionPolicy Bypass -File tools\update-key.ps1
# The secret half goes into a folder outside the project, locked with a password that only you type. The public half
# goes into the program, which from then on takes updates signed with this key and no others.
param([string]$Folder = (Join-Path $HOME 'Oxide update key'))
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'common.ps1')
$secret = Join-Path $Folder 'oxide-update.pem'
$public = Join-Path $root 'assets\update-key.der'
if (Test-Path $secret) { throw "There is a key already: $secret. A new one would lock out every Oxide that knows the old one." }
if ((Test-Path $public) -and (Get-Item $public).Length) { throw "The program knows a key already ($public). Put your copy of its secret half back to $secret instead of making a new one." }
if ([IO.Path]::GetFullPath($Folder).StartsWith($root, 'OrdinalIgnoreCase')) { throw 'The secret key must not lie in the project folder, which is public.' }
New-Item -ItemType Directory -Force $Folder | Out-Null

Write-Host "Choose a password for the key. Take a long one, four words or more: it is asked for at every release, and nobody can recover it.`n"
$made = "$secret.new"
# Through a pipe, so that the key never touches the disk without its password.
$line = "/d /c `"`"$openssl`" genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 | `"$openssl`" pkcs8 -topk8 -scrypt -out `"$made`"`""
$pipe = Start-Process cmd.exe $line -NoNewWindow -Wait -PassThru # as it is: PowerShell 5 would spoil the quotes
if ($pipe.ExitCode -or -not (Test-Path $made) -or -not (Get-Item $made).Length) { Remove-Item $made -ErrorAction SilentlyContinue; throw 'No key was made.' }
if ((Get-Content $made -TotalCount 1) -ne '-----BEGIN ENCRYPTED PRIVATE KEY-----') { Remove-Item $made; throw 'The key has no password. It was thrown away.' }

Write-Host "`nOnce more, to be sure that you know it:"
& $openssl pkey -in $made -pubout -outform DER -out "$public.new"
if ($LASTEXITCODE -or (Get-Item "$public.new").Length -ne 91) { Remove-Item $made, "$public.new" -ErrorAction SilentlyContinue; throw 'That was not the same password. Nothing was changed; start again.' }
Move-Item $made $secret
Move-Item -Force "$public.new" $public

Write-Host @"

Done.
  Secret half: $secret
  Public half: $public (part of the program, everybody may see it)

Now make a copy of the secret half on a USB stick, and write the password down where you keep such things.
Whoever has both can send a program to everyone who uses Oxide. If either is lost, no Oxide out there can be
updated any more, and everybody has to install the next version by hand.
"@
