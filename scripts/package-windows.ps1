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
  $profileDir = Join-Path $env:APPDATA 'com.holobox.desktop'
  if (Test-Path $profileDir) { throw "Refusing to exercise a pre-existing profile" }
  $null = New-Item -ItemType Directory -Path $profileDir
  $file = Join-Path $profileDir 'holo-box.sqlite3'
  $cfg = Join-Path $profileDir 'collector.json'
  $target = Join-Path $env:RUNNER_TEMP ('Holo Box smoke ' + [guid]::NewGuid().ToString('N'))
  $install = Start-Process -FilePath "$output/Holo-Box-Windows-x64-Setup.exe" -ArgumentList "/S /D=$target" -PassThru
  if (!$install.WaitForExit(120000)) { throw 'Installer timed out' }
  if ($install.ExitCode -ne 0) { throw 'Installer failed' }
  $app = Join-Path $target 'holo-box.exe'
  if (!(Test-Path -LiteralPath $app)) { throw 'Installed application not found' }
  # Tauri patches the first installer marker before NSIS packaging, then
  # restores the loose executable. Compare the exact expected byte string.
  python -c "import pathlib,sys; data=pathlib.Path(sys.argv[1]).read_bytes(); unpatched=b'__TAURI_BUNDLE_TYPE_VAR_UNK'; assert unpatched in data and data.replace(unpatched,b'__TAURI_BUNDLE_TYPE_VAR_NSS',1)==pathlib.Path(sys.argv[2]).read_bytes(), 'Executable mismatch beyond the NSIS marker'" "$release/holo-box.exe" $app
  if ($LASTEXITCODE -ne 0) { throw 'Executable mismatch' }
  foreach ($item in $expected) {
    if ((Get-FileHash "$target/media-tools/$item").Hash -ne (Get-FileHash "$release/media-tools/$item").Hash) {
      throw "Incorrect installed tool"
    }
  }
  Write-Output 'NSIS installation and all four media components verified'
  foreach ($mode in @('recovery','language','restart')) {
    if ($mode -eq 'recovery') { [IO.File]::WriteAllText($cfg, '{') }
    $env:HB_CI_VIEW_PORT = "$(Get-Random -Minimum 20000 -Maximum 44000)"
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$env:HB_CI_VIEW_PORT --remote-debugging-address=127.0.0.1"
    $client = Start-Process -FilePath $app -PassThru
    try {
      for ($attempt = 0; $attempt -lt 45; $attempt++) {
        Start-Sleep -Seconds 1
        $client.Refresh()
        if ($client.HasExited) { throw "Client exited before startup" }
        if (($mode -eq 'recovery' -or (Test-Path $file)) -and ($client.MainWindowHandle -ne 0)) { break }
      }
      if ($client.MainWindowHandle -eq 0) { throw "Windows window was not created" }
      node scripts/windows-smoke.mjs $mode
      if ($LASTEXITCODE -ne 0) { throw "UI smoke check failed" }
      if ($mode -ne 'recovery') {
        if (!(Test-Path $file)) { throw "Windows storage was not initialized" }
        python -c "import sqlite3,sys; c=sqlite3.connect('file:'+sys.argv[1].replace(chr(92),'/')+'?mode=ro',uri=True); assert c.execute('PRAGMA quick_check').fetchone()==('ok',); assert c.execute('SELECT data FROM config WHERE key=?',('ui_locale',)).fetchone()[0].strip(chr(34))=='ja'" "$file"
        if ($LASTEXITCODE -ne 0) { throw "Windows storage check failed" }
        Write-Output 'Installed client opened a window and preserved the language in a healthy store'
      } elseif ((Test-Path $file) -or [IO.File]::ReadAllText($cfg) -ne '{') { throw 'Recovery check failed' }
    } finally {
      if (!$client.HasExited) { Stop-Process -Id $client.Id -Force; $client.WaitForExit(10000) | Out-Null }
      Remove-Item Env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS -ErrorAction SilentlyContinue
    }
    if ($mode -eq 'recovery') { Remove-Item -LiteralPath $cfg }
    Start-Sleep -Seconds 2
  }
}
