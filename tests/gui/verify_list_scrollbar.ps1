<#
.SYNOPSIS
  候補の一覧のスクロールバー（仕様 list-scrollbar）の実機の確認。 Furler の操作、子ウィンドウの測定、マウスの操作、撮影を自動で行う。

.DESCRIPTION
  Windows の設定（テーマ、表示倍率、ハイ コントラスト）は変えない。 このスクリプトが行うのは、Furler の設定ファイルの差し替え、
  Furler の起動と表示、キー入力（Down、Up、Ctrl+Tab、Ctrl+Shift+C、Esc、F5）、マウスの操作（バーのクリック、ドラッグ、ホイール）、
  撮影、ウィンドウと子ウィンドウ（classic のバー）の測定、後始末だけである。 Enter（実行）は送らない。
  共通の処理（退避と復元、表示、撮影、記録）は tests\gui\verify_ui_lib.ps1 にある。

  ケース（設定は、tests\gui\configs\config_wp_base.toml の末尾に、ケースの本文を足したもの）:
    a  既定（scrollbar を書かない）。 rows = 1。 classic のバーの子ウィンドウがない
    b  classic、scrollbar = true、rows = 1。 検索語 a（結果が 2 件以上）でバーが出る。 検索語 furler_runapp（1 件）で隠れる。
       External Launcher の方法の一覧（C-Tab。 方法は 3 つ）で、バーが出る
    c  classic、scrollbar = true で、Down を押すと、バーの位置が進む。 F5 で scrollbar = false に戻すと、子ウィンドウが消える
    f  classic、rows = 3、結果 12 件（furler_ui_app）。 矢印、空き部分、つまみのドラッグ、ホイール（一覧の上とバーの上）で動かす。
       終わりに、ウィンドウが動かず、フォーカスが入力欄にあり、検索語と選択中の候補が変わらない
    d  modern、scrollbar = true、rows = 1。 子ウィンドウがない。 検索語 a と、方法の一覧で撮影する
    e  modern、scrollbar = false、rows = 1。 検索語 a と、方法の一覧で撮影する（d との差で、つまみの描画を判定する）
    h  modern、rows = 3、結果 12 件。 バーの位置は、バーなしとの画像の差で求める。 つまみのドラッグ、空き部分、ホイール（一覧の上と
       バーの上）で動かし、一覧の行の領域の画像が変わることで、動いたと判定する。 終わりに、f と同じ項目を確かめる

  見た目（LS-LOOK）は手作業。 撮影を見て、classic のダークでの見え方も確かめる。

  出力先: dist\verify\list_scrollbar\<日時>[_<Label>]\ に、PNG、checks.csv、image_checks.csv、shots.csv、summary.txt、furler_log.txt。
  判定は scripts\check_gui_evidence.py。 実行中（約 2 分）は、マウスとキーボードに触れない。 クリップボードは、上書きされる。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 初回の実行で不具合があれば、画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  表示や再読み込みの後、撮影までに待つ時間（ミリ秒）。 既定 800。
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

# 注意: ここでは、verify_ui_lib.ps1 の FurlerUi の型（RECT など）を参照しない（別の Add-Type の型は、参照できない）。
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
using System.Drawing;
using System.Runtime.InteropServices;

public static class LsBar {
  [DllImport("user32.dll")] public static extern int GetScrollPos(IntPtr h, int bar);

  [StructLayout(LayoutKind.Sequential)]
  public struct SCROLLINFO { public uint cbSize; public uint fMask; public int nMin; public int nMax; public uint nPage; public int nPos; public int nTrackPos; }
  [DllImport("user32.dll")] static extern bool GetScrollInfo(IntPtr h, int bar, ref SCROLLINFO si);

  // 標準のバーの範囲、ページ、位置 {最小, 最大, ページ, 位置}。 得られなければ null。 2 は SB_CTL、7 は SIF_RANGE | SIF_PAGE | SIF_POS。
  public static int[] Info(IntPtr h) {
    SCROLLINFO si = new SCROLLINFO();
    si.cbSize = (uint)Marshal.SizeOf(typeof(SCROLLINFO));
    si.fMask = 7;
    if (!GetScrollInfo(h, 2, ref si)) { return null; }
    return new int[] { si.nMin, si.nMax, (int)si.nPage, si.nPos };
  }

  [StructLayout(LayoutKind.Sequential)]
  public struct GTI {
    public uint cbSize; public uint flags;
    public IntPtr active, focus, capture, menuOwner, moveSize, caret;
    public int left, top, right, bottom;
  }
  [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref GTI info);

  // キーボードのフォーカスを持つウィンドウ（前面のスレッドのもの）。 得られなければ Zero。
  public static IntPtr FocusWindow() {
    GTI i = new GTI();
    i.cbSize = (uint)Marshal.SizeOf(typeof(GTI));
    return GetGUIThreadInfo(0, ref i) ? i.focus : IntPtr.Zero;
  }

  // 範囲（left, top, right, bottom。 右と下は含まない）の中で、2 つの画像の差（RGB の差の和）が thr を超える画素について
  // {数, 最小の x, 最小の y, 最大の x, 最大の y}。 なければ数が 0。
  public static int[] Diff(Bitmap a, Bitmap b, int left, int top, int right, int bottom, int thr) {
    int n = 0, minX = int.MaxValue, minY = int.MaxValue, maxX = -1, maxY = -1;
    right = Math.Min(right, Math.Min(a.Width, b.Width));
    bottom = Math.Min(bottom, Math.Min(a.Height, b.Height));
    for (int y = Math.Max(0, top); y < bottom; y++) {
      for (int x = Math.Max(0, left); x < right; x++) {
        Color p = a.GetPixel(x, y), q = b.GetPixel(x, y);
        if (Math.Abs(p.R - q.R) + Math.Abs(p.G - q.G) + Math.Abs(p.B - q.B) > thr) {
          n++;
          if (x < minX) { minX = x; }
          if (x > maxX) { maxX = x; }
          if (y < minY) { minY = y; }
          if (y > maxY) { maxY = y; }
        }
      }
    }
    return new int[] { n, minX, minY, maxX, maxY };
  }
}
'@

$BaseConfig = Join-Path $PSScriptRoot 'configs\config_wp_base.toml'
if (-not (Test-Path -LiteralPath $BaseConfig)) { throw "設定がない: $BaseConfig" }
$BaseText = [System.IO.File]::ReadAllText($BaseConfig, [System.Text.Encoding]::UTF8)
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

# External Launcher の方法を 3 つにする設定（exe に、open と、外部アプリケーション 2 つ。 C-Tab で、方法の一覧が 3 行になる）。
# 実行（Enter）はしないため、アプリケーションは起動しない。
$Ext = "[[launch.apps]]`nname = `"Notepad`"`nexe = 'notepad.exe'`nargs = [`"{path}`"]`n" +
  "[[launch.apps]]`nname = `"Calc`"`nexe = 'calc.exe'`nargs = [`"{path}`"]`n" +
  "[[launch.extensions]]`next = `"exe`"`nmethods = [`"open`", `"Notepad`", `"Calc`"]`n"

# External Launcher の方法の設定（$Ext）は、すべてのケースに入れる（起動時の設定にも入るように）。
function Write-CaseConfig([string]$Body) {
  [System.IO.File]::WriteAllText($script:ConfigFile, $BaseText + "`n" + $Body + "`n" + $Ext, $Utf8NoBom)
}

# 設定を Furler に読ませる。 最初は起動、以降は表示して F5。
function Use-CaseConfig([string]$Body) {
  Write-CaseConfig $Body
  if (-not $script:Started) { Start-Furler } else { Invoke-Reload }
}

# classic のバー（SCROLLBAR 子ウィンドウ）。 なければ [IntPtr]::Zero。
function Get-ScrollChild { [FurlerUi]::FindChild((Get-FurlerWindow), 'SCROLLBAR') }

function Test-ScrollChildShown {
  $c = Get-ScrollChild
  return ($c -ne [IntPtr]::Zero) -and [FurlerUi]::IsWindowVisible($c)
}

# 進行を progress.log に 1 行ずつ残す（PowerShell が終了しても、どこまで進んだかが残る）。
function Add-Progress([string]$Text) {
  Write-Info $Text
  Add-Content -LiteralPath (Join-Path $script:Out 'progress.log') -Value ("{0} {1}" -f (Get-Date -Format 'HH:mm:ss.fff'), $Text) -Encoding UTF8
}

function Get-Dpi { return [int][FurlerUi]::GetDpiForWindow((Get-FurlerWindow)) }

# 96 DPI の画素を、Furler のウィンドウの DPI の画素にする。
function Get-Px([double]$Pixels) { return [int][Math]::Round($Pixels * (Get-Dpi) / 96) }

function Get-WinRect {
  $r = New-Object FurlerUi+RECT
  [void][FurlerUi]::GetWindowRect((Get-FurlerWindow), [ref]$r)
  return $r
}

function Test-SameRect($A, $B) {
  return ($A.Left -eq $B.Left) -and ($A.Top -eq $B.Top) -and ($A.Right -eq $B.Right) -and ($A.Bottom -eq $B.Bottom)
}

# classic のバーの位置（GetScrollPos）。 子ウィンドウがなければ -1。
function Get-ListPos {
  $c = Get-ScrollChild
  if ($c -eq [IntPtr]::Zero) { return -1 }
  return [LsBar]::GetScrollPos($c, 2)
}

# classic のバーの矩形（画面）、矢印ボタンの長さ、つまみの上端と下端（画面）。 つまみは、範囲、ページ、位置から求める
# （GetScrollBarInfo は使わない。 使った実行で、PowerShell が終了した）。 矢印ボタンの長さは、バーの幅と同じとみなす。
# つまみの最小の長さは、バーの幅の半分とみなす。 求めた位置は、クリックとドラッグの開始の位置にだけ使い、判定には使わない。
function Get-ClassicBar {
  $h = Get-ScrollChild
  $r = New-Object FurlerUi+RECT
  [void][FurlerUi]::GetWindowRect($h, [ref]$r)
  $w = $r.Right - $r.Left; $len = $r.Bottom - $r.Top
  $btn = $w; $tTop = $r.Top + $btn; $tBot = $tTop + $w
  $i = [LsBar]::Info($h)
  if ($i) {
    $range = [Math]::Max(1, $i[1] - $i[0] + 1); $page = $i[2]; $track = $len - 2 * $btn
    $thumb = [Math]::Max([int]($w / 2), [int][Math]::Floor($track * $page / $range))
    $span = [Math]::Max(1, $range - $page)
    $tTop = $r.Top + $btn + [int][Math]::Floor(($track - $thumb) * $i[3] / $span)
    $tBot = $tTop + $thumb
  }
  return [pscustomobject]@{ Left = $r.Left; Right = $r.Right; Top = $r.Top; Bottom = $r.Bottom; Btn = $btn; ThumbTop = $tTop; ThumbBottom = $tBot; Source = $(if ($i) { 'estimate' } else { 'none' }) }
}

# Furler のウィンドウを、カーソルを離して撮り、Bitmap で返す（比較用。 PNG には残さない）。 呼び出し側が Dispose する。
function Get-WindowBitmap {
  Move-CursorAway
  Start-Sleep -Milliseconds 300
  $r = Get-WinRect
  $w = $r.Right - $r.Left; $h = $r.Bottom - $r.Top
  $bmp = New-Object System.Drawing.Bitmap($w, $h)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  try {
    $g.CopyFromScreen($r.Left, $r.Top, 0, 0, (New-Object System.Drawing.Size($w, $h)))
  } finally {
    $g.Dispose()
  }
  return $bmp
}

# 操作の後の、共通の確認（要件 3.4 から 3.6）: ウィンドウが動かない、フォーカスが入力欄、検索語と選択中の候補が変わらない。
function Test-Stable([string]$Id, [string]$Req, $RectBefore, [string]$Query, $SelBefore) {
  $rectAfter = Get-WinRect
  $moved = -not (Test-SameRect $RectBefore $rectAfter)
  $focusOk = ([LsBar]::FocusWindow() -eq (Get-EditWindow))
  $queryOk = ((Get-Query) -ceq $Query)
  $selNote = '省略（修飾キーが効かない）'; $selOk = $true
  if ($focusOk -and (Test-ModifierWorks)) {
    $selAfter = Get-SelectedPathViaClipboard
    $selOk = ($selAfter -ne '') -and ($selAfter -eq $SelBefore)
    $selNote = "候補 $(if ($selOk) { '同じ' } else { '変わった' })"
  } elseif (-not $focusOk) {
    $selNote = '省略（フォーカスが入力欄にない）'; $selOk = $false
  }
  Test-Check $Id $Req 'バーを操作しても、ウィンドウが動かず、フォーカスが入力欄にあり、検索語と選択中の候補が変わらない' 'ウィンドウは同じ位置、フォーカスは入力欄、検索語と候補は同じ' "移動 $(if ($moved) { 'した' } else { 'しない' })、フォーカス $(if ($focusOk) { '入力欄' } else { '入力欄でない' })、検索語 $(if ($queryOk) { '同じ' } else { '違う' })、$selNote" ((-not $moved) -and $focusOk -and $queryOk -and $selOk)
}

# 一覧の行の領域（バーの左。 上端 Top から下端 Bottom、右端 Right）の画像が、2 つの撮影で変わった画素の数。
function Get-RowsChange($A, $B, [int]$Top, [int]$Bottom, [int]$Right) {
  $d = [LsBar]::Diff($A, $B, 0, $Top, $Right, $Bottom, 30)
  return [int]$d[0]
}

# External Launcher の方法の一覧に入る（C-Tab）。 入れなければ $false（修飾キーが効かないとき）。
function Enter-MethodList {
  if (-not (Test-ModifierWorks)) { return $false }
  Send-Chord $VK.Tab @($VK.Ctrl)
  Start-Sleep -Milliseconds 500
  return $true
}

# 方法の一覧から、通常の一覧へ戻る（Esc）。 ウィンドウが閉じたときは、開き直す。
function Exit-MethodList {
  Send-Key $VK.Escape
  Start-Sleep -Milliseconds 300
  if (-not (Test-FurlerFront)) { Show-Furler }
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'list_scrollbar' -Label $Label -SettleMs $SettleMs
$script:Bitmaps = New-Object System.Collections.Generic.List[System.Drawing.Bitmap]
try {
  Add-Progress '[a] 既定'
  # ---- a: 既定（バーなし） ----
  Use-CaseConfig ("[ui]`nstyle = `"classic`"`n[ui.list]`nrows = 1`n")
  # 修飾キー（Ctrl）の送信が効く方法を決める（C-Tab、選択中の候補の読み取りに使う）。 効かなければ、それらの項目は MANUAL。
  $modOk = Find-ModifierMethod
  Clear-Query
  Send-Text 'a'
  Save-Shot 'a_default' 'furler'
  Test-Check 'LS-OFF' 'list-scrollbar/1.2' 'scrollbar を書かないとき、バーを表示しない（子ウィンドウもない）' '子ウィンドウなし' "子ウィンドウ $(if ((Get-ScrollChild) -eq [IntPtr]::Zero) { 'なし' } else { 'あり' })" ((Get-ScrollChild) -eq [IntPtr]::Zero)

  Add-Progress '[b] classic'
  # ---- b: classic、scrollbar = true ----
  Use-CaseConfig ("[ui]`nstyle = `"classic`"`n[ui.list]`nrows = 1`nscrollbar = true`n")
  Clear-Query
  Send-Text 'a'
  Save-Shot 'b_classic_many' 'furler'
  $shown = Test-ScrollChildShown
  $detail = 'なし'
  $atRight = $false
  if ($shown) {
    $wr = Get-WinRect
    $br = New-Object FurlerUi+RECT
    [void][FurlerUi]::GetWindowRect((Get-ScrollChild), [ref]$br)
    $atRight = ($br.Right -le $wr.Right) -and (($wr.Right - $br.Right) -le (Get-Px 40)) -and (($br.Right - $br.Left) -gt 0)
    $detail = "幅 $($br.Right - $br.Left)、右端との差 $($wr.Right - $br.Right)"
  }
  Test-Check 'LS-CLASSIC-SHOWN' 'list-scrollbar/2.1' 'classic: 結果が行数（1）を超えるとき、標準のバーが一覧の右端に出る' '子ウィンドウが表示され、ウィンドウの右端の近くにある' $detail ($shown -and $atRight)
  Clear-Query
  Send-Text 'furler_runapp'
  Save-Shot 'b_classic_one' 'furler'
  Test-Check 'LS-CLASSIC-HIDDEN' 'list-scrollbar/2.2' 'classic: 結果が行数以下（1 件）のとき、バーを隠す' '子ウィンドウが非表示' "表示 $(Test-ScrollChildShown)" (-not (Test-ScrollChildShown))

  # External Launcher の方法の一覧（要件 3.7）。 方法は 3 つ、rows = 1 なので、バーが出る。
  if (Enter-MethodList) {
    Save-Shot 'b_classic_method' 'furler'
    $extShown = Test-ScrollChildShown
    $extInfo = if ($extShown) { [LsBar]::Info((Get-ScrollChild)) } else { $null }
    $extNote = if ($extInfo) { "表示、範囲 $($extInfo[0])〜$($extInfo[1])、ページ $($extInfo[2])" } else { "表示 $extShown" }
    Test-Check 'LS-EXTERNAL-CLASSIC' 'list-scrollbar/3.7' 'classic: External Launcher の方法の一覧（3 つ。 rows = 1）に、バーが出る' '子ウィンドウが表示され、範囲が 0〜2' $extNote ($extShown -and $extInfo -and ($extInfo[1] -eq 2))
    Exit-MethodList
  } else {
    Add-Check 'LS-EXTERNAL-CLASSIC' 'list-scrollbar/3.7' 'classic: External Launcher の方法の一覧に、バーが出る' 'C-Tab で方法の一覧に入る' '修飾キーの送信が効かず、確かめていない' 'MANUAL'
  }

  Add-Progress '[c] classic のキー'
  # ---- c: classic で、キーで動かすと、バーの位置が進む。 設定を戻すと、子ウィンドウが消える ----
  Clear-Query
  Send-Text 'a'
  $pos0 = Get-ListPos
  Send-Key $VK.Down
  Send-Key $VK.Down
  Start-Sleep -Milliseconds $script:SettleMs
  $pos1 = Get-ListPos
  Save-Shot 'c_classic_moved' 'furler'
  Test-Check 'LS-CLASSIC-POS' 'list-scrollbar/2.5' 'classic: キーで一覧が動くと、バーの位置が合う' '位置が増える（rows = 1 で Down を 2 回）' "前 $pos0、後 $pos1" (($pos0 -ge 0) -and ($pos1 -gt $pos0))
  Write-CaseConfig ("[ui]`nstyle = `"classic`"`n[ui.list]`nrows = 1`nscrollbar = false`n")
  Invoke-Reload
  Test-Check 'LS-RELOAD' 'list-scrollbar/1.4' '設定を false にして再読み込みすると、再起動せずに、バーが消える' '子ウィンドウなし' "子ウィンドウ $(if ((Get-ScrollChild) -eq [IntPtr]::Zero) { 'なし' } else { 'あり' })" ((Get-ScrollChild) -eq [IntPtr]::Zero)

  Add-Progress '[f] classic の操作'
  # ---- f: classic の操作（rows = 3、結果 12 件。 位置は 0〜9） ----
  Use-CaseConfig ("[ui]`nstyle = `"classic`"`n[ui.list]`nrows = 3`nscrollbar = true`n")
  Clear-Query
  Send-Text 'furler_ui_app'
  $query = 'furler_ui_app'
  $selBefore = if (Test-ModifierWorks) { Get-SelectedPathViaClipboard } else { '' }
  $rectBefore = Get-WinRect
  $ready = (Test-ScrollChildShown) -and ((Get-ListPos) -eq 0)
  Save-Shot 'f_classic_start' 'furler'
  $classicIds = @(
    @('LS-CLASSIC-ARROW', 'list-scrollbar/4.2', 'classic: 下の矢印のクリックで、一覧が 1 行動く'),
    @('LS-CLASSIC-TRACK', 'list-scrollbar/3.2', 'classic: つまみの下の空き部分のクリックで、一覧が表示の行数（3）の分だけ動く'),
    @('LS-CLASSIC-THUMB', 'list-scrollbar/3.1', 'classic: つまみのドラッグで、一覧が動く（下へ動かすと進み、上へ戻すと戻る）'),
    @('LS-CLASSIC-WHEEL-LIST', 'list-scrollbar/3.3', 'classic: 一覧の上のホイールで、一覧が動く'),
    @('LS-CLASSIC-WHEEL-BAR', 'list-scrollbar/3.3', 'classic: バーの上のホイールで、一覧が動く'),
    @('LS-CLASSIC-STABLE', 'list-scrollbar/3.4 3.5 3.6', 'バーを操作しても、ウィンドウが動かず、フォーカスが入力欄にあり、検索語と選択中の候補が変わらない')
  )
  if ($ready) {
    $bar = Get-ClassicBar
    $cx = [int](($bar.Left + $bar.Right) / 2)
    $info = "つまみ $($bar.Source)"

    # 下の矢印。
    Add-Progress "[f] バー $($bar.Left),$($bar.Top)〜$($bar.Right),$($bar.Bottom)、矢印 $($bar.Btn)、つまみ $($bar.ThumbTop)〜$($bar.ThumbBottom)、矢印をクリック"
    $p0 = Get-ListPos
    [FurlerUi]::MoveTo($cx, [int]($bar.Bottom - $bar.Btn / 2))
    Start-Sleep -Milliseconds 150
    [FurlerUi]::Click($cx, [int]($bar.Bottom - $bar.Btn / 2))
    Start-Sleep -Milliseconds 400
    $p1 = Get-ListPos
    Test-Check 'LS-CLASSIC-ARROW' 'list-scrollbar/4.2' $classicIds[0][2] '位置が 1 増える' "前 $p0、後 $p1（$info）" ($p1 -eq $p0 + 1)

    # つまみの下の空き部分。
    Add-Progress '[f] 空き部分をクリック'
    $bar = Get-ClassicBar
    $below = [int](($bar.ThumbBottom + $bar.Bottom - $bar.Btn) / 2)
    [FurlerUi]::MoveTo($cx, $below)
    Start-Sleep -Milliseconds 150
    [FurlerUi]::Click($cx, $below)
    Start-Sleep -Milliseconds 400
    $p2 = Get-ListPos
    Test-Check 'LS-CLASSIC-TRACK' 'list-scrollbar/3.2' $classicIds[1][2] "位置が 3 増える（$p1 → $($p1 + 3)）" "前 $p1、後 $p2（$info）" ($p2 -eq $p1 + 3)

    Add-Progress '[f] つまみをドラッグ'
    # つまみのドラッグ: 下へ動かすと進み、上端を越えて戻すと、戻る。
    $bar = Get-ClassicBar
    $track = ($bar.Bottom - $bar.Btn) - ($bar.Top + $bar.Btn)
    $mid = [int](($bar.ThumbTop + $bar.ThumbBottom) / 2)
    Invoke-ScreenDrag $cx $mid $cx ($mid + [int]($track * 0.3))
    $p3 = Get-ListPos
    $bar = Get-ClassicBar
    $mid2 = [int](($bar.ThumbTop + $bar.ThumbBottom) / 2)
    Invoke-ScreenDrag $cx $mid2 $cx ($bar.Top - (Get-Px 20))
    $p4 = Get-ListPos
    Test-Check 'LS-CLASSIC-THUMB' 'list-scrollbar/3.1' $classicIds[2][2] '下へ動かして位置が増え、上へ戻して位置が減る' "$p2 → $p3 → $p4（$info）" (($p3 -gt $p2) -and ($p4 -lt $p3))

    Add-Progress '[f] ホイール'
    # ホイール: 位置が、動かせる向きへ回す（既定は先頭にあるので、先へ送る向き。 手前へ回すと、位置が増える）。
    $bar = Get-ClassicBar
    $listX = $bar.Left - (Get-Px 60)
    $listY = [int](($bar.Top + $bar.Bottom) / 2)
    $w0 = Get-ListPos
    [FurlerUi]::MoveTo($listX, $listY)
    Start-Sleep -Milliseconds 200
    [FurlerUi]::Wheel(-120)
    Start-Sleep -Milliseconds 400
    $w1 = Get-ListPos
    [FurlerUi]::Wheel(120)
    Start-Sleep -Milliseconds 400
    $w2 = Get-ListPos
    Test-Check 'LS-CLASSIC-WHEEL-LIST' 'list-scrollbar/3.3' $classicIds[3][2] '手前へ回すと位置が増え、奥へ回すと戻る' "$w0 → $w1 → $w2" (($w1 -gt $w0) -and ($w2 -lt $w1))
    [FurlerUi]::MoveTo($cx, $listY)
    Start-Sleep -Milliseconds 200
    [FurlerUi]::Wheel(-120)
    Start-Sleep -Milliseconds 400
    $w3 = Get-ListPos
    [FurlerUi]::Wheel(120)
    Start-Sleep -Milliseconds 400
    $w4 = Get-ListPos
    Test-Check 'LS-CLASSIC-WHEEL-BAR' 'list-scrollbar/3.3' $classicIds[4][2] '手前へ回すと位置が増え、奥へ回すと戻る' "$w2 → $w3 → $w4" (($w3 -gt $w2) -and ($w4 -lt $w3))
    Save-Shot 'f_classic_end' 'furler'

    Add-Progress '[f] 終わりの確認'
    Test-Stable 'LS-CLASSIC-STABLE' 'list-scrollbar/3.4 3.5 3.6' $rectBefore $query $selBefore
  } else {
    foreach ($c in $classicIds) {
      Add-Check $c[0] $c[1] $c[2] 'バーを操作して確かめる' "前提を作れず、確かめていない（子ウィンドウ $(Test-ScrollChildShown)、位置 $(Get-ListPos)）" 'MANUAL'
    }
  }

  Add-Progress '[d][e] modern（rows = 1）'
  # ---- d、e: modern（rows = 1） ----
  Use-CaseConfig ("[ui]`nstyle = `"modern`"`n[ui.list]`nrows = 1`nscrollbar = true`n")
  Clear-Query
  Send-Text 'a'
  Save-Shot 'd_modern_on_many' 'furler'
  Test-Check 'LS-MODERN-NOCHILD' 'list-scrollbar/4.3' 'modern: 標準の子ウィンドウを使わない（自前の描画）' '子ウィンドウなし' "子ウィンドウ $(if ((Get-ScrollChild) -eq [IntPtr]::Zero) { 'なし' } else { 'あり' })" ((Get-ScrollChild) -eq [IntPtr]::Zero)
  Clear-Query
  Send-Text 'furler_runapp'
  Save-Shot 'd_modern_on_one' 'furler'
  $methodShots = $false
  if (Enter-MethodList) {
    Save-Shot 'd_modern_on_method' 'furler'
    Exit-MethodList
    $methodShots = $true
  }
  Use-CaseConfig ("[ui]`nstyle = `"modern`"`n[ui.list]`nrows = 1`nscrollbar = false`n")
  Clear-Query
  Send-Text 'a'
  Save-Shot 'e_modern_off_many' 'furler'
  Clear-Query
  Send-Text 'furler_runapp'
  Save-Shot 'e_modern_off_one' 'furler'
  if ($methodShots -and (Enter-MethodList)) {
    Save-Shot 'e_modern_off_method' 'furler'
    Exit-MethodList
  } else {
    $methodShots = $false
  }

  Add-Progress '[h] modern の操作'
  # ---- h: modern の操作（rows = 3、結果 12 件） ----
  # バーの位置は、バーなし（scrollbar = false）との画像の差から求める。 一覧の高さは、rows = 3 と 4 のウィンドウの高さの差（1 行の高さ）から求める。
  $modernIds = @(
    @('LS-MODERN-THUMB', 'list-scrollbar/3.1', 'modern: つまみのドラッグで、一覧が動く'),
    @('LS-MODERN-TRACK', 'list-scrollbar/3.2', 'modern: つまみの下の空き部分のクリックで、一覧が動く'),
    @('LS-MODERN-WHEEL-LIST', 'list-scrollbar/3.3', 'modern: 一覧の上のホイールで、一覧が動く'),
    @('LS-MODERN-WHEEL-BAR', 'list-scrollbar/3.3', 'modern: バーの上のホイールで、一覧が動く'),
    @('LS-MODERN-STABLE', 'list-scrollbar/3.4 3.5 3.6', 'バーを操作しても、ウィンドウが動かず、フォーカスが入力欄にあり、検索語と選択中の候補が変わらない')
  )
  $modernReady = $false; $modernNote = ''
  Use-CaseConfig ("[ui]`nstyle = `"modern`"`n[ui.list]`nrows = 3`nscrollbar = false`n")
  Clear-Query
  Send-Text $query
  $h3 = (Get-WinRect).Bottom - (Get-WinRect).Top
  $imgOff = Get-WindowBitmap
  $script:Bitmaps.Add($imgOff)
  Write-CaseConfig ("[ui]`nstyle = `"modern`"`n[ui.list]`nrows = 4`nscrollbar = false`n")
  Invoke-Reload
  $h4 = (Get-WinRect).Bottom - (Get-WinRect).Top
  $rowH = $h4 - $h3
  Use-CaseConfig ("[ui]`nstyle = `"modern`"`n[ui.list]`nrows = 3`nscrollbar = true`n")
  Clear-Query
  Send-Text $query
  $rectBefore = Get-WinRect
  $selBefore = if (Test-ModifierWorks) { Get-SelectedPathViaClipboard } else { '' }
  $imgOn = Get-WindowBitmap
  $script:Bitmaps.Add($imgOn)
  Save-Shot 'h_modern_start' 'furler'
  $W = $imgOn.Width; $H = $imgOn.Height
  $strip = Get-Px 40
  if (($imgOff.Width -eq $W) -and ($imgOff.Height -eq $H) -and ($rowH -gt 0)) {
    $d1 = [LsBar]::Diff($imgOff, $imgOn, $W - $strip, 0, $W, $H, 30)
    # バーの有無で、行の右端の文字（パス）も、バーの幅だけ左へ動くため、差の外接矩形の左端と下端は使わない。 右端は、行の選択の
    # 強調が、バーの分だけ短くなる位置で、一覧の右端と一致する。 上端は、一覧の上端（先頭の行の強調とつまみの始まり）。
    # 位置のずれで撮影全体が違うときを除くため、入力欄の領域（一覧の上）の差が、少ないことを確かめる。
    $aboveList = if ($d1[0] -ge 20) { [LsBar]::Diff($imgOff, $imgOn, 0, 0, $W, $d1[2], 30)[0] } else { -1 }
    if (($d1[0] -ge 20) -and ($d1[2] -lt ($H / 2)) -and ($aboveList -le 50)) {
      $modernReady = $true
      $barR = $d1[3]; $barL = $barR - (Get-Px 8) + 1; $listTop = $d1[2]; $listH = 3 * $rowH
      $modernNote = "バー x $barL〜$barR、一覧の上端 $listTop、1 行 $rowH 画素"
    } else {
      $modernNote = "バーの位置を求められない（画像の差 $($d1[0]) 画素、外接矩形 $($d1[1]),$($d1[2])〜$($d1[3]),$($d1[4])、一覧の上の差 $aboveList 画素）"
    }
  } else {
    $modernNote = "前提を作れない（撮影の大きさ $($imgOff.Width)x$($imgOff.Height) と ${W}x${H}、1 行 $rowH 画素）"
  }
  if ($modernReady) {
    $wl = $rectBefore.Left; $wt = $rectBefore.Top
    $barX = [int]($wl + ($barL + $barR) / 2)
    $listBottom = $listTop + $listH
    $rowsRight = [Math]::Max(1, $barL - 2)
    $thumbLen = [Math]::Max((Get-Px 16), [int]($listH * 3 / 12))
    $c0 = $wt + $listTop + [int]($thumbLen / 2)
    $minChange = 300

    Add-Progress "[h] $modernNote、つまみをドラッグ"
    # つまみのドラッグ（下へ動かし、上へ戻す）。
    $b0 = $imgOn
    Invoke-ScreenDrag $barX $c0 $barX ($c0 + [int]($listH * 0.4))
    $b1 = Get-WindowBitmap; $script:Bitmaps.Add($b1)
    $n1 = Get-RowsChange $b0 $b1 $listTop $listBottom $rowsRight
    Invoke-ScreenDrag $barX ($c0 + [int]($listH * 0.4)) $barX ($c0 - $listH)
    $b2 = Get-WindowBitmap; $script:Bitmaps.Add($b2)
    $n2 = Get-RowsChange $b1 $b2 $listTop $listBottom $rowsRight
    Test-Check 'LS-MODERN-THUMB' 'list-scrollbar/3.1' $modernIds[0][2] "下へ動かして行の画像が変わり（$minChange 画素以上）、上へ戻して、また変わる" "変わった画素 $n1、$n2（$modernNote）" (($n1 -ge $minChange) -and ($n2 -ge $minChange))

    Add-Progress '[h] 空き部分をクリック'
    # つまみの下の空き部分のクリック（先頭から 1 ページ進み）、つまみの上のクリック（戻る）。
    [FurlerUi]::MoveTo($barX, $wt + $listTop + [int]($listH * 0.85))
    Start-Sleep -Milliseconds 150
    [FurlerUi]::Click($barX, $wt + $listTop + [int]($listH * 0.85))
    $b3 = Get-WindowBitmap; $script:Bitmaps.Add($b3)
    $n3 = Get-RowsChange $b2 $b3 $listTop $listBottom $rowsRight
    [FurlerUi]::MoveTo($barX, $wt + $listTop + [int]($listH * 0.03))
    Start-Sleep -Milliseconds 150
    [FurlerUi]::Click($barX, $wt + $listTop + [int]($listH * 0.03))
    $b4 = Get-WindowBitmap; $script:Bitmaps.Add($b4)
    $n4 = Get-RowsChange $b3 $b4 $listTop $listBottom $rowsRight
    Test-Check 'LS-MODERN-TRACK' 'list-scrollbar/3.2' $modernIds[1][2] "下の空き部分で行の画像が変わり、上の空き部分で、また変わる（$minChange 画素以上）" "変わった画素 $n3、$n4（$modernNote）" (($n3 -ge $minChange) -and ($n4 -ge $minChange))

    Add-Progress '[h] ホイール'
    # ホイール: 一覧の上、バーの上で、手前へ回し、奥へ戻す。
    $listX = $wl + $rowsRight - (Get-Px 60)
    $listY = $wt + $listTop + [int]($listH / 2)
    [FurlerUi]::MoveTo($listX, $listY)
    Start-Sleep -Milliseconds 200
    [FurlerUi]::Wheel(-120)
    $b5 = Get-WindowBitmap; $script:Bitmaps.Add($b5)
    $n5 = Get-RowsChange $b4 $b5 $listTop $listBottom $rowsRight
    [FurlerUi]::MoveTo($listX, $listY)
    Start-Sleep -Milliseconds 200
    [FurlerUi]::Wheel(120)
    $b6 = Get-WindowBitmap; $script:Bitmaps.Add($b6)
    $n6 = Get-RowsChange $b5 $b6 $listTop $listBottom $rowsRight
    Test-Check 'LS-MODERN-WHEEL-LIST' 'list-scrollbar/3.3' $modernIds[2][2] "手前へ回して行の画像が変わり、奥へ回して、また変わる（$minChange 画素以上）" "変わった画素 $n5、$n6" (($n5 -ge $minChange) -and ($n6 -ge $minChange))
    [FurlerUi]::MoveTo($barX, $listY)
    Start-Sleep -Milliseconds 200
    [FurlerUi]::Wheel(-120)
    $b7 = Get-WindowBitmap; $script:Bitmaps.Add($b7)
    $n7 = Get-RowsChange $b6 $b7 $listTop $listBottom $rowsRight
    [FurlerUi]::MoveTo($barX, $listY)
    Start-Sleep -Milliseconds 200
    [FurlerUi]::Wheel(120)
    $b8 = Get-WindowBitmap; $script:Bitmaps.Add($b8)
    $n8 = Get-RowsChange $b7 $b8 $listTop $listBottom $rowsRight
    Test-Check 'LS-MODERN-WHEEL-BAR' 'list-scrollbar/3.3' $modernIds[3][2] "手前へ回して行の画像が変わり、奥へ回して、また変わる（$minChange 画素以上）" "変わった画素 $n7、$n8" (($n7 -ge $minChange) -and ($n8 -ge $minChange))
    Save-Shot 'h_modern_end' 'furler'

    Add-Progress '[h] 終わりの確認'
    Test-Stable 'LS-MODERN-STABLE' 'list-scrollbar/3.4 3.5 3.6' $rectBefore $query $selBefore
  } else {
    foreach ($c in $modernIds) {
      Add-Check $c[0] $c[1] $c[2] 'バーを操作して確かめる' "前提を作れず、確かめていない（$modernNote）" 'MANUAL'
    }
  }
  Hide-Furler

  Add-ImageCheck 'LS-MODERN-SHOWN' 'list-scrollbar/4.3' 'modern: 結果が行数を超えるとき、つまみが描かれ、一覧が、バーなしと異なる' 'diff_list' 'd_modern_on_many' 'e_modern_off_many' 'diff'
  Add-ImageCheck 'LS-MODERN-HIDDEN' 'list-scrollbar/2.2' 'modern: 結果が行数以下（1 件）のとき、バーを描かず、一覧が、バーなしと同じ' 'same_list' 'd_modern_on_one' 'e_modern_off_one' 'same'
  if ($methodShots) {
    Add-ImageCheck 'LS-EXTERNAL-MODERN' 'list-scrollbar/3.7' 'modern: External Launcher の方法の一覧（3 つ。 rows = 1）に、つまみが描かれ、一覧が、バーなしと異なる' 'diff_list' 'd_modern_on_method' 'e_modern_off_method' 'diff'
  } else {
    Add-Check 'LS-EXTERNAL-MODERN' 'list-scrollbar/3.7' 'modern: External Launcher の方法の一覧に、つまみが描かれる' 'C-Tab で方法の一覧に入る' '修飾キーの送信が効かず、確かめていない' 'MANUAL'
  }

  # ---- 手作業の項目 ----
  Add-Check 'LS-LOOK' 'list-scrollbar/4' '見た目: classic は標準のバー、modern は細いバー（ライトとダーク、ハイ コントラスト、背景の素材、DPI の異なるモニター）' '手作業' '撮影を見る。 classic のダークでの見え方も確かめる' 'MANUAL'
} finally {
  foreach ($b in $script:Bitmaps) { $b.Dispose() }
  Complete-UiVerify -Summary @('cases: a b c f d e h')
}
