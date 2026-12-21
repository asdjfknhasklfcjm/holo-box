$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
$Env:PYTHONUTF8 = '1'
pnpm exec tauri build --ci --bundles nsis
if ($LASTEXITCODE -ne 0) { throw "Desktop build failed" }
$output = New-Item -ItemType Directory -Force 'output/native'
$release = Resolve-Path 'src-tauri/target/release'
$installer = Get-ChildItem "$release/bundle/nsis" -Filter "*-setup.exe" | Select-Object -First 1
if (!$installer) { throw "NSIS installer is missing" }
Copy-Item -LiteralPath $installer.FullName -Destination "$output/Holo-Box-Windows-x64-Setup.exe"
$expected = @("ffmpeg.exe","ffprobe.exe","yt-dlp.exe","deno.exe")
foreach ($item in $expected) {
  if ((Get-FileHash -Algorithm SHA256 "$release/media-tools/$item").Hash -ne (Get-FileHash -Algorithm SHA256 "src-tauri/resources/windows-tools/$item").Hash) {
    throw "Bad media payload"
  }
}
if ($env:GITHUB_ACTIONS -eq "true") {
  # Never install or launch an unreviewed copy on a developer's own workstation.
  & "$release/media-tools/ffmpeg.exe" -hide_banner -encoders 2>&1 | Select-String 'libx264' | Select-Object -First 1
  & "$release/media-tools/yt-dlp.exe" --ignore-config --version
  & "$release/media-tools/deno.exe" --version
  if ($LASTEXITCODE -ne 0) { throw "A packaged tool could not be launched" }
  if ($Env:RUNNER_OS -ne "Windows" -or !$Env:RUNNER_TEMP) { throw "Fresh Windows runner required" }
  & "$PSScriptRoot/check-windows.ps1" -ReleaseDir $release.Path
}
