# 윈도우에서 창을 실제로 눌러 본다: 기본 제목줄이 없는지, × 가 트레이로 보내는지, 다시 열리는지,
# 끌어 옮기기·최대화·크기 조절이 되는지, 트레이 메뉴의 끝내기로 꺼지는지, 전역 단축키가 듣는지,
# 적자마자 끝내도 남는지.
#   pwsh scripts/windows-window-check.ps1 <corathing.exe> <캡처 폴더>
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = "Stop"
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory -Force -Path $Out | Out-Null
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class W {
  public struct RECT { public int Left, Top, Right, Bottom; }
  public struct POINT { public int X, Y; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
  [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint f, UIntPtr e);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
  // 이 프로세스가 화면에 보이고 있는 창의 수
  public static int Visible(uint pid) {
    int n = 0;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid && IsWindowVisible(h)) n++; return true; }, IntPtr.Zero);
    return n;
  }
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int t, uint f);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
"@
[W]::SetProcessDPIAware() | Out-Null
$script:failed = 0
function Check($name, $ok) {
  if ($ok) { "통과  $name" } else { "실패  $name"; $script:failed++ }
}
function Wait-For([scriptblock]$cond, $seconds = 10) {
  for ($i = 0; $i -lt $seconds * 10; $i++) { if (& $cond) { return $true }; Start-Sleep -Milliseconds 100 }
  return $false
}
function Shot($name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save((Join-Path (Resolve-Path $Out) "$name.png")); $g.Dispose(); $bmp.Dispose()
}
function Pixel($x, $y) {
  $bmp = New-Object System.Drawing.Bitmap 1, 1
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($x, $y, 0, 0, $bmp.Size)
  $p = $bmp.GetPixel(0, 0); $g.Dispose(); $bmp.Dispose()
  "{0:X2}{1:X2}{2:X2}" -f $p.R, $p.G, $p.B
}
function Move-To($x, $y) {
  [W]::SetCursorPos($x, $y) | Out-Null
  [W]::mouse_event(1, 1, 0, 0, [UIntPtr]::Zero); [W]::mouse_event(1, -1, 0, 0, [UIntPtr]::Zero)
  Start-Sleep -Milliseconds 200
}
function Press { [W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero) }
function Release { [W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) }
function Click($x, $y) { Move-To $x $y; Press; Start-Sleep -Milliseconds 60; Release }
# 키를 차례로 누르고 거꾸로 뗀다 (가상 키 번호)
function Chord([byte[]]$keys) {
  foreach ($k in $keys) { [W]::keybd_event($k, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 30 }
  [array]::Reverse($keys)
  foreach ($k in $keys) { [W]::keybd_event($k, 0, 2, [UIntPtr]::Zero); Start-Sleep -Milliseconds 30 }
}
function Drag([int]$x, [int]$y, [int]$dx, [int]$dy) {
  Move-To $x $y; Press; Start-Sleep -Milliseconds 150
  for ($i = 1; $i -le 10; $i++) { Move-To ($x + [int]($dx * $i / 10)) ($y + [int]($dy * $i / 10)) }
  Release; Start-Sleep -Milliseconds 400
}
function Rect($h) { $r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null; $r }
# 창 안쪽의 화면 좌표
function Client($h) {
  $r = New-Object W+RECT; [W]::GetClientRect($h, [ref]$r) | Out-Null
  $p = New-Object W+POINT; [W]::ClientToScreen($h, [ref]$p) | Out-Null
  [pscustomobject]@{ Left = $p.X; Top = $p.Y; Right = $p.X + $r.Right; Bottom = $p.Y + $r.Bottom }
}

$env:CORATHING_HOME = Join-Path ([System.IO.Path]::GetTempPath()) ("corathing-check-" + [guid]::NewGuid())
New-Item -ItemType Directory -Force -Path $env:CORATHING_HOME | Out-Null
$log = Join-Path $Out "app.log"
$app = Start-Process $Exe -PassThru -RedirectStandardError $log
try {
  $opened = Wait-For { $script:main = [W]::FindWindowW([NullString]::Value, "Corathing"); $main -ne [IntPtr]::Zero -and [W]::IsWindowVisible($main) } 30
  Check "창이 뜬다" $opened
  if (-not $opened) { Get-Content $log; exit 1 }
  Start-Sleep 3
  Shot "1-window"
  $r = Rect $main; $c = Client $main
  "창 $($r.Left),$($r.Top) ~ $($r.Right),$($r.Bottom) / 안쪽 $($c.Left),$($c.Top) ~ $($c.Right),$($c.Bottom)"
  Check "기본 제목줄이 없다 (안쪽이 창 맨 위에서 시작)" ($c.Top -eq $r.Top)

  Click ($c.Right - 20) ($c.Top + 20)
  Check "× 를 누르면 창이 사라진다" (Wait-For { -not [W]::IsWindowVisible($main) } 5)
  Start-Sleep 1
  Check "앱은 계속 돈다" (-not $app.HasExited)
  Shot "2-hidden"

  $tray = [W]::FindWindowW("tray_icon_app", [NullString]::Value)
  Check "트레이 아이콘이 있다" ($tray -ne [IntPtr]::Zero)
  # 트레이 아이콘 왼쪽 클릭이 앱에 보내는 메시지 (tray-icon 의 WM_USER_TRAYICON)
  [W]::PostMessageW($tray, 6002, [IntPtr]::Zero, [IntPtr]0x202) | Out-Null
  Check "트레이를 누르면 다시 보인다" (Wait-For { [W]::IsWindowVisible($main) } 5)
  Start-Sleep 1
  $c = Client $main
  Check "다시 보인 창에 화면이 그려져 있다" ((Pixel ($c.Left + 450) ($c.Top + 60)) -eq "0F131B")
  Check "다시 보인 창이 맨 앞이다" ([W]::GetForegroundWindow() -eq $main)
  Shot "3-shown-again"

  [W]::PostMessageW($main, 0x112, [IntPtr]0xF060, [IntPtr]::Zero) | Out-Null  # Alt+F4, 작업 표시줄의 닫기
  Check "Alt+F4 도 트레이로 보낸다" (Wait-For { -not [W]::IsWindowVisible($main) } 5)
  $second = Start-Process $Exe -PassThru
  Check "명령 창이 함께 열리지 않는다" (-not (Wait-For { [W]::FindWindowW([NullString]::Value, (Resolve-Path $Exe).Path) -ne [IntPtr]::Zero } 3))
  Check "두 번째 실행은 바로 끝난다" ($second.WaitForExit(15000))
  Check "두 번째 실행이 창을 다시 보인다" (Wait-For { [W]::IsWindowVisible($main) } 5)
  Start-Sleep 1

  # 화면이 좁은 곳에서도 끌 자리가 있게 줄여 놓고, 오른쪽 가장자리와 앱 이름을 끌어 본다.
  [W]::SetWindowPos($main, [IntPtr]::Zero, 40, 40, 880, 600, 0x14) | Out-Null
  Start-Sleep 1
  $r = Rect $main; $c = Client $main
  Drag ($c.Right + 3) ($c.Top + 300) (-120) 0
  $r2 = Rect $main
  Check "오른쪽 가장자리로 크기를 바꾼다 ($($r.Right - $r.Left) → $($r2.Right - $r2.Left))" (($r.Right - $r.Left) - ($r2.Right - $r2.Left) -gt 80)
  $c = Client $main
  Drag ($c.Left + 90) ($c.Top + 35) 70 30
  $r3 = Rect $main
  Check "앱 이름을 끌면 창이 움직인다 ($($r2.Left),$($r2.Top) → $($r3.Left),$($r3.Top))" ($r3.Left - $r2.Left -gt 40)
  Shot "4-moved"
  $c = Client $main
  Click ($c.Right - 60) ($c.Top + 20)
  Check "최대화 버튼" (Wait-For { [W]::IsZoomed($main) } 5)
  Start-Sleep 1
  Shot "5-maximized"
  $c = Client $main
  Click ($c.Right - 20) ($c.Top + 1)
  Check "최대화한 창에서 맨 구석의 × 도 눌린다" (Wait-For { -not [W]::IsWindowVisible($main) } 5)
  [W]::PostMessageW($tray, 6002, [IntPtr]::Zero, [IntPtr]0x202) | Out-Null
  Check "최대화한 채로 다시 보인다" ((Wait-For { [W]::IsWindowVisible($main) } 5) -and [W]::IsZoomed($main))
  Start-Sleep 1
  $c = Client $main
  Move-To ($c.Left + 90) ($c.Top + 35)
  Press; Release; Start-Sleep -Milliseconds 80; Press; Release
  Check "앱 이름을 두 번 누르면 원래 크기로" (Wait-For { -not [W]::IsZoomed($main) } 5)
  Start-Sleep -Milliseconds 700
  $c = Client $main
  Click ($c.Right - 100) ($c.Top + 20)
  Check "최소화 버튼" (Wait-For { [W]::IsIconic($main) } 5)
  Start-Process $Exe -Wait
  Check "최소화한 창도 다시 열린다" (Wait-For { -not [W]::IsIconic($main) } 5)
  Start-Sleep 1

  # 좁은 창에서는 윗줄 버튼이 다음 줄로 넘어가므로 다시 넓힌다.
  [W]::SetWindowPos($main, [IntPtr]::Zero, 20, 40, 960, 600, 0x14) | Out-Null
  Start-Sleep 1
  $c = Client $main
  Click ($c.Right - 155) ($c.Top + 35)
  $ok = Wait-For { $script:settings = [W]::FindWindowW([NullString]::Value, "Corathing 설정"); $settings -ne [IntPtr]::Zero } 10
  Check "설정창이 열린다" $ok
  if ($ok) {
    Start-Sleep 2
    Shot "6-settings"
    $r = Rect $settings; $c = Client $settings
    Check "설정창도 기본 제목줄이 없다" ($c.Top -eq $r.Top)
    Click ($c.Right - 20) ($c.Top + 20)
    Check "설정창의 × 는 설정창만 닫는다" ((Wait-For { -not [W]::IsWindow($settings) } 5) -and [W]::IsWindowVisible($main))
  }

  Start-Sleep 3  # 2초마다 저장한다
  $before = Rect $main
  # 트레이 메뉴 네 번째 줄 "끝내기" (muda 가 1000 부터 번호를 준다)
  [W]::PostMessageW($tray, 0x111, [IntPtr]1003, [IntPtr]::Zero) | Out-Null
  Check "트레이 메뉴의 끝내기로 꺼진다" ($app.WaitForExit(10000))

  # 껐다 켜도 자리가 밀리지 않는지
  $app = Start-Process $Exe -PassThru -RedirectStandardError $log
  Wait-For { $script:main = [W]::FindWindowW([NullString]::Value, "Corathing"); $main -ne [IntPtr]::Zero -and [W]::IsWindowVisible($main) } 30 | Out-Null
  Start-Sleep 2
  $after = Rect $main
  Check "다시 켜면 같은 자리 ($($before.Left),$($before.Top),$($before.Right),$($before.Bottom) → $($after.Left),$($after.Top),$($after.Right),$($after.Bottom))" `
    ($before.Left -eq $after.Left -and $before.Top -eq $after.Top -and $before.Right -eq $after.Right -and $before.Bottom -eq $after.Bottom)

  # 전역 단축키 (처음 값: Ctrl+Alt+C 는 본 창, Ctrl+Alt+Space 는 빠른 실행 바)
  $c = Client $main
  Click ($c.Right - 20) ($c.Top + 20)
  Wait-For { -not [W]::IsWindowVisible($main) } 5 | Out-Null
  Chord 0x11, 0x12, 0x43
  Check "Ctrl+Alt+C 가 감춘 창을 다시 보인다" (Wait-For { [W]::IsWindowVisible($main) } 5)
  Start-Sleep 1
  $windows = [W]::Visible($app.Id)
  Chord 0x11, 0x12, 0x20
  Check "Ctrl+Alt+Space 가 빠른 실행 바를 띄운다" (Wait-For { [W]::Visible($app.Id) -gt $windows } 5)
  Start-Sleep 1
  Shot "7-quick-bar"
  $c = Client $main
  Click ($c.Right - 15) ($c.Bottom - 25)
  Check "다른 곳을 누르면 빠른 실행 바가 닫힌다" (Wait-For { [W]::Visible($app.Id) -eq $windows } 5)

  # 메모에 적고 2초마다 하는 저장이 돌기 전에 끝낸다. 그 사이 저장이 돌았으면 새 말로 다시 적는다.
  $file = Join-Path $env:CORATHING_HOME "workspace.json"
  $tray = [W]::FindWindowW("tray_icon_app", [NullString]::Value)
  Click ($c.Left + 108) ($c.Top + 180)
  Start-Sleep 1
  for ($try = 1; $try -le 5; $try++) {
    $word = "lastword$try"
    [System.Windows.Forms.SendKeys]::SendWait($word)
    Start-Sleep -Milliseconds 300
    $unsaved = -not (Get-Content $file -Raw).Contains($word)
    if ($unsaved) { break }
  }
  [W]::PostMessageW($tray, 0x111, [IntPtr]1003, [IntPtr]::Zero) | Out-Null
  $quit = $app.WaitForExit(10000)
  Check "저장이 돌기 전에 끝내기를 눌렀다 ($try 번째)" ($quit -and $unsaved)
  Check "끝내기 직전에 적은 메모가 남는다" ((Get-Content $file -Raw).Contains($word))
  if (-not $quit) { $app.Kill(); $app.WaitForExit() }
  Check "끝내면 앱을 지켜보던 프로세스도 끝난다" (Wait-For { -not (Get-Process corathing -ErrorAction SilentlyContinue) } 10)

  # 화면 채우기: 보이는 부분이 작업 영역에 꼭 맞는지
  $ws = Get-Content $file -Raw | ConvertFrom-Json
  $ws.settings.window.placement = "fill"
  $ws | ConvertTo-Json -Depth 100 | Set-Content $file
  $app = Start-Process $Exe -PassThru -RedirectStandardError $log
  Wait-For { $script:main = [W]::FindWindowW([NullString]::Value, "Corathing"); $main -ne [IntPtr]::Zero -and [W]::IsWindowVisible($main) } 30 | Out-Null
  Start-Sleep 2
  $area = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
  $c = Client $main
  Check "화면 채우기 ($($c.Left),$($c.Top),$($c.Right),$($c.Bottom) / 작업 영역 $area)" `
    ($c.Left -eq $area.Left -and $c.Top -eq $area.Top -and $c.Right -eq $area.Right -and $c.Bottom -eq $area.Bottom)
  Shot "8-fill"
} finally {
  if (-not $app.HasExited) { $app.Kill() }
  "앱이 남긴 오류:"; Get-Content $log
}
"실패 $script:failed 건"
exit $(if ($script:failed) { 1 } else { 0 })
