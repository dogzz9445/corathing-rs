# 윈도우에서 설정창으로 플러그인을 끄고 켜며, "지금 다시 켜기" 와 카드에 적은 것이 남는지 본다.
#   pwsh scripts/windows-plugins-check.ps1 <corathing.exe 가 있는 폴더> <corathing_crash_test.dll> <캡처 폴더>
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
  public struct RECT { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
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
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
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
function Dump($name) {
  Shot $name
  $src = [System.Drawing.Image]::FromFile((Join-Path $Out "$name.png"))
  $small = New-Object System.Drawing.Bitmap 720, 780
  $g = [System.Drawing.Graphics]::FromImage($small); $g.DrawImage($src, 0, 0, $src.Width, $src.Height); $g.Dispose(); $src.Dispose()
  $m = New-Object System.IO.MemoryStream
  $small.Save($m, [System.Drawing.Imaging.ImageFormat]::Png)
  $b = [Convert]::ToBase64String($m.ToArray())
  "PIC-START"; for ($i = 0; $i -lt $b.Length; $i += 4000) { "PIC " + $b.Substring($i, [Math]::Min(4000, $b.Length - $i)) }; "PIC-END"
}
function Settings { [C]::FindWindowW([NullString]::Value, "Corathing 설정") }
function Main { [C]::FindWindowW([NullString]::Value, "Corathing") }
function Running { @(Get-Process corathing -ErrorAction SilentlyContinue) }
function Stop-All { Running | Stop-Process -Force; Wait-For { (Running).Count -eq 0 } 10 | Out-Null }

$dir = Join-Path ([System.IO.Path]::GetTempPath()) ("corathing-plugins-" + [guid]::NewGuid())
Copy-Item $Build $dir -Recurse
Copy-Item $Plugin (Join-Path $dir "plugins/corathing_plugin_crash_test.dll")
$exe = Join-Path $dir "corathing.exe"
$env:CORATHING_HOME = Join-Path $dir "home"
New-Item -ItemType Directory -Path $env:CORATHING_HOME | Out-Null
$file = Join-Path $env:CORATHING_HOME "workspace.json"
$list = Join-Path $env:CORATHING_HOME "plugins.json"
$template = Get-Content (Join-Path $PSScriptRoot "sim/crash.json") -Raw
function Is-Off { (Get-Content $list -Raw | ConvertFrom-Json).off -contains "corathing_plugin_crash_test" }
$script:runs = 0
function Open-App([string[]]$with) {
  $script:runs++
  $script:log = Join-Path $Out "plugins-$runs.log"
  $script:started = if ($with) { Start-Process $exe -ArgumentList $with -PassThru -RedirectStandardError $log } else { Start-Process $exe -PassThru -RedirectStandardError $log }
  if (-not (Wait-For { [C]::IsWindowVisible((Main)) } 30)) { Check "창이 뜬다" $false; Get-Content $log }
  Start-Sleep 2
}
# 설정창을 맨 아래까지 내리면 플러그인 칸이 보인다. 줄은 파일 이름 순서다.
function Open-Settings {
  Open-App "--show-settings"
  Wait-For { [C]::IsWindowVisible((Settings)) } 10 | Out-Null
  $script:settings = Settings
  [C]::SetWindowPos($settings, [IntPtr]::Zero, 20, 4, 680, 740, 0x4) | Out-Null
  [C]::SetForegroundWindow($settings) | Out-Null
  Start-Sleep -Milliseconds 700
  $r = New-Object C+POINT; $r.X = 338; $r.Y = 300
  [C]::ClientToScreen($settings, [ref]$r) | Out-Null
  Uncover $settings $r
  [C]::SetCursorPos($r.X, $r.Y) | Out-Null
  for ($i = 0; $i -lt 40; $i++) { [C]::mouse_event(0x800, 0, 0, [uint32]4294967176, [UIntPtr]::Zero); Start-Sleep -Milliseconds 15 }  # 아래로 한 칸(-120)
  Start-Sleep -Milliseconds 700
}
# 아래 끝에서 잰 자리. 창 높이는 화면 크기에 따라 달라질 수 있다.
function From-Bottom($x, $up) {
  $c = New-Object C+RECT; [C]::GetClientRect($settings, [ref]$c) | Out-Null
  Click $settings $x ($c.Bottom - $up)
}
function Flip { From-Bottom 624 111 }
# 느린 컴퓨터에서는 밀린 휠을 다 그린 뒤에야 누른 것을 받는다.
function Check-List($name, $off) {
  $clock = [Diagnostics.Stopwatch]::StartNew()
  $ok = Wait-For { (Is-Off) -eq $off } 10
  Check $name $ok
  if (-not $ok) { Dump "plugins-missed" }
  "  누르고 $($clock.ElapsedMilliseconds)ms 뒤"
  Start-Sleep -Milliseconds 700
}
function Restart-Now {
  From-Bottom 158 51
  Check "$args`: 앞의 앱이 끝난다" ($started.WaitForExit(15000))
  Check "$args`: 새로 켜진다" (Wait-For { $h = Main; $h -ne [IntPtr]::Zero -and [C]::IsWindowVisible($h) -and [C]::Pid($h) -ne $started.Id } 30)
  Start-Sleep 3
  Check "$args`: 새로 켜진 창이 맨 앞이다" ([C]::GetForegroundWindow() -eq (Main))
  Check "$args`: 앱이 하나만 돌고 있다" ((Running).Count -eq 1)
}

try {
  $template.Replace("WHEN", "click") | Set-Content $file
  Open-Settings
  Shot "plugins-on"
  Flip
  Check-List "끄면 바로 적는다" $true
  Shot "plugins-turned-off"
  Restart-Now "끄고 다시 켜기"
  $main = Main
  [C]::SetWindowPos($main, [IntPtr]::Zero, 20, 40, 960, 600, 0x14) | Out-Null
  Start-Sleep 1
  $now = (Running)[0].Id
  Click $main 108 260
  Start-Sleep -Milliseconds 500
  [System.Windows.Forms.SendKeys]::SendWait("keptwhileoff")
  Start-Sleep 3  # 2초마다 저장한다
  Click $main 478 260
  Start-Sleep 2
  Shot "plugins-off-card"
  Check "꺼 둔 카드는 눌러도 오류가 없다" ((Running).Count -eq 1 -and (Running)[0].Id -eq $now)
  $saved = Get-Content $file -Raw
  Check "꺼 둔 동안 저장한 것이 남는다" ($saved.Contains("keptwhileoff"))
  Check "꺼 둔 카드의 상태가 그대로다" ($saved -match '"when":\s*"click"')
  Stop-All

  Open-Settings
  Shot "plugins-off"
  Flip
  Check-List "켜면 바로 적는다" $false
  Restart-Now "켜고 다시 켜기"
  $main = Main
  [C]::SetWindowPos($main, [IntPtr]::Zero, 20, 40, 960, 600, 0x14) | Out-Null
  Start-Sleep 1
  Shot "plugins-back"
  $now = (Running)[0].Id
  Click $main 478 260
  Check "카드가 돌아왔다 (누르면 오류를 내고 다시 켜진다)" (Wait-For { $r = Running; $r.Count -eq 1 -and $r[0].Id -ne $now } 20)
  Stop-All

  # 켤 때마다 오류를 내는 플러그인도 목록에 적으면 앱이 켜진다.
  $template.Replace("WHEN", "start") | Set-Content $file
  '{ "format": 1, "off": ["corathing_plugin_crash_test"] }' | Set-Content $list
  Open-App
  Check "켤 때마다 오류를 내던 플러그인을 끄면 앱이 켜져 있다" (-not $started.HasExited)
} finally {
  Stop-All
  Get-ChildItem $Out -Filter plugins-*.log | ForEach-Object { "--- $($_.Name)"; Get-Content $_.FullName }
}
"실패 $script:failed 건"
exit $(if ($script:failed) { 1 } else { 0 })
