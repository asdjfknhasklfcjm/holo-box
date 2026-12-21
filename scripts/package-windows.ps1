$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
$Env:PYTHONUTF8 = '1'
$version = (Get-Content -LiteralPath src-tauri/tauri.conf.json -Raw | ConvertFrom-Json).version
$started = [DateTime]::UtcNow
pnpm exec tauri build --ci --bundles nsis
if ($LASTEXITCODE -ne 0) { throw "Desktop build failed" }
$output = New-Item -ItemType Directory -Force 'output/native'
$release = Resolve-Path 'src-tauri/target/release'
# A previous version can still be in the bundle directory. Never ship the
# first file from an unsorted directory, or a leftover from a different build.
$installer = Get-Item -LiteralPath "$release/bundle/nsis/Holo Box_${version}_x64-setup.exe"
if ($installer.LastWriteTimeUtc -lt $started -or $installer.Length -eq 0 -or $installer.LinkType) {
  throw "A fresh x64 installer for $version is required"
}
$expected = @("ffmpeg.exe","ffprobe.exe","yt-dlp.exe","deno.exe")
foreach ($item in $expected) {
  if ((Get-FileHash -Algorithm SHA256 "$release/media-tools/$item").Hash -ne (Get-FileHash -Algorithm SHA256 "src-tauri/resources/windows-tools/$item").Hash) {
    throw "Bad media payload"
  }
}
Copy-Item -LiteralPath $installer.FullName -Destination "$output/Holo-Box-Windows-x64-Setup.exe"
if ($env:GITHUB_ACTIONS -eq "true") {
  # Never install or launch an unreviewed copy on a developer's own workstation.
  $encoders = & "$release/media-tools/ffmpeg.exe" -hide_banner -encoders 2>&1
  if ($LASTEXITCODE -ne 0 -or !($encoders | Select-String 'libx264')) { throw 'Missing H.264 encoder' }
  & "$release/media-tools/ffprobe.exe" -version
  if ($LASTEXITCODE -ne 0) { throw 'ffprobe launch failed' }
  & "$release/media-tools/yt-dlp.exe" --ignore-config --version
  if ($LASTEXITCODE -ne 0) { throw 'yt-dlp launch failed' }
  & "$release/media-tools/deno.exe" --version
  if ($LASTEXITCODE -ne 0) { throw 'Deno launch failed' }
  if ($Env:RUNNER_OS -ne "Windows" -or !$Env:RUNNER_TEMP) { throw "Fresh Windows runner required" }
  & "$PSScriptRoot/check-windows.ps1" -ReleaseDir $release.Path
}
