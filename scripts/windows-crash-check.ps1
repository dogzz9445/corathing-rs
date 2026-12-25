# 윈도우에서 일부러 오류를 내고, 앱이 다시 켜지는지와 자꾸 꺼지면 멈추는지 본다.
#   pwsh scripts/windows-crash-check.ps1 <corathing.exe 가 있는 폴더> <corathing_crash_test.dll> <캡처 폴더>
# 앱을 다른 폴더에 복사하고 그 plugins 폴더에만 시험용 플러그인을 넣는다. 받아 갈 빌드에는 들어가지 않는다.
param([Parameter(Mandatory)][string]$Build, [Parameter(Mandatory)][string]$Plugin, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path $Out).Path
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class C {
  public struct POINT { public int X, Y; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, System.Text.StringBuilder s, int n);
  public static IntPtr At(POINT p) { return GetAncestor(WindowFromPoint(p), 2); }
  public static string Title(IntPtr h) { var t = new System.Text.StringBuilder(200); GetWindowTextW(h, t, 200); return t.ToString(); }
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int t, uint f);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  public static uint Pid(IntPtr h) { uint p; GetWindowThreadProcessId(h, out p); return p; }
}
"@
[C]::SetProcessDPIAware() | Out-Null
$script:failed = 0
function Check($name, $ok) { if ($ok) { "통과  $name" } else { "실패  $name"; $script:failed++ } }
function Wait-For([scriptblock]$cond, $seconds = 10) {
  for ($i = 0; $i -lt $seconds * 10; $i++) { if (& $cond) { return $true }; Start-Sleep -Milliseconds 100 }
  return $false
}
function Shot($name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save((Join-Path $Out "$name.png")); $g.Dispose(); $bmp.Dispose()
}
# 러너의 다른 창이 앱을 가리고 있으면 누른 것이 그 창으로 간다. 무엇이 가렸는지 적고 앱을 올린다.
function Uncover($h, $p) {
  if ([C]::At($p) -eq $h) { return }
  Write-Host "  '$([C]::Title([C]::At($p)))' 창이 '$([C]::Title($h))' 창을 가려서 앱을 올린다"
  foreach ($order in -1, -2) { [C]::SetWindowPos($h, [IntPtr]$order, 0, 0, 0, 0, 0x13) | Out-Null }  # 맨 위에 두었다가 푼다
  Wait-For { [C]::At($p) -eq $h } 3 | Out-Null
}
function Click($h, $x, $y) {
  $p = New-Object C+POINT; $p.X = $x; $p.Y = $y
  [C]::ClientToScreen($h, [ref]$p) | Out-Null
  Uncover $h $p
  [C]::SetCursorPos($p.X, $p.Y) | Out-Null
  [C]::mouse_event(1, 1, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 200
  [C]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60; [C]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
}
function Main { [C]::FindWindowW([NullString]::Value, "Corathing") }
function Every { @(Get-Process corathing -ErrorAction SilentlyContinue) }
# 앱을 지켜보는 프로세스(--watch)는 세지 않는다.
function Running { @(Every | Where-Object { "$($_.CommandLine)" -notlike "*--watch*" }) }
function Stop-All { Every | Stop-Process -Force -ErrorAction SilentlyContinue; Wait-For { (Every).Count -eq 0 } 10 | Out-Null }

$dir = Join-Path ([System.IO.Path]::GetTempPath()) ("corathing-crash-" + [guid]::NewGuid())
Copy-Item $Build $dir -Recurse
Copy-Item $Plugin (Join-Path $dir "plugins/corathing_plugin_crash_test.dll")
$exe = Join-Path $dir "corathing.exe"
$template = Get-Content (Join-Path $PSScriptRoot "sim/crash.json") -Raw
function Open-With($when) {
  $env:CORATHING_HOME = Join-Path $dir "home-$when"
  New-Item -ItemType Directory -Path $env:CORATHING_HOME | Out-Null
  $script:file = Join-Path $env:CORATHING_HOME "workspace.json"
  $template.Replace("WHEN", $when) | Set-Content $file
  $script:log = Join-Path $Out "$when.log"
  $script:started = Start-Process $exe -PassThru -RedirectStandardError $log
}

try {
  foreach ($when in "click", "spawn", "paint", "later", "memory", "stack") {
    Open-With $when
    if (-not (Wait-For { [C]::IsWindowVisible((Main)) } 30)) { Check "$when`: 창이 뜬다" $false; Get-Content $log; Stop-All; continue }
    Start-Sleep 2
    $main = Main
    [C]::SetWindowPos($main, [IntPtr]::Zero, 20, 40, 960, 600, 0x14) | Out-Null
    Start-Sleep 1
    Click $main 108 260
    Start-Sleep -Milliseconds 500
    [System.Windows.Forms.SendKeys]::SendWait("kept$when")
    Start-Sleep 3  # 2초마다 저장한다
    Shot "crash-$when-1"
    if ($when -eq "memory") {
      $watchers = @(Every | Where-Object { "$($_.CommandLine)" -like "*--watch*" })
      Check "memory: 지켜보는 프로세스가 하나 있다" ($watchers.Count -eq 1)
      $watchers | ForEach-Object { "  지켜보는 프로세스의 메모리 {0:N1} MB" -f ($_.PrivateMemorySize64 / 1MB) }
    }
    Click $main 478 260
    if ($when -eq "later") {
      # 트레이로 보낸다. 누른 단추가 올라오기 전에 닫기가 먼저 닿으면 윈도우가 닫기를 버린다.
      Start-Sleep -Milliseconds 500
      [C]::PostMessageW($main, 0x112, [IntPtr]0xF060, [IntPtr]::Zero) | Out-Null
      Check "later: 꺼지기 전에 트레이로 들어간다" (Wait-For { -not [C]::IsWindowVisible($main) } 2)
    }
    Check "$when`: 오류로 꺼진다" ($started.WaitForExit(15000))
    "  끝난 번호 0x{0:X8}" -f $started.ExitCode
    Check "$when`: 다시 켜진다" (Wait-For { $h = Main; $h -ne [IntPtr]::Zero -and [C]::Pid($h) -ne $started.Id } 30)
    Start-Sleep 4
    Shot "crash-$when-2"
    Check "$when`: 앱이 하나만 돌고 있다" ((Running).Count -eq 1)
    if ($when -eq "later") {
      Check "later: 트레이에 있던 앱은 트레이로 돌아간다" (-not [C]::IsWindowVisible((Main)))
      Start-Process $exe  # 다시 실행하면 켜져 있는 창을 보인다
      Check "later: 트레이에서 다시 열린다" (Wait-For { [C]::IsWindowVisible((Main)) } 10)
      Start-Sleep 1
      Shot "crash-later-3"
    }
    else { Check "$when`: 창이 보인다" ([C]::IsWindowVisible((Main))) }
    Check "$when`: 저장한 것이 남아 있다" ((Get-Content $file -Raw).Contains("kept$when"))
    Stop-All
  }

  # 누가 끝낸 것은 다시 켜지 않는다. 지켜보던 프로세스도 남지 않는다.
  Open-With "killed"
  Check "killed: 창이 뜬다" (Wait-For { [C]::IsWindowVisible((Main)) } 30)
  Start-Sleep 2
  $started.Kill()
  Check "killed: 강제로 끝내면 아무것도 남지 않는다" (Wait-For { (Every).Count -eq 0 } 10)
  Start-Sleep 3
  Check "killed: 다시 켜지지 않는다" ((Every).Count -eq 0)
  Stop-All

  # 켤 때마다 오류가 나면 한 번만 다시 켜 보고, 까닭을 알리며 기본 플러그인만으로 켤지 묻는 창만 남는다.
  function Answer($button) { [C]::PostMessageW([C]::FindWindowW([NullString]::Value, "Corathing 오류"), 0x111, [IntPtr]$button, [IntPtr]::Zero) | Out-Null }
  Open-With "start"
  Check "start: 멈추고 까닭을 알린다" (Wait-For { [C]::FindWindowW([NullString]::Value, "Corathing 오류") -ne [IntPtr]::Zero } 60)
  Start-Sleep 1
  Shot "crash-start"
  Check "start: 본 창은 없다" ((Main) -eq [IntPtr]::Zero)
  Check "start: 다시 켜 본 것은 한 번" (@(Select-String -Path $log -Pattern "꺼져서 다시 켠다" -Encoding utf8).Count -eq 1)
  Answer 7  # 아니요
  Check "start: 아니요를 누르면 아무것도 남지 않는다" (Wait-For { (Every).Count -eq 0 } 10)
  $script:log = Join-Path $Out "start-again.log"
  $script:started = Start-Process $exe -PassThru -RedirectStandardError $log
  Check "start: 직접 켜면 또 멈추고 묻는다" (Wait-For { [C]::FindWindowW([NullString]::Value, "Corathing 오류") -ne [IntPtr]::Zero } 60)
  Answer 6  # 예
  Check "start: 예를 누르면 켜진다" (Wait-For { [C]::IsWindowVisible((Main)) } 30)
  Start-Sleep 5
  Shot "crash-start-no-plugins"
  Check "start: 기본 플러그인만으로는 꺼지지 않는다" ((Running).Count -eq 1 -and [C]::IsWindowVisible((Main)))
} finally {
  Stop-All
  Get-ChildItem $Out -Filter *.log | ForEach-Object { "--- $($_.Name)"; Get-Content $_.FullName }
}
"실패 $script:failed 건"
exit $(if ($script:failed) { 1 } else { 0 })
