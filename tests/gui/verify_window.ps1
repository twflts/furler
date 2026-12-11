<#
.SYNOPSIS
  ウィンドウの表示の位置、ドラッグでの移動、位置の保存、タイトルバーの実機の確認を、自動で行う（ui の要件 1.3、10）。
  手順と期待は tests\gui\README.md の「ウィンドウの位置とタイトルバー」。

.DESCRIPTION
  試験データ（%TEMP%\furler-v2\ui\kinds）と設定（tests\gui\configs\config_wn_{a,b,c,d}.toml）で Furler を操作し、
  ウィンドウの矩形、ウィンドウのスタイル、ファイルで判定する。 マウスでドラッグと閉じるボタンのクリックを行う。 Enter は送らない。
  ダークのタイトルバーは、撮影（title_light.png、title_dark.png）を見て判定する。

  Windows の設定は変えない。 Furler の設定、インデックスの保存、位置の保存（window_pos.toml）は、退避して、終わりに戻す。
  実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 1 分半）は、マウスとキーボードに触れない。
  結果は dist\verify\window\<日時>[_<Label>]\ に出る。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 不具合があれば、画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  操作の後、判定までに待つ時間（ミリ秒）。 既定 800。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(100, 10000)][int]$SettleMs = 800
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class FurlerMonitor {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct MONITORINFO { public int cbSize; public RECT rcMonitor; public RECT rcWork; public int dwFlags; }
    [DllImport("user32.dll")] public static extern IntPtr MonitorFromWindow(IntPtr h, int flags);
    [DllImport("user32.dll")] public static extern bool GetMonitorInfo(IntPtr m, ref MONITORINFO info);
    [DllImport("user32.dll", EntryPoint = "GetWindowLongW")] public static extern int GetWindowLong(IntPtr h, int index);
}
'@

$Req = 'ui'
$Tolerance = 3

function Get-Rect {
  $r = New-Object FurlerUi+RECT
  [void][FurlerUi]::GetWindowRect((Get-FurlerWindow), [ref]$r)
  return New-Object PSObject -Property @{ X = $r.Left; Y = $r.Top; W = $r.Right - $r.Left; H = $r.Bottom - $r.Top }
}

function Get-ClientSizeText {
  $r = New-Object FurlerUi+RECT
  [void][FurlerUi]::GetClientRect((Get-FurlerWindow), [ref]$r)
  return "$($r.Right)x$($r.Bottom)"
}

# クライアント領域の左上の、画面上の位置。
function Get-ClientOrigin {
  $p = New-Object FurlerUi+POINT
  $p.X = 0
  $p.Y = 0
  [void][FurlerUi]::ClientToScreen((Get-FurlerWindow), [ref]$p)
  return $p
}

function Get-Scaled([int]$Pixels) { return [int]($Pixels * [FurlerUi]::GetDpiForWindow((Get-FurlerWindow)) / 96) }

# 呼び出す前に前面だったウィンドウのモニターの作業領域で、水平方向の中央、上端から 20% の位置（要件 1.3）。 Size は、枠を含む大きさ。
function Get-DefaultPosition([IntPtr]$Foreground, $Size) {
  $info = New-Object FurlerMonitor+MONITORINFO
  $info.cbSize = [System.Runtime.InteropServices.Marshal]::SizeOf($info)
  [void][FurlerMonitor]::GetMonitorInfo([FurlerMonitor]::MonitorFromWindow($Foreground, 2), [ref]$info)
  $w = $info.rcWork.Right - $info.rcWork.Left
  $h = $info.rcWork.Bottom - $info.rcWork.Top
  return New-Object PSObject -Property @{ X = $info.rcWork.Left + [int][Math]::Floor(($w - $Size.W) / 2); Y = $info.rcWork.Top + [int][Math]::Floor($h * 0.2) }
}

# ウィンドウを閉じて開き直し、開く前に前面だったウィンドウを返す。
function Reopen-Furler {
  Show-Furler
  Hide-Furler
  Hide-Furler
  if (Test-FurlerVisible) { throw 'ウィンドウを閉じられない' }
  Start-Sleep -Milliseconds 300
  $fg = [FurlerUi]::GetForegroundWindow()
  Show-Furler
  Start-Sleep -Milliseconds $SettleMs
  return $fg
}

function Test-Position([string]$Id, [string]$ReqId, [string]$What, $Want) {
  $r = Get-Rect
  $ok = ([Math]::Abs($r.X - $Want.X) -le $Tolerance) -and ([Math]::Abs($r.Y - $Want.Y) -le $Tolerance)
  Test-Check $Id $ReqId $What "位置 $($Want.X),$($Want.Y)（±$Tolerance）" "位置 $($r.X),$($r.Y)" $ok
}

# 画面上の点を押したまま、(Dx, Dy) だけ動かして離す。
function Invoke-Drag([int]$X, [int]$Y, [int]$Dx, [int]$Dy) {
  [FurlerUi]::MoveTo($X, $Y)
  Start-Sleep -Milliseconds 150
  [FurlerUi]::MouseDown($X, $Y)
  Start-Sleep -Milliseconds 150
  foreach ($i in 1..8) {
    [FurlerUi]::MoveTo([int]($X + $Dx * $i / 8), [int]($Y + $Dy * $i / 8))
    Start-Sleep -Milliseconds 40
  }
  [FurlerUi]::MouseUp()
  Start-Sleep -Milliseconds 600
}

# 外周の余白（要件 10.2 の、移動できる場所）を、ドラッグする。
function Move-ByMargin([int]$Dx, [int]$Dy) {
  $o = Get-ClientOrigin
  $m = Get-Scaled 5
  Invoke-Drag ($o.X + $m) ($o.Y + $m) $Dx $Dy
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'window' -Label $Label -SettleMs $SettleMs -LocalPatterns @('idx_*.snap', 'window_pos.toml*')
try {
  foreach ($n in 'window_pos.toml', 'window_pos.toml.bad') { Remove-LocalItem $n }
  $posFile = Join-Path $script:LocalDir 'window_pos.toml'

  Save-Step 'default'
  Restart-Furler 'config_wn_a.toml' 2500
  $fg = Reopen-Furler
  $origin = Get-Rect
  $client = Get-ClientSizeText
  Test-Position 'WN-POS' "$Req/1.3" '呼び出し元のモニターの作業領域の、中央、上から 20% に表示する' (Get-DefaultPosition $fg $origin)
  $ex = [FurlerMonitor]::GetWindowLong((Get-FurlerWindow), -20)
  Add-Check 'WN-TASKBAR' "$Req/1.5" 'タスクバーと Alt+Tab に表示しない' '目で確かめる' "ツール ウィンドウの指定: $((($ex -band 0x80) -ne 0))" 'MANUAL'

  Save-Step 'drag'
  Move-ByMargin 160 120
  $moved = Get-Rect
  $dx = $moved.X - $origin.X
  $dy = $moved.Y - $origin.Y
  Test-Check 'WN-DRAG' "$Req/10.2" '余白のドラッグで、ウィンドウが移動する' '移動量 160,120（±3）' "移動量 $dx,$dy" (([Math]::Abs($dx - 160) -le 3) -and ([Math]::Abs($dy - 120) -le 3))
  Send-Text 'furler'
  Start-InputDrag
  Stop-InputDrag
  $after = Get-Rect
  Test-Check 'WN-INPUT-DRAG' "$Req/10.3" '入力欄の中のドラッグでは、移動しない' "位置 $($moved.X),$($moved.Y)" "位置 $($after.X),$($after.Y)" (($after.X -eq $moved.X) -and ($after.Y -eq $moved.Y))
  $edit = New-Object FurlerUi+RECT
  [void][FurlerUi]::GetWindowRect((Get-EditWindow), [ref]$edit)
  Invoke-Drag ($edit.Left + (Get-Scaled 60)) ($edit.Bottom + (Get-Scaled 30)) 100 40
  $after = Get-Rect
  Test-Check 'WN-LIST-DRAG' "$Req/10.3" '候補の一覧の中のドラッグでは、移動しない' "位置 $($moved.X),$($moved.Y)" "位置 $($after.X),$($after.Y)" (($after.X -eq $moved.X) -and ($after.Y -eq $moved.Y))
  [void](Reopen-Furler)
  Test-Position 'WN-NOSAVE' "$Req/10.4" '位置の保存が無効なら、開き直すと既定の位置に表示する' $origin
  Test-Check 'WN-NOSAVE-FILE' "$Req/10.4" '位置の保存が無効なら、位置を保存しない' 'window_pos.toml がない' $(if (Test-Path -LiteralPath $posFile) { 'ある' } else { 'ない' }) (-not (Test-Path -LiteralPath $posFile))

  Save-Step 'remember'
  Set-Case 'config_wn_b.toml'
  Invoke-Reload -WaitMs 1500
  [void](Reopen-Furler)
  Move-ByMargin 200 150
  $saved = Get-Rect
  Test-Check 'WN-SAVE-FILE' "$Req/10.5" '移動を終えると、位置を保存する' 'window_pos.toml がある' $(if (Test-Path -LiteralPath $posFile) { 'ある' } else { 'ない' }) (Test-Path -LiteralPath $posFile)
  [void](Reopen-Furler)
  Test-Position 'WN-SAVE' "$Req/10.6 $Req/10.13" '位置の保存が有効なら（再読み込みで反映）、保存した位置に表示する' $saved
  Restart-Furler 'config_wn_b.toml' 2500
  [void](Reopen-Furler)
  Test-Position 'WN-SAVE-RESTART' "$Req/10.6" '起動し直しても、保存した位置に表示する' $saved
  Set-Case 'config_wn_a.toml'
  Invoke-Reload -WaitMs 1500
  [void](Reopen-Furler)
  Test-Position 'WN-SAVE-OFF' "$Req/10.4 $Req/10.13" '保存を無効に戻すと、既定の位置に表示する' $origin

  Save-Step 'grow'
  # 下端の近くへ動かしてから、行を増やす（正規表現のモードで不正な検索語を入れ、エラーの行を出す。 ui/10.7）。
  [void](Reopen-Furler)
  $info = New-Object FurlerMonitor+MONITORINFO
  $info.cbSize = [System.Runtime.InteropServices.Marshal]::SizeOf($info)
  [void][FurlerMonitor]::GetMonitorInfo([FurlerMonitor]::MonitorFromWindow((Get-FurlerWindow), 2), [ref]$info)
  $workBottom = $info.rcWork.Bottom
  $r = Get-Rect
  Move-ByMargin 0 ($workBottom - 4 - ($r.Y + $r.H))
  $low = Get-Rect
  Send-Key $VK.F2
  Send-Key $VK.F2
  Send-Text '('
  $grown = Get-Rect
  $what = '下端の近くで行が増えると、作業領域の内に収まるように上へ動く'
  $expect = "下端が $workBottom 以下"
  $actual = "下端 $($low.Y + $low.H) → $($grown.Y + $grown.H)、高さ $($low.H) → $($grown.H)"
  if ((($low.Y + $low.H) -le $workBottom) -and ($grown.H -gt $low.H)) {
    Test-Check 'WN-GROW' "$Req/10.7" $what $expect $actual (($grown.Y + $grown.H) -le $workBottom)
  } else {
    Add-Check 'WN-GROW' "$Req/10.7" $what $expect "前提を作れず、確かめていない（$actual）" 'MANUAL'
  }
  Hide-Furler
  Hide-Furler

  Save-Step 'title'
  Set-Case 'config_wn_c.toml'
  Invoke-Reload -WaitMs 1500
  $fg = Reopen-Furler
  $style = [FurlerMonitor]::GetWindowLong((Get-FurlerWindow), -16)
  # WS_CAPTION 0x00C00000、WS_SYSMENU 0x00080000、WS_MINIMIZEBOX 0x00020000、WS_MAXIMIZEBOX 0x00010000
  $ok = (($style -band 0x00C00000) -eq 0x00C00000) -and (($style -band 0x00080000) -ne 0) -and (($style -band 0x00030000) -eq 0)
  Test-Check 'WN-TITLE' "$Req/10.10 $Req/10.13" 'タイトルバーと閉じるボタンがあり、最小化と最大化のボタンがない（title_light.png）' 'キャプションとシステム メニューだけ' ('スタイル 0x{0:X8}' -f $style) $ok
  Save-Shot 'title_light' 'furler'
  $size = Get-ClientSizeText
  Test-Check 'WN-TITLE-CLIENT' "$Req/10.11" 'タイトルバーを表示しても、内容の大きさは変わらない' $client $size ($size -ceq $client)
  $titled = Get-Rect
  Test-Position 'WN-TITLE-POS' "$Req/10.11" 'タイトルバーを含む大きさで、中央、上から 20% に置く' (Get-DefaultPosition $fg $titled)
  $r = Get-Rect
  $o = Get-ClientOrigin
  $c = New-Object FurlerUi+RECT
  [void][FurlerUi]::GetClientRect((Get-FurlerWindow), [ref]$c)
  $caption = $o.Y - $r.Y
  [FurlerUi]::Click([int]($o.X + $c.Right - $caption / 2), [int]($r.Y + $caption / 2))
  [void](Wait-Until { -not (Test-FurlerVisible) } 3000)
  $alive = @(Get-Process -Name 'furler' -ErrorAction SilentlyContinue).Count
  Test-Check 'WN-CLOSE' "$Req/10.12" '閉じるボタンで、ウィンドウが閉じ、終了しない' '非表示、1 プロセス' "表示: $(Test-FurlerVisible)、$alive プロセス" ((-not (Test-FurlerVisible)) -and ($alive -eq 1))
  Move-CursorAway

  Save-Step 'title-dark'
  Set-Case 'config_wn_d.toml'
  Show-Furler
  Invoke-Reload -WaitMs 1500
  [void](Reopen-Furler)
  Save-Shot 'title_dark' 'furler'
  Add-Check 'WN-TITLE-DARK' "$Req/10.15" 'ダークのテーマでは、タイトルバーがダークの配色になる' '撮影を見て判定' 'title_dark.png と title_light.png' 'MANUAL'
  Add-Check 'WN-DPI' "$Req/10.14" 'DPI の異なるモニターへ移動すると、大きさを求め直す' '手作業' '複数のモニターが要る' 'MANUAL'
  Hide-Furler
} catch {
  Save-Abort $_
  throw
} finally {
  Complete-UiVerify
}
Write-Info '次に、python3 scripts\check_gui_evidence.py で、判定を集計する（出力先は、上の「記録:」の行）。'
