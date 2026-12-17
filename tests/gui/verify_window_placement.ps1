<#
.SYNOPSIS
  ウィンドウの配置（表示するモニター、大きさ、位置。 仕様 window-placement）の実機の確認。 Furler の操作と、ウィンドウの矩形の測定を自動で行う。

.DESCRIPTION
  Windows の設定（テーマ、表示倍率、主モニター、モニターの配置）は変えない。 位置の保存（window_pos.toml）は、退避して、終わりに戻す。 モニターを 2 台以上つないだ状態で実行すると、
  cursor と番号の指定も確かめる（1 台のときは、それらの項目を MANUAL にする）。
  このスクリプトが行うのは、Furler の設定ファイルの差し替え、Furler の起動と表示、キー入力（Esc、F5）、マウス カーソルの移動、
  ウィンドウの余白のドラッグ（位置の保存の確認）、ウィンドウの矩形の測定、furler-inspect --monitors の実行、後始末だけである。 Enter（実行）は送らない。
  共通の処理（退避と復元、表示、記録）は tests\gui\verify_ui_lib.ps1 にある。

  1. Furler が起動していないことを確かめる（起動していれば、止める。 通知領域のアイコンから「終了」を選んでから、実行する）
  2. このスクリプトを、モニターごとの DPI に対応させ（画素の値を、仮想化なしで測るため）、EnumDisplayMonitors で、モニターの
     番号（表示デバイスの名前 \\.\DISPLAYn の n）、画面、作業領域を得る
  3. ケースごとに、tests\gui\configs\config_wp_base.toml の末尾に [ui.window.placement] などを足した設定を作り、Furler に読み込ませ
     （F5）、ウィンドウを閉じて開き直し（新しい表示で配置を求める）、ウィンドウの矩形を測って、期待の値と比べる
  4. 後始末（中断を含む）: config.toml を元に戻し（元がなければ消す）、このスクリプトが起動した Furler を終了する

  出力先: dist\verify\window_placement\<日時>[_<Label>]\ に、checks.csv（項目ごとの判定）、rects.csv（測定した矩形）、summary.txt、
  furler_log.txt、monitors_tool.txt（furler-inspect --monitors の出力）を置く。 判定は scripts\check_gui_evidence.py。

  実行中（約 1 分）は、マウスとキーボードに触れない。 マウス カーソルを、モニターの間で動かす。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 初回の実行で不具合があれば、画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  表示や再読み込みの後、測定までに待つ時間（ミリ秒）。 既定 800。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(100, 10000)][int]$SettleMs = 800
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }

# 画素の値を、拡大率に左右されずに測る（モニターごとの DPI に対応させる）。 ほかの処理の前に呼ぶ。
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

public static class WpMon {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int left, top, right, bottom; }
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  public struct MONITORINFOEX {
    public int cbSize; public RECT rcMonitor; public RECT rcWork; public uint dwFlags;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string szDevice;
  }
  delegate bool MonitorEnumProc(IntPtr h, IntPtr dc, ref RECT r, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumDisplayMonitors(IntPtr dc, IntPtr clip, MonitorEnumProc proc, IntPtr data);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool GetMonitorInfo(IntPtr h, ref MONITORINFOEX mi);
  [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr value);

  public static void MakePerMonitorAware() { SetProcessDpiAwarenessContext(new IntPtr(-4)); }

  public static List<MONITORINFOEX> List() {
    var list = new List<MONITORINFOEX>();
    EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, delegate (IntPtr h, IntPtr dc, ref RECT r, IntPtr d) {
      var mi = new MONITORINFOEX(); mi.cbSize = Marshal.SizeOf(typeof(MONITORINFOEX));
      if (GetMonitorInfo(h, ref mi)) list.Add(mi);
      return true;
    }, IntPtr.Zero);
    return list;
  }
}
'@
[WpMon]::MakePerMonitorAware()
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')

# モニターの一覧（番号の昇順）。 Number は、表示デバイスの名前 \\.\DISPLAYn の n（求められないとき 0）。
$Mons = @([WpMon]::List() | ForEach-Object {
    $n = 0
    if ($_.szDevice -match '^\\\\\.\\DISPLAY(\d{1,4})$') { $n = [int]$Matches[1] }
    [pscustomobject]@{
      Device = $_.szDevice; Number = $n; Primary = [bool]($_.dwFlags -band 1)
      Left = $_.rcMonitor.left; Top = $_.rcMonitor.top; Right = $_.rcMonitor.right; Bottom = $_.rcMonitor.bottom
      WLeft = $_.rcWork.left; WTop = $_.rcWork.top; WRight = $_.rcWork.right; WBottom = $_.rcWork.bottom
    }
  } | Sort-Object Number)
if ($Mons.Count -eq 0) { throw 'モニターの情報を得られない' }

$BaseConfig = Join-Path $PSScriptRoot 'configs\config_wp_base.toml'
if (-not (Test-Path -LiteralPath $BaseConfig)) { throw "設定がない: $BaseConfig" }
$BaseText = [System.IO.File]::ReadAllText($BaseConfig, [System.Text.Encoding]::UTF8)
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

function ConvertTo-Px([int]$Px, [int]$Dpi) { [int][Math]::Floor($Px * $Dpi / 96) }

# 作業領域の幅に対する、自動の幅（作業領域の半分を、96 DPI の 640〜1,100 画素の DPI 倍に収め、作業領域より広くしない）。
function Get-AutoWidth([int]$WorkWidth, [int]$Dpi) {
  $w = [Math]::Floor($WorkWidth / 2)
  $w = [Math]::Max($w, (ConvertTo-Px 640 $Dpi))
  $w = [Math]::Min($w, (ConvertTo-Px 1100 $Dpi))
  return [int][Math]::Min($w, $WorkWidth)
}

# 設定ファイルを、基準の設定と、ケースの本文（[ui.window.placement] など）で作る。
function Write-CaseConfig([string]$Body) {
  [System.IO.File]::WriteAllText($script:ConfigFile, $BaseText + "`n" + $Body + "`n", $Utf8NoBom)
}

# 設定を Furler に読ませ、ウィンドウを閉じて、新しい表示ができる状態にする。 最初は起動する。
function Use-CaseConfig([string]$Body) {
  Write-CaseConfig $Body
  if (-not $script:Started) {
    Start-Furler
  } else {
    Invoke-Reload
  }
  Hide-Furler
}

# 表示する。 カーソルは、Move-CursorAway で、主モニターの右下の隅へ動く。
function Show-AndMeasure([string]$Name) {
  Show-Furler
  Start-Sleep -Milliseconds $script:SettleMs
  return (Measure-Furler $Name)
}

# カーソルを動かさずに表示する（monitor = "cursor" の確認用。 Show-Furler は、カーソルを隅へ動かす）。
function Show-FurlerAtCursor {
  $second = Start-Process -FilePath $script:Exe -PassThru
  if (-not $second.WaitForExit(5000)) { Write-Warning '2 つ目の起動が終了しない' }
  $hwnd = Get-FurlerWindow
  [void](Wait-Until { [FurlerUi]::IsWindowVisible($hwnd) } 5000)
  Start-Sleep -Milliseconds $script:SettleMs
}

# ウィンドウの矩形と DPI を測り、rects.csv に残し、中心のあるモニターを返す。
function Measure-Furler([string]$Name) {
  $hwnd = Get-FurlerWindow
  $r = New-Object FurlerUi+RECT
  [void][FurlerUi]::GetWindowRect($hwnd, [ref]$r)
  $dpi = [int][FurlerUi]::GetDpiForWindow($hwnd)
  $cx = [int](($r.Left + $r.Right) / 2); $cy = [int](($r.Top + $r.Bottom) / 2)
  $mon = $script:Mons | Where-Object { $cx -ge $_.Left -and $cx -lt $_.Right -and $cy -ge $_.Top -and $cy -lt $_.Bottom } | Select-Object -First 1
  $number = if ($mon) { $mon.Number } else { 0 }
  $script:Rects.Add("$Name,$($r.Left),$($r.Top),$($r.Right - $r.Left),$($r.Bottom - $r.Top),$dpi,$number")
  [pscustomobject]@{ Left = $r.Left; Top = $r.Top; Width = $r.Right - $r.Left; Height = $r.Bottom - $r.Top; Dpi = $dpi; Mon = $mon }
}

# クライアント領域（内容）とウィンドウ全体の大きさ（画素）。 タイトルバーを表示しても、内容の大きさは、指定どおりになる（4.7）。
function Measure-Client {
  $hwnd = Get-FurlerWindow
  $c = New-Object FurlerUi+RECT
  [void][FurlerUi]::GetClientRect($hwnd, [ref]$c)
  $w = New-Object FurlerUi+RECT
  [void][FurlerUi]::GetWindowRect($hwnd, [ref]$w)
  [pscustomobject]@{
    CW = $c.Right - $c.Left; CH = $c.Bottom - $c.Top; WW = $w.Right - $w.Left; WH = $w.Bottom - $w.Top
    Dpi = [int][FurlerUi]::GetDpiForWindow($hwnd)
  }
}

function Test-InsideWork($M, $Mon) {
  return ($null -ne $Mon) -and ($M.Left -ge $Mon.WLeft) -and ($M.Top -ge $Mon.WTop) -and
    (($M.Left + $M.Width) -le $Mon.WRight) -and (($M.Top + $M.Height) -le $Mon.WBottom)
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'window_placement' -Label $Label -SettleMs $SettleMs -LocalPatterns @('window_pos.toml*')
$script:Rects = New-Object System.Collections.Generic.List[string]
try {
  # ---- a: 既定（設定なし）。 現在の配置と同じ（1.7） ----
  Use-CaseConfig ''
  $a = Show-AndMeasure 'a_default'
  $w = $a.Mon
  $okA = $false; $actA = '測定できない'
  if ($w) {
    $ww = $w.WRight - $w.WLeft; $wh = $w.WBottom - $w.WTop
    $expW = Get-AutoWidth $ww $a.Dpi
    $expL = $w.WLeft + [int][Math]::Floor(($ww - $expW) / 2)
    $expT = $w.WTop + [int][Math]::Floor($wh / 5)
    $okA = ($a.Width -eq $expW) -and ($a.Left -eq $expL) -and ($a.Top -eq $expT)
    $actA = "幅 $($a.Width)（期待 $expW）、左 $($a.Left)（期待 $expL）、上 $($a.Top)（期待 $expT）"
  }
  Test-Check 'WP-DEFAULT' 'window-placement/1.7' '設定を書かないとき、幅は自動、水平は中央、上端は作業領域の高さの 20 %' '幅、左、上が、従来の式と一致' $actA $okA
  Hide-Furler

  # ---- b: 画素の幅、左、上（4.2、5.1） ----
  Use-CaseConfig "[ui.window.placement]`nwidth = 900`nleft = 40`ntop = 30"
  $b = Show-AndMeasure 'b_pixels'
  $okB = $false; $actB = '測定できない'
  if ($b.Mon) {
    $expW = [Math]::Min((ConvertTo-Px 900 $b.Dpi), $b.Mon.WRight - $b.Mon.WLeft)
    $expL = $b.Mon.WLeft + (ConvertTo-Px 40 $b.Dpi); $expT = $b.Mon.WTop + (ConvertTo-Px 30 $b.Dpi)
    $okB = ($b.Width -eq $expW) -and ($b.Left -eq $expL) -and ($b.Top -eq $expT)
    $actB = "幅 $($b.Width)（期待 $expW）、左 $($b.Left)（期待 $expL）、上 $($b.Top)（期待 $expT）"
  }
  Test-Check 'WP-PIXELS' 'window-placement/4.2' '幅、左、上を画素で指定すると、DPI 倍の値になる' '幅 900、左 40、上 30 の DPI 倍' $actB $okB
  Hide-Furler

  # ---- c: 割合の幅、左、上（4.2、5.2） ----
  Use-CaseConfig "[ui.window.placement]`nwidth = `"60%`"`nleft = `"10%`"`ntop = `"10%`""
  $c = Show-AndMeasure 'c_percent'
  $okC = $false; $actC = '測定できない'
  if ($c.Mon) {
    $ww = $c.Mon.WRight - $c.Mon.WLeft; $wh = $c.Mon.WBottom - $c.Mon.WTop
    $expW = [int][Math]::Floor($ww * 60 / 100)
    $expL = $c.Mon.WLeft + [int][Math]::Floor($ww * 10 / 100); $expT = $c.Mon.WTop + [int][Math]::Floor($wh * 10 / 100)
    $okC = ($c.Width -eq $expW) -and ($c.Left -eq $expL) -and ($c.Top -eq $expT)
    $actC = "幅 $($c.Width)（期待 $expW）、左 $($c.Left)（期待 $expL）、上 $($c.Top)（期待 $expT）"
  }
  Test-Check 'WP-PERCENT' 'window-placement/4.2' '幅、左、上を割合で指定すると、作業領域に対する割合の値になる' '幅 60 %、左 10 %、上 10 %' $actC $okC
  Hide-Furler

  # ---- d: 画素の高さ（4.4。 高さは、指定より、1 行の高さ未満だけ低くなる） ----
  Use-CaseConfig "[ui.window.placement]`nheight = 600"
  $d = Show-AndMeasure 'd_height_px'
  $target = ConvertTo-Px 600 $d.Dpi
  $slack = ConvertTo-Px 60 $d.Dpi
  Test-Check 'WP-HEIGHT-PX' 'window-placement/4.4' '高さを画素で指定すると、一覧の行数が高さから決まり、高さは指定の高さ以下で、1 行未満だけ低い' "高さ $target 以下、$($target - $slack) 超" "高さ $($d.Height)" (($d.Height -le $target) -and ($d.Height -gt ($target - $slack)))
  Hide-Furler

  # ---- e: rows = 5、高さは自動（4.3） ----
  Use-CaseConfig "[ui.list]`nrows = 5"
  $e = Show-AndMeasure 'e_rows5'
  Test-Check 'WP-ROWS' 'window-placement/4.3' '高さが自動のとき、一覧の行数は [ui.list] rows になる' "高さが、既定（10 行）の $($a.Height) より低い" "高さ $($e.Height)" ($e.Height -lt $a.Height)
  Hide-Furler

  # ---- f: rows = 5 と height = 600（4.4。 rows は使わない） ----
  Use-CaseConfig "[ui.list]`nrows = 5`n[ui.window.placement]`nheight = 600"
  $f = Show-AndMeasure 'f_rows5_height'
  Test-Check 'WP-HEIGHT-ROWS' 'window-placement/4.4' '高さを指定したとき、rows は使わない' "高さが d と同じ（$($d.Height)）" "高さ $($f.Height)" ($f.Height -eq $d.Height)
  Hide-Furler

  # ---- g: 表示中の再読み込み（6.1） ----
  Use-CaseConfig ''
  $g0 = Show-AndMeasure 'g_before_reload'
  Write-CaseConfig "[ui.window.placement]`nwidth = `"60%`""
  Invoke-Reload
  $g1 = Measure-Furler 'g_after_reload'
  $expG = if ($g1.Mon) { [int][Math]::Floor(($g1.Mon.WRight - $g1.Mon.WLeft) * 60 / 100) } else { 0 }
  Test-Check 'WP-RELOAD' 'window-placement/6.1' '表示中に設定を再読み込みすると、再起動せずに、幅が新しい設定になる' "幅 $expG（前は $($g0.Width)）" "幅 $($g1.Width)" ($g1.Width -eq $expG)
  Hide-Furler

  # ---- h: monitor = 番号（3.3） ----
  $numFails = @(); $numNote = @()
  foreach ($m in $Mons) {
    if ($m.Number -le 0) { continue }
    Use-CaseConfig "[ui.window.placement]`nmonitor = $($m.Number)`nwidth = 900"
    $h = Show-AndMeasure "h_monitor_$($m.Number)"
    $expW = [Math]::Min((ConvertTo-Px 900 $h.Dpi), $m.WRight - $m.WLeft)
    $ok = ($h.Mon -and $h.Mon.Number -eq $m.Number) -and (Test-InsideWork $h $m) -and ($h.Width -eq $expW)
    $numNote += "$($m.Number): 幅 $($h.Width)（期待 $expW）、モニター $(if ($h.Mon) { $h.Mon.Number } else { '-' })"
    if (-not $ok) { $numFails += $m.Number }
    Hide-Furler
  }
  Test-Check 'WP-NUMBER' 'window-placement/3.3' 'monitor に番号を指定すると、その番号のモニターの作業領域に、DPI 倍の幅で表示する' 'すべてのモニターで一致' ($numNote -join ' / ') ($numFails.Count -eq 0)

  # ---- i: monitor = "cursor"（3.2。 モニターが 2 台以上のとき） ----
  if ($Mons.Count -ge 2) {
    Use-CaseConfig "[ui.window.placement]`nmonitor = `"cursor`""
    $curFails = @(); $curNote = @()
    foreach ($m in $Mons) {
      $x = [int](($m.Left + $m.Right) / 2); $y = [int](($m.Top + $m.Bottom) / 2)
      [void][FurlerUi]::SetCursorPos($x, $y)
      Start-Sleep -Milliseconds 200
      Show-FurlerAtCursor
      $i = Measure-Furler "i_cursor_$($m.Number)"
      $ok = Test-InsideWork $i $m
      $curNote += "$($m.Number): $(if ($ok) { '一致' } else { '不一致' })"
      if (-not $ok) { $curFails += $m.Number }
      Hide-Furler
      # 前面でないまま表示が残ったときは、前面にしてから閉じる（Esc を、ほかのウィンドウへ送らない）。
      if (Test-FurlerVisible) { Show-Furler; Hide-Furler }
    }
    Test-Check 'WP-CURSOR' 'window-placement/3.2' 'monitor = "cursor" で、マウス カーソルのあるモニターに表示する' 'すべてのモニターで一致' ($curNote -join ' / ') ($curFails.Count -eq 0)
  } else {
    Add-Check 'WP-CURSOR' 'window-placement/3.2' 'monitor = "cursor" で、マウス カーソルのあるモニターに表示する' 'モニターが 2 台以上' 'モニターが 1 台のため、判定しない' 'MANUAL'
  }

  # ---- j: 該当しない番号（3.4。 警告は、再読み込みまで 1 回） ----
  $missing = [int](($Mons | Measure-Object -Property Number -Maximum).Maximum) + 5
  Use-CaseConfig "[ui.window.placement]`nmonitor = $missing"
  $off = Get-LogLength
  $j1 = Show-AndMeasure 'j_missing_1'
  Hide-Furler
  $j2 = Show-AndMeasure 'j_missing_2'
  $count1 = Get-IdCount $off 'ui.monitor_unavailable'
  Test-Check 'WP-MISSING' 'window-placement/3.4' '該当しない番号では、前面のウィンドウのモニターに表示し、警告 ui.monitor_unavailable は、2 回の表示で 1 回' "モニターの内に表示、警告 1 回" "警告 $count1 回、モニター $(if ($j1.Mon) { $j1.Mon.Number } else { '-' })" (($count1 -eq 1) -and ($null -ne $j1.Mon) -and (Test-InsideWork $j1 $j1.Mon))
  Invoke-Reload
  Hide-Furler
  $off2 = Get-LogLength
  [void](Show-AndMeasure 'j_missing_3')
  $count2 = Get-IdCount $off2 'ui.monitor_unavailable'
  Test-Check 'WP-MISSING-RELOAD' 'window-placement/3.4' '設定を再読み込みした後の最初の表示で、警告を、もう一度出す' '警告 1 回' "警告 $count2 回" ($count2 -eq 1)
  Hide-Furler

  # ---- k: furler-inspect --monitors（8.1、8.2） ----
  $inspect = Join-Path $ProjectDir 'dist\bin\test\furler-inspect.exe'
  if (Test-Path -LiteralPath $inspect) {
    $outFile = Join-Path $script:Out 'monitors_tool.txt'
    $p = Start-Process -FilePath $inspect -ArgumentList '--monitors' -NoNewWindow -Wait -PassThru -RedirectStandardOutput $outFile
    $lines = @([System.IO.File]::ReadAllLines($outFile, [System.Text.Encoding]::UTF8) | Select-Object -Skip 1 | Where-Object { $_ })
    $devices = @($lines | ForEach-Object { ($_ -split '  ')[1] })
    $expected = @($Mons | ForEach-Object { $_.Device })
    $same = ($devices.Count -eq $expected.Count) -and (-not (Compare-Object $devices $expected))
    $order = ((@($lines | ForEach-Object { ($_ -split '  ')[0] }) -join ',') -eq (@($Mons | ForEach-Object { $_.Number }) -join ','))
    Test-Check 'WP-INSPECT' 'window-placement/8.1' 'furler-inspect --monitors が、接続しているモニターを、番号の昇順に一覧にする' "終了コード 0、モニター $($Mons.Count) 台の番号とデバイス名が一致" "終了コード $($p.ExitCode)、$($lines.Count) 行" (($p.ExitCode -eq 0) -and $same -and $order)
  } else {
    Add-Check 'WP-INSPECT' 'window-placement/8.1' 'furler-inspect --monitors が、モニターを一覧にする' 'dist\bin\test\furler-inspect.exe がある' 'ない（build_run.ps1 -Step TestTools で作る）' 'MANUAL'
  }

  # ---- l: タイトルバー（4.7。 title_bar = true でも、width と height は内容の大きさ。 タイトルバーは、その外側に加わる） ----
  $tbClient = @(); $tbMon = $null
  foreach ($title in 'false', 'true') {
    Use-CaseConfig "[ui.window]`ntitle_bar = $title`n[ui.window.placement]`nwidth = 800`nheight = 400"
    $lm = Show-AndMeasure "l_title_$title"
    if ($title -eq 'true') { $tbMon = $lm.Mon }
    $tbClient += Measure-Client
    Hide-Furler
  }
  $tn = $tbClient[0]; $tt = $tbClient[1]
  $expTbW = if ($tbMon) { [Math]::Min((ConvertTo-Px 800 $tt.Dpi), $tbMon.WRight - $tbMon.WLeft) } else { 0 }
  $tbTarget = ConvertTo-Px 400 $tt.Dpi; $tbSlack = ConvertTo-Px 60 $tt.Dpi
  $capN = $tn.WH - $tn.CH; $capT = $tt.WH - $tt.CH
  $okTb = ($tbMon -ne $null) -and
    ([Math]::Abs($tn.CW - $expTbW) -le 1) -and ([Math]::Abs($tt.CW - $expTbW) -le 1) -and
    ($tn.CH -le $tbTarget) -and ($tn.CH -gt ($tbTarget - $tbSlack)) -and ($tt.CH -eq $tn.CH) -and
    ($capT -ge ($capN + (ConvertTo-Px 20 $tt.Dpi)))
  Test-Check 'WP-TITLEBAR' 'window-placement/4.7' 'タイトルバーを表示する設定でも、width と height は内容の大きさ（タイトルバーは外側に加わる）' "内容の幅 $expTbW、内容の高さが title_bar = false と同じ（$tbTarget 以下、$($tbTarget - $tbSlack) 超）、全体がタイトルバーの分だけ高い" "なし: 内容 $($tn.CW)x$($tn.CH)、全体 $($tn.WW)x$($tn.WH) / あり: 内容 $($tt.CW)x$($tt.CH)、全体 $($tt.WW)x$($tt.WH)" $okTb

  # ---- m: 位置の保存（5.5。 保存した位置が left と top より優先する。 大きさは保存しない） ----
  foreach ($f in 'window_pos.toml', 'window_pos.toml.bad') { Remove-LocalItem $f }
  $posFile = Join-Path $script:LocalDir 'window_pos.toml'
  $remember = "[ui.window]`nremember_position = true`n[ui.window.placement]`nwidth = 900`nleft = 40`ntop = 30"
  Use-CaseConfig $remember
  $m0 = Show-AndMeasure 'm_before_move'
  # 外周の余白（左上の隅の内側 5 画素。 ウィンドウの移動の領域）をドラッグする。
  $grab = Get-ClientScreenPoint 5 5
  Invoke-ScreenDrag $grab.X $grab.Y ($grab.X + 120) ($grab.Y + 90)
  $m1 = Measure-Furler 'm_moved'
  $mdx = $m1.Left - $m0.Left; $mdy = $m1.Top - $m0.Top
  if (([Math]::Abs($mdx - 120) -le 3) -and ([Math]::Abs($mdy - 90) -le 3)) {
    Hide-Furler
    $m2 = Show-AndMeasure 'm_reopened'
    $okRem = ([Math]::Abs($m2.Left - $m1.Left) -le 3) -and ([Math]::Abs($m2.Top - $m1.Top) -le 3) -and (Test-Path -LiteralPath $posFile)
    Test-Check 'WP-REMEMBER' 'window-placement/5.5' '位置の保存が有効なとき、移動した位置が、次の表示で、left と top より優先する' "位置 $($m1.Left),$($m1.Top)（±3。 left、top の位置 $($m0.Left),$($m0.Top) ではない）、window_pos.toml がある" "位置 $($m2.Left),$($m2.Top)、window_pos.toml $(if (Test-Path -LiteralPath $posFile) { 'あり' } else { 'なし' })" $okRem

    # 大きさは保存しない: 幅を変えて再読み込みし、表示し直すと、位置は保たれ、幅は新しい設定になる。
    Write-CaseConfig ($remember -replace 'width = 900', 'width = 700')
    Invoke-Reload
    Hide-Furler
    $m3 = Show-AndMeasure 'm_width700'
    $expW700 = if ($m3.Mon) { [Math]::Min((ConvertTo-Px 700 $m3.Dpi), $m3.Mon.WRight - $m3.Mon.WLeft) } else { 0 }
    $okSize = ($m3.Width -eq $expW700) -and ([Math]::Abs($m3.Left - $m2.Left) -le 3) -and ([Math]::Abs($m3.Top - $m2.Top) -le 3)
    Test-Check 'WP-REMEMBER-SIZE' 'window-placement/5.5' '位置の保存が有効でも、大きさは保存せず、width と height から求める' "幅 $expW700、位置 $($m2.Left),$($m2.Top)（±3）" "幅 $($m3.Width)、位置 $($m3.Left),$($m3.Top)" $okSize

    # 無効に戻すと、left と top の位置に表示する。
    Write-CaseConfig ($remember -replace 'remember_position = true', 'remember_position = false')
    Invoke-Reload
    Hide-Furler
    $m4 = Show-AndMeasure 'm_off'
    Test-Check 'WP-REMEMBER-OFF' 'window-placement/5.5' '位置の保存を無効に戻して再読み込みすると、left と top の位置に表示する' "位置 $($m0.Left),$($m0.Top)（±3）" "位置 $($m4.Left),$($m4.Top)" (([Math]::Abs($m4.Left - $m0.Left) -le 3) -and ([Math]::Abs($m4.Top - $m0.Top) -le 3))
    Hide-Furler
  } else {
    $why = "前提を作れず、確かめていない（ドラッグの移動量 $mdx,$mdy。 期待 120,90）"
    Add-Check 'WP-REMEMBER' 'window-placement/5.5' '位置の保存が有効なとき、移動した位置が、次の表示で、left と top より優先する' '移動した位置で表示' $why 'MANUAL'
    Add-Check 'WP-REMEMBER-SIZE' 'window-placement/5.5' '位置の保存が有効でも、大きさは保存しない' '幅は設定の値' $why 'MANUAL'
    Add-Check 'WP-REMEMBER-OFF' 'window-placement/5.5' '位置の保存を無効に戻すと、left と top の位置に表示する' 'left、top の位置' $why 'MANUAL'
  }

  # ---- 手作業の項目 ----
  Add-Check 'WP-DPI' 'window-placement/1.6' 'DPI の異なるモニターで、画素の値が、そのモニターの DPI 倍になる' '手作業' 'DPI の異なるモニターが 2 台ある機材で、WP-NUMBER の結果を見る（幅は DPI 倍で判定済み）' 'MANUAL'
} finally {
  Set-Content -LiteralPath (Join-Path $script:Out 'rects.csv') -Encoding UTF8 -Value (@('name,left,top,width,height,dpi,monitor_number') + $script:Rects)
  Complete-UiVerify -Summary (@("monitors_enum: $(($Mons | ForEach-Object { "$($_.Number)=$($_.Device) primary=$($_.Primary) work=$($_.WLeft),$($_.WTop) $($_.WRight - $_.WLeft)x$($_.WBottom - $_.WTop)" }) -join '; ')"))
}
