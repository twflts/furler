<#
.SYNOPSIS
  ウィンドウの透過（ui 要件 17）の実機の確認のうち、Furler の操作、撮影、色の判定を、自動で行う。
  手順と期待は docs\verification\ui_transparency_runbook.md。

.DESCRIPTION
  Windows の設定は変えない。 このスクリプトが行うのは、Furler の設定ファイルの差し替え、Furler の起動と表示、補助のウィンドウ
  （赤、緑、青の縞）の配置、キー入力、撮影、判定、後始末だけである。 共通の処理は tests\gui\verify_ui_lib.ps1 にある。

  補助のウィンドウ（枠なし）を、Furler のウィンドウの内側に置き、Furler の背後に重ねる。 Furler が透けていれば、縞の色が、
  Furler のウィンドウの中で見える。 判定は、撮影した画像の、Furler のウィンドウの内側（撮影の余白を除く）の画素の数である。

  設定: tests\gui\configs\config_transparency_<記号>.toml
    a  modern、transparent、背景の不透明度 0 %（縞の色が、そのまま見える）
    b  modern、transparent、50 %（縞の色が、背景と 50 % で混ざる。 文字は不透明）
    d  modern、transparent、指定なし（層の既定 50 %）
    f  classic、transparent、指定なし（classic も層の既定 50 %）
    c  modern、layered、window_opacity = 50（ウィンドウの全体が 50 %。 文字も薄い）
    e  modern、指定なし（c の後に、再読み込みで戻す。 縞が見えない）

  判定（期待する色は、このスクリプトが計算する）:
    mix(stripe, bg, p) = stripe × (100 − p) + bg × p（成分ごと。 ±4 を許す）。 bg は、COLOR_WINDOW（modern と classic のライト）。
    a: 縞の 3 色が、そのまま（±4）、それぞれ 3000 画素以上
    b, d, f: 縞の 3 色が、50 % で混ざった色（±4）、それぞれ 3000 画素以上。 文字（黒に近い色）が 300 画素以上
    c: 同上（全体のアルファ 127/255）。 文字（黒に近い色）が 30 画素未満（文字も薄いため）
    e: 縞の 3 色が、そのままの色（±8）も、混ざった色（±8）も、30 画素未満
    クリック（a の後）: 縞の補助のウィンドウが受けた左ボタンの数が 0、かつ、Furler が前面のまま

  Enter（実行）は送らない。 実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 1 分）は、マウスとキーボードに触れない。
  結果は dist\verify\ui_transparency\<日時>[_<Label>]\ に出る。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 初回の実行で不具合があれば、
     画面の出力を知らせてほしい。

.PARAMETER Cases
  実行するケースの記号を、カンマで区切った 1 つの文字列で指定する。 既定は a,b,d,f,c,e（この順で、layered から戻す判定ができる）。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[abdfce](,[abdfce])*$')][string]$Cases = 'a,b,d,f,c,e',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(100, 10000)][int]$SettleMs = 800
)

$ErrorActionPreference = 'Stop'
$CaseList = $Cases -split ','
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')

Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System.Drawing;

public static class TransparencyImage {
    // 範囲（left, top, right, bottom。 右と下は含まない）の中で、色が (r, g, b) から、各成分で tol 以内の画素の数。
    public static int CountNear(string path, int r, int g, int b, int tol, int left, int top, int right, int bottom) {
        using (Bitmap bmp = new Bitmap(path)) {
            int n = 0;
            right = System.Math.Min(right, bmp.Width);
            bottom = System.Math.Min(bottom, bmp.Height);
            for (int y = System.Math.Max(0, top); y < bottom; y++) {
                for (int x = System.Math.Max(0, left); x < right; x++) {
                    Color c = bmp.GetPixel(x, y);
                    if (System.Math.Abs(c.R - r) <= tol && System.Math.Abs(c.G - g) <= tol && System.Math.Abs(c.B - b) <= tol) { n++; }
                }
            }
            return n;
        }
    }
}
'@

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms

# 縞の色（赤、緑、青）。 純色にして、Furler の配色と混ざらないようにする。
$stripes = @(@(255, 0, 0), @(0, 255, 0), @(0, 0, 255))
$win = [System.Drawing.SystemColors]::Window
$bg = @([int]$win.R, [int]$win.G, [int]$win.B)
$min = 3000
$textMin = 300
$textMax = 30
$script:DecoyState = @{ clicks = 0 }

function Format-Rgb([int[]]$C) { '#{0:X2}{1:X2}{2:X2}' -f $C[0], $C[1], $C[2] }

# 縞と背景を、比率 p（背景の割合。 %）で混ぜた色。
function Get-Blend([int[]]$Stripe, [int]$Percent) {
  return @(0..2 | ForEach-Object { [int][math]::Round($Stripe[$_] * (100 - $Percent) / 100 + $bg[$_] * $Percent / 100) })
}

# 補助のウィンドウ（赤、緑、青の縞。 枠なし）。 左ボタンの押下を数える。 Furler の背後に置く（作った後、Furler を前面にする）。
function New-StripeForm {
  $f = New-Object System.Windows.Forms.Form
  $f.FormBorderStyle = 'None'; $f.ShowInTaskbar = $false; $f.StartPosition = 'Manual'
  $f.Size = New-Object System.Drawing.Size(300, 300); $f.Text = 'transparency-stripes'
  # イベントの処理は、呼ばれる時点のスコープで動くため、クロージャで、数える対象（ハッシュ テーブル）を渡す。
  $state = $script:DecoyState
  $handler = { $state.clicks++ }.GetNewClosure()
  $f.add_MouseDown($handler)
  foreach ($c in $stripes) {
    $p = New-Object System.Windows.Forms.Panel
    $p.Dock = 'Left'; $p.Width = 100
    $p.BackColor = [System.Drawing.Color]::FromArgb($c[0], $c[1], $c[2])
    $p.add_MouseDown($handler)
    $f.Controls.Add($p)
  }
  # Dock の順序: 後から足したものが左端になるため、赤、緑、青の順に並べ直す。
  $f.Controls.SetChildIndex($f.Controls[0], $f.Controls.Count - 1)
  $f.Show()
  return $f
}

# 補助のウィンドウを、Furler のウィンドウの内側（周りから $InsetPx 内側）に合わせる。 位置を変えるだけで、前面にしない。
function Set-StripeBounds($Form, [int]$InsetPx) {
  $r = Get-FurlerRect
  $w = ($r.Right - $r.Left) - 2 * $InsetPx
  $h = ($r.Bottom - $r.Top) - 2 * $InsetPx
  $Form.SetBounds($r.Left + $InsetPx, $r.Top + $InsetPx, $w, $h)
  $third = [int]($w / 3)
  for ($i = 0; $i -lt $Form.Controls.Count; $i++) { $Form.Controls[$i].Width = $third }
  [System.Windows.Forms.Application]::DoEvents()
}

# 撮影した画像の、Furler のウィンドウの内側（撮影の余白を除く）で、色の画素を数える。
function Get-InnerCount([string]$Shot, [int[]]$Rgb, [int]$Tol) {
  $png = Join-Path $script:Out "$Shot.png"
  $dpi = [FurlerUi]::GetDpiForWindow((Get-FurlerWindow))
  $m = [int](16 * $dpi / 96)
  $img = [System.Drawing.Image]::FromFile($png)
  $w = $img.Width; $h = $img.Height
  $img.Dispose()
  return [TransparencyImage]::CountNear($png, $Rgb[0], $Rgb[1], $Rgb[2], $Tol, $m, $m, $w - $m, $h - $m)
}

# 縞の 3 色が、それぞれ、期待する色（±Tol）で、しきい値以上見えるかを判定する。
function Test-Stripes([string]$Id, [string]$What, [string]$Shot, [int]$Percent, [int]$Tol) {
  $counts = @()
  $ok = $true
  foreach ($s in $stripes) {
    $expect = if ($Percent -lt 0) { $s } else { Get-Blend $s $Percent }
    $n = Get-InnerCount $Shot $expect $Tol
    $counts += "$(Format-Rgb $expect)=$n"
    if ($n -lt $min) { $ok = $false }
  }
  Test-Check $Id 'ui/17' $What "縞の 3 色（混ざった後）が、それぞれ $min 画素以上" ($counts -join ' ') $ok
}

# 縞の 3 色が、そのままの色も、混ざった色（50 %）も、見えない（それぞれ $Max 画素未満）ことを判定する。
function Test-NoStripes([string]$Id, [string]$What, [string]$Shot, [int]$Max) {
  $counts = @()
  $ok = $true
  foreach ($s in $stripes) {
    foreach ($expect in @($s, (Get-Blend $s 50))) {
      $n = Get-InnerCount $Shot $expect 8
      $counts += "$(Format-Rgb $expect)=$n"
      if ($n -ge $Max) { $ok = $false }
    }
  }
  Test-Check $Id 'ui/17.10' $What "縞の色（そのまま、50 % 混合）が、それぞれ $Max 画素未満" ($counts -join ' ') $ok
}

# 文字（黒に近い色。 各成分 24 以内）の画素数を、判定する。 不透明な文字は多く、全体を透かすと、ほぼなくなる。
function Test-Text([string]$Id, [string]$What, [string]$Shot, [bool]$Opaque) {
  $n = Get-InnerCount $Shot @(0, 0, 0) 24
  if ($Opaque) { Test-Check $Id 'ui/17.1' $What "黒に近い画素が $textMin 以上" "$n 画素" ($n -ge $textMin) }
  else { Test-Check $Id 'ui/17.3' $What "黒に近い画素が $textMax 未満" "$n 画素" ($n -lt $textMax) }
}

foreach ($c in ($CaseList | Select-Object -Unique)) {
  $f = Join-Path $ProjectDir "tests\gui\configs\config_transparency_$c.toml"
  if (-not (Test-Path -LiteralPath $f)) { throw "ケースの設定がない: $f" }
}
Initialize-UiVerify -ProjectDir $ProjectDir -Area 'ui_transparency' -Label $Label -SettleMs $SettleMs
$stripeForm = $null
try {
  $stripeForm = New-StripeForm
  $logBefore = Get-LogLength
  $index = 0
  foreach ($c in $CaseList) {
    $index++
    $prefix = '{0:D2}_{1}' -f $index, $c
    Write-Info "[$prefix] tests\gui\configs\config_transparency_$c.toml"
    Set-Case "config_transparency_$c.toml"
    if ($index -eq 1) {
      Start-Furler
    } else {
      # 表示中に F5 で再読み込みする（要件 ui/17.10: 再起動なしの反映）。
      Hide-Furler
      Show-Furler
      Invoke-Reload
    }
    Send-Text 'a'
    $dpi = [FurlerUi]::GetDpiForWindow((Get-FurlerWindow))
    Set-StripeBounds $stripeForm ([int](8 * $dpi / 96))
    Start-Sleep -Milliseconds $script:SettleMs
    Save-Shot $prefix 'furler'
    switch ($c) {
      'a' {
        Test-Stripes 'TR-A-SEE' 'transparent、不透明度 0 %: 縞の色が、そのまま見える' $prefix -1 4
        # クリック: 透けた部分（Furler の外周の余白。 補助のウィンドウの上）。 Furler が受け、補助のウィンドウは受けない。
        $script:DecoyState.clicks = 0
        $r = Get-FurlerRect
        $x = $r.Left + [int](10 * $dpi / 96); $y = [int](($r.Top + $r.Bottom) / 2)
        [FurlerUi]::Click($x, $y)
        Start-Sleep -Milliseconds 300
        [System.Windows.Forms.Application]::DoEvents()
        $front = [FurlerUi]::GetForegroundWindow() -eq (Get-FurlerWindow)
        Test-Check 'TR-A-CLICK' 'ui/17.7' '透けた部分のクリックは、後ろのウィンドウへ渡らず、Furler が受ける' '補助のウィンドウの受信が 0、かつ Furler が前面' "受信 $($script:DecoyState.clicks) 回、前面 $front" (($script:DecoyState.clicks -eq 0) -and $front)
      }
      'b' {
        Test-Stripes 'TR-A-HALF' 'transparent、不透明度 50 %: 縞の色が、背景と混ざって見える' $prefix 50 4
        Test-Text 'TR-A-TEXT' 'transparent: 文字は不透明（黒に近い画素が多い）' $prefix $true
      }
      'd' { Test-Stripes 'TR-A-DEFAULT' 'transparent、指定なし: 層の既定 50 %（modern）' $prefix 50 4 }
      'f' { Test-Stripes 'TR-A-CLASSIC' 'classic の transparent、指定なし: 層の既定 50 %' $prefix 50 4 }
      'c' {
        Test-Stripes 'TR-B-SEE' 'layered、window_opacity = 50: 縞の色が、背景と混ざって見える' $prefix 50 4
        Test-Text 'TR-B-TEXT' 'layered: 文字も薄い（黒に近い画素がほぼない）' $prefix $false
      }
      'e' { Test-NoStripes 'TR-R-NONE' 'layered から none に戻した: 縞の色が見えない' $prefix 30 }
    }
  }
  Hide-Furler
  $unsupported = Get-IdCount $logBefore 'ui.backdrop_unsupported'
  Test-Check 'TR-LOG' 'ui/17.9' '透過の指定が失敗していない（警告がない）' 'ui.backdrop_unsupported が 0 件' "$unsupported 件" ($unsupported -eq 0)
  Add-Check 'TR-LOOK' 'ui/17' '見た目の好み、壁紙の上の読みやすさ、角、タイトルバー、IME' '見て判断する項目' '手作業の手順書（docs\verification\ui_transparency_runbook.md）' 'MANUAL'
} finally {
  if ($stripeForm) { $stripeForm.Close(); $stripeForm.Dispose() }
  Complete-UiVerify -Summary @("cases: $($CaseList -join ' ')")
}
