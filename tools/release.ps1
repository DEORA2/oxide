# Builds, signs and publishes a version of Oxide: powershell -ExecutionPolicy Bypass -File tools\release.ps1
# It asks nothing: whoever starts it wants to publish. -Rehearse stops before that and leaves the files in dist\release.
# -Test runs the unit tests and those of the installer and of updates as well, for changes to these parts.
# -Spare signs with the key that has a password, for the day the usual one is lost.
[CmdletBinding()] # without it a mistyped switch would be ignored, and the version published
param([switch]$Rehearse, [switch]$Test, [switch]$Spare)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'common.ps1')
Set-Location $root
function Test-Last($what) { if ($LASTEXITCODE) { throw "$what failed. Nothing was published." } }

# ---- what is to be published
$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
$releases = [regex]::Match((Get-Content src\update.rs -Raw), 'RELEASES: &str = "(https://github\.com/([\w.-]+/[\w.-]+)/releases)"')
$repo = $releases.Groups[2].Value
if (-not $version -or -not $repo) { throw 'Cargo.toml has no version, or src\update.rs no address.' }
$name, $half = if ($Spare) { "update-key", "oxide-update.pem" } else { "publish-key", "publish.key" }
$public = Join-Path $root "assets\$name.der"
$key = Join-Path $safe $half
foreach ($half in 'publish-key', $name) { if (-not (Get-Item (Join-Path $root "assets\$half.der")).Length) { throw "There is no key yet. Run tools\$half.ps1 first." } }
if (-not (Test-Path $key)) { throw "The secret half of the key is not at $key. If the usual one is lost, run tools\publish-key.ps1 -Replace, commit and push, and release with -Spare." }
$news = [regex]::Match((Get-Content CHANGES.md -Raw -Encoding UTF8), ('(?ms)^## ' + [regex]::Escape($version) + '\s*?$(.*?)(?=^## |\z)')).Groups[1].Value.Trim() -replace "`r", ''
if (-not $news) { throw "CHANGES.md has no section for $version. Users see it in Settings." }
if (-not $Rehearse) {
    if (git status --porcelain) { throw 'There are changes that are not committed. The published source has to be what is built.' }
    $commit = git rev-parse HEAD; Test-Last 'git'
    git fetch --quiet --tags origin; Test-Last 'Asking GitHub'
    if ((git rev-parse '@{upstream}') -ne $commit) { throw 'This is not what is on GitHub. Push first.' }
    $tags = @(gh release list --repo $repo --limit 100 --exclude-drafts --json tagName --jq '.[].tagName'); Test-Last 'Asking GitHub'
    $newest = $tags | ForEach-Object { try { [version]($_ -replace '^v', '') } catch { } } | Sort-Object | Select-Object -Last 1
    if ($newest -and [version]$version -le $newest) { throw "Version $newest is published already. Raise the number in Cargo.toml." }
    # Programs out there know the keys of their own version, not those that were added later.
    if ($newest -and (git rev-parse "v$($newest):assets/$name.der") -ne (git rev-parse "HEAD:assets/$name.der")) { throw "Oxide $newest does not know this key and would refuse the update. Sign with the other one: with -Spare if this was without, and the other way round." }
    $drafts = @(gh release list --repo $repo --limit 100 --json tagName,isDraft --jq '.[] | select(.isDraft) | .tagName'); Test-Last 'Asking GitHub'
    if ($drafts -contains "v$version") { throw "An upload of Oxide $version was interrupted. Remove what is left of it, then start again: gh release delete v$version --repo $repo" }
}

# ---- build and check
& (Join-Path $PSScriptRoot 'build-setup.ps1')
$setup = Join-Path $root 'dist\Oxide Setup.exe'
$exe = Join-Path $root 'dist\oxide-browser.exe'
node tests\check-exe.mjs $exe $setup; Test-Last 'The check of the files'
if ($Test) {
    cargo test; Test-Last 'A unit test'
    node tests\setup.mjs $setup; Test-Last 'The test of the installer'
    node tests\update.mjs $setup; Test-Last 'The test of updates' # a version that cannot update itself could never be repaired
}

# ---- sign
$out = New-Item -ItemType Directory -Force (Join-Path $root 'dist\release')
Get-ChildItem $out -File | Remove-Item
$file = Join-Path $out 'Oxide-Setup.exe'
Copy-Item $setup $file
$about = [ordered]@{
    version = $version
    size    = (Get-Item $file).Length
    sha256  = (Get-FileHash $file).Hash.ToLower()
    exe     = (Get-FileHash $exe).Hash.ToLower()
    notes   = $news
}
$body = [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json $about -Compress))
[IO.File]::WriteAllBytes("$out\note", $body)
if ($Spare) {
    Write-Host "`nThe password of the spare key, to sign Oxide $($version):"
    & $openssl dgst -sha256 -sign $key -out "$out\signature" "$out\note"; Test-Last 'Signing'
} else { [IO.File]::WriteAllBytes("$out\signature", (Get-WindowsSignature $key $body)) }
& $openssl dgst -sha256 -verify $public -keyform DER -signature "$out\signature" "$out\note"; Test-Last 'Checking the signature against the key in the program'
$first = [Text.Encoding]::ASCII.GetBytes([Convert]::ToBase64String([IO.File]::ReadAllBytes("$out\signature")) + "`n")
[IO.File]::WriteAllBytes("$out\update.txt", $first + $body)
Remove-Item "$out\note", "$out\signature"
if ($Rehearse) { Write-Host "`nReady in $out. Nothing was published."; return }

# ---- publish
Write-Host "`nPublishing Oxide $version on https://github.com/$repo. Every Oxide out there installs it within hours.`n`n$news`n"
[IO.File]::WriteAllText("$out\notes.md", $news)
gh release create "v$version" $file "$out\update.txt" --repo $repo --target $commit --title "Oxide $version" --notes-file "$out\notes.md" --latest
Test-Last 'Publishing'
Remove-Item "$out\notes.md"

# ---- does everybody get what was signed?
$back = New-Item -ItemType Directory -Force (Join-Path $env:TEMP "oxide-release-$version")
$ProgressPreference = 'SilentlyContinue'
foreach ($pair in @(@('update.txt', "latest/download/update.txt"), @('Oxide-Setup.exe', "download/v$version/Oxide-Setup.exe"))) {
    Invoke-WebRequest "$($releases.Groups[1].Value)/$($pair[1])" -OutFile "$back\$($pair[0])" -UseBasicParsing
    if ((Get-FileHash "$back\$($pair[0])").Hash -ne (Get-FileHash "$out\$($pair[0])").Hash) { throw "$($pair[0]) arrives changed. Take the release back: gh release delete v$version --cleanup-tag --repo $repo" }
}
Remove-Item -Recurse $back
Write-Host "`nOxide $version is out, and what GitHub hands out is what you signed."
