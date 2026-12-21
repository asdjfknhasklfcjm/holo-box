param([string]$ReleaseDir = "")
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows' -or !$env:RUNNER_TEMP) {
  throw 'This smoke test requires a new Windows CI runner.'
}
$output = Resolve-Path 'output/native'
$release = $ReleaseDir
$installerHash = (Get-FileHash -Algorithm SHA256 "$output/Holo-Box-Windows-x64-Setup.exe").Hash
Write-Output "Checking installer $installerHash"
if (!$release -and ($env:HB_CI_SETUP_HASH -notmatch '^[a-fA-F0-9]{64}$' -or $installerHash -ne $env:HB_CI_SETUP_HASH)) {
  throw 'An existing installation package requires a matching SHA-256'
}
$expected = @("ffmpeg.exe","ffprobe.exe","yt-dlp.exe","deno.exe")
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
if ($release) {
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
} else {
  foreach ($item in $expected) {
    if (!(Test-Path -LiteralPath "$target/media-tools/$item")) { throw 'Missing installed tool' }
  }
}
foreach ($mode in @('recovery','language','restart')) {
    Write-Output "Starting mode $mode"
    if ($mode -eq 'recovery') { [IO.File]::WriteAllText($cfg, '{') }
    $env:HB_CI_VIEW_PORT = "$(Get-Random -Minimum 20000 -Maximum 44000)"
    # A shell launch can inherit Explorer's environment. Pass arguments to
    # our own isolated process and keep the test data between relaunches.
    $start = [System.Diagnostics.ProcessStartInfo]::new($app)
    $start.UseShellExecute = $false
    $start.Environment["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = "--remote-debugging-port=$env:HB_CI_VIEW_PORT --force-renderer-accessibility"
    $start.Environment["WEBVIEW2_USER_DATA_FOLDER"] = Join-Path $target 'QA-Profile'
    $client = [System.Diagnostics.Process]::Start($start)
    try {
      for ($attempt = 0; $attempt -lt 45; $attempt++) {
        Start-Sleep -Seconds 1
        $client.Refresh()
        if ($client.HasExited) { throw "Client exited before startup" }
        if (($mode -eq 'recovery' -or (Test-Path $file)) -and ($client.MainWindowHandle -ne 0)) { break }
      }
      if ($client.MainWindowHandle -eq 0) { throw "Windows window was not created" }
      Start-Sleep -Seconds 3
      $webviews = @(Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' AND ParentProcessId=$($client.Id)")
      $testPort = [bool]($webviews | Where-Object { $_.CommandLine.Contains('--remote-debugging-port=' + $env:HB_CI_VIEW_PORT) })
      if ($testPort) {
        node scripts/windows-smoke.mjs $mode
      } else {
        powershell.exe -NoProfile -NonInteractive -File scripts/windows-native-check.ps1 -AppWindow ($client.MainWindowHandle.ToInt64()) -Phase $mode
      }
      if ($LASTEXITCODE -ne 0) { throw "UI smoke check failed" }
      if ($mode -ne 'recovery') {
        if (!(Test-Path $file)) { throw "Windows storage was not initialized" }
        python -c "import sqlite3,sys; c=sqlite3.connect('file:'+sys.argv[1].replace(chr(92),'/')+'?mode=ro',uri=True); assert c.execute('PRAGMA quick_check').fetchone()==('ok',); assert c.execute('SELECT data FROM config WHERE key=?',('ui_locale',)).fetchone()[0].strip(chr(34))=='ja'" "$file"
        if ($LASTEXITCODE -ne 0) { throw "Windows storage check failed" }
        Write-Output 'Installed client opened a window and preserved the language in a healthy store'
      } elseif ((Test-Path $file) -or [IO.File]::ReadAllText($cfg) -ne '{') { throw 'Recovery check failed' }
    } finally {
      if (!$client.HasExited) { Stop-Process -Id $client.Id -Force; $client.WaitForExit(10000) | Out-Null }
      Remove-Item Env:HB_CI_VIEW_PORT -ErrorAction SilentlyContinue
    }
    if ($mode -eq 'recovery') { Remove-Item -LiteralPath $cfg }
    Start-Sleep -Seconds 2
  }
