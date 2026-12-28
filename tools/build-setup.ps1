# Builds the browser and the installer from this project and puts both into dist.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path $env:TEMP 'oxide-build' } # short, or linking fails
# Error messages in the program name source files. Without this they would tell everybody the names of your folders.
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$paths = Join-Path $env:TEMP 'oxide-paths.toml'
$map = @("$cargo=cargo", "$root=oxide", "$($env:CARGO_TARGET_DIR)=build") | ForEach-Object { "'--remap-path-prefix=$_'" }
[IO.File]::WriteAllText($paths, "[target.x86_64-pc-windows-msvc]`nrustflags = [$($map -join ', ')]`n")
function Invoke-Build($folder) {
    Push-Location $folder
    try { cargo --config $paths build --release; if ($LASTEXITCODE) { throw "The build in $folder failed." } } finally { Pop-Location }
}
Invoke-Build $root
Invoke-Build (Join-Path $root 'installer')
$out = Join-Path $env:CARGO_TARGET_DIR 'release'
$dist = New-Item -ItemType Directory -Force (Join-Path $root 'dist')
& "$out\pack.exe" "$out\oxide-setup.exe" "$out\oxide-browser.exe" (Join-Path $root 'assets\licenses.txt') "$dist\Oxide Setup.exe"
if ($LASTEXITCODE) { throw 'The installer could not be put together.' }
Copy-Item "$out\oxide-browser.exe" $dist
Get-ChildItem $dist | Select-Object Name, Length
if (-not (Get-Item (Join-Path $root 'assets\publish-key.der')).Length) {
    Write-Warning 'The key that signs releases is not made yet, so this Oxide will not take them. Run tools\publish-key.ps1 and build again before you give it to anybody.'
}
