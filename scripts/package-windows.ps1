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
  $client = Start-Process -FilePath "$release/holo-box.exe" -PassThru
  try {
    $file = Join-Path $env:APPDATA "com.holobox.desktop/holo-box.sqlite3"
    for ($attempt = 0; $attempt -lt 45; $attempt++) {
      Start-Sleep -Seconds 1
      $client.Refresh()
      if ($client.HasExited) { throw "Client exited before startup" }
      if ((Test-Path $file) -and ($client.MainWindowHandle -ne 0)) { break }
    }
    if (!(Test-Path $file)) { throw "Windows storage was not initialized" }
    if ($client.MainWindowHandle -eq 0) { throw "Windows window was not created" }
    python -c "import sqlite3,sys; c=sqlite3.connect('file:'+sys.argv[1].replace(chr(92),'/')+'?mode=ro',uri=True); assert c.execute('PRAGMA quick_check').fetchone()==('ok',)" "$file"
    if ($LASTEXITCODE -ne 0) { throw "Windows storage check failed" }
    Write-Output 'Standalone client opened a window and created a healthy store'
  } finally {
    if (!$client.HasExited) { Stop-Process -Id $client.Id }
  }
}
