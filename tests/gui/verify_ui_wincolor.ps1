<#
.SYNOPSIS
  Windows の色への追従（ui 要件 15）の実機の確認のうち、Furler の操作と撮影、選択した行の色の判定を、自動で行う。
  手順と期待は docs\verification\ui_windows_colors_runbook.md。

.DESCRIPTION
  Windows の設定（テーマ、アクセント カラー、表示倍率）は変えない。 アクセント カラーは、利用者が設定アプリで決めた値を、
  このスクリプトが、レジストリ（AccentPalette）から読み、期待する色を計算する。
  このスクリプトが行うのは、Furler の設定ファイルの差し替え、Furler の起動と表示、キー入力、撮影、判定、後始末だけである。
  共通の処理（退避と復元、表示、キー入力、撮影、記録）は tests\gui\verify_ui_lib.ps1 にある。

  設定: tests\gui\configs\config_wincolor_<記号>.toml（ドッグフーディング用の設定のインデックスとホットキーに、色の指定を足した）
    a  ライト、[ui.list.selection] background = "windows_accent"（割合の既定 20）
    b  ライト、windows_accent、割合 100（文字は自動で黒か白）
    c  ダーク、windows_accent（割合の既定 20）
    d  ライト、"#000000" を割合 4、棒（windows_accent_base、幅 4）
    e  ライト、指定なし（modern の既定。 選択した行は黒を 4 % 混ぜた色、棒は AccentDark1、入力ボックスの下端に AccentDark1 の線。 ui 要件 16）
    f  ライト、入力ボックスの線の色を "#FF00FF"（ui 要件 16.6）
    g  classic、ライト、指定なし（従来の配色。 選択した行は Windows の文字の選択の背景 COLOR_HIGHLIGHT。 ui 要件 16 は classic を変えない）
    h  modern、mica、background_opacity = 25、選択した行を "#FF0000"（[ui.list.selection] background_opacity の指定なし。 要件 16.13: 25 % で半透明）
    i  h に [ui.list.selection] background_opacity = 100（指定が既定に勝つ。 不透明）
    j  modern、mica、background_opacity の指定なし（不透明）
    k  classic、mica、background_opacity = 25（classic は引き継がない。 不透明）
    l  modern、ポインタの下の行を "#00FF00"（要件 16.4。 ポインタを一覧の 4 行目に置いて撮影する）
    m  l に [ui.list] hover = false（塗らない）
    n  classic、"#00FF00"（classic の既定は塗らない）
    o  classic、hover = true、"#00FF00"（classic でも指定すれば塗る）

  判定（スクリプトが測る。 背景の素材を使わないため、塗りは不透明で、色は完全に一致する）:
    撮影した画像の中で、期待する色の画素が、しきい値以上ある。 選択した行（幅は 600 画素以上、高さは 20 画素以上）は 3000 画素、
    棒は 30 画素。 期待する色は、次の式で、このスクリプトが計算する。
      a  mix(COLOR_WINDOW, AccentDark1, 20)        b  AccentDark1        c  mix(#202020, AccentLight2, 20)
      d  行 mix(COLOR_WINDOW, #000000, 4)、棒 SystemAccentColor
      e  行 mix(COLOR_WINDOW, #000000, 4)、棒 AccentDark1             f  線 #FF00FF
      g  行 COLOR_HIGHLIGHT（[System.Drawing.SystemColors]::Highlight）
      h  #FF0000 の画素が 30 未満（半透明のため、元の色にならない）   i, j, k  行 #FF0000（不透明）
      l, o  ポインタの下の行 #00FF00    m, n  #00FF00 の画素が 30 未満
    h〜k は、背景の素材（mica）を使う。 Windows の「透明効果」が切れている、または素材を使えない（ui.backdrop_unsupported が出る）
    場合は、判定できず、MANUAL にする。 l〜o は、ポインタを、一覧の 4 行目（modern は 96 DPI で、上から 57 + 36 × 3.5、classic は
    43 + 28 × 3.5 画素）に置く。 行の高さが違う環境（フォントの大きさを変えた場合）は、画像を見て判断する。
    ダークの背景と文字は、OS から取る（ui 要件 16.12。 DarkMode_Explorer::TaskDialog）。 ログに ui.dark_colors_source [name: os] が
    出ることを、WC-C-LOG で確かめる。 期待する色は、このビルドの値（#202020）である。
    mix(base, over, p) は、成分ごとに (base × (100 − p) + over × p + 50) / 100（整数の切り捨て）。
  自動にしない項目（WC-LOOK）: b の文字の色（黒か白で読めるか）、見た目の好み。 手作業の手順書で確かめる。

  Enter（実行）は送らない。 実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 1 分）は、マウスとキーボードに触れない。
  結果は dist\verify\ui_wincolor\<日時>[_<Label>]\ に出る（PNG、shots.csv、checks.csv、summary.txt、furler_log.txt）。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 初回の実行で不具合があれば、
     画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Cases
  実行するケースの記号を、カンマで区切った 1 つの文字列で指定する（例: a,b）。 既定は a〜o。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  表示や再読み込みの後、撮影までに待つ時間（ミリ秒）。 既定 800。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[a-o](,[a-o])*$')][string]$Cases = 'a,b,c,d,e,f,g,h,i,j,k,l,m,n,o',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(100, 10000)][int]$SettleMs = 800
)

$ErrorActionPreference = 'Stop'
$CaseList = $Cases -split ','
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')

Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System.Drawing;

public static class WinColorImage {
    public static int Count(string path, int r, int g, int b) {
        using (Bitmap bmp = new Bitmap(path)) {
            int n = 0;
            for (int y = 0; y < bmp.Height; y++) {
                for (int x = 0; x < bmp.Width; x++) {
                    Color c = bmp.GetPixel(x, y);
                    if (c.R == r && c.G == g && c.B == b) { n++; }
                }
            }
            return n;
        }
    }
}
'@

# アクセント カラー（レジストリの AccentPalette。 8 色 × 4 バイト（R、G、B、A）。 [3] が Accent、[4] が Dark1、[1] が Light2）。
function Get-AccentShades {
  $pal = (Get-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent' -Name 'AccentPalette').AccentPalette
  if ($pal.Length -lt 32) { throw 'AccentPalette が短い（32 バイト未満）' }
  return @{ base = @($pal[12], $pal[13], $pal[14]); dark1 = @($pal[16], $pal[17], $pal[18]); light2 = @($pal[4], $pal[5], $pal[6]) }
}

# Furler の mix（成分ごとの線形補間。 四捨五入）。
function Get-Mix([int[]]$Base, [int[]]$Over, [int]$Percent) {
  return @(0..2 | ForEach-Object { [int][math]::Floor(($Base[$_] * (100 - $Percent) + $Over[$_] * $Percent + 50) / 100) })
}

function Format-Rgb([int[]]$C) { '#{0:X2}{1:X2}{2:X2}' -f $C[0], $C[1], $C[2] }

# 撮影した画像の中の、期待する色の画素の数が、しきい値以上かを判定する。
function Test-ColorCount([string]$Id, [string]$What, [string]$Shot, [int[]]$Rgb, [int]$Min, [string]$Req = 'ui/15') {
  $png = Join-Path $script:Out "$Shot.png"
  $n = [WinColorImage]::Count($png, $Rgb[0], $Rgb[1], $Rgb[2])
  Test-Check $Id $Req $What ("$(Format-Rgb $Rgb) の画素が $Min 以上") "$n 画素" ($n -ge $Min)
}

# 期待する色の画素が、しきい値未満（ほぼない）かを判定する。 `$Ready` が偽のときは、判定できず、MANUAL にする。
function Test-ColorAbsent([string]$Id, [string]$Req, [string]$What, [string]$Shot, [int[]]$Rgb, [int]$Max, [bool]$Ready) {
  $png = Join-Path $script:Out "$Shot.png"
  $n = [WinColorImage]::Count($png, $Rgb[0], $Rgb[1], $Rgb[2])
  $expect = "$(Format-Rgb $Rgb) の画素が $Max 未満"
  if ($Ready) { Test-Check $Id $Req $What $expect "$n 画素" ($n -lt $Max) }
  else { Add-Check $Id $Req $What $expect "$n 画素（背景の素材を使えず、判定できない）" 'MANUAL' }
}

# 背景の素材（mica）を使えるか。 透明効果（レジストリ）が切れていない、かつ、このケースの間に ui.backdrop_unsupported が出ていない。
function Test-BackdropReady([long]$CaseLogStart) {
  $pz = Get-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize' -ErrorAction SilentlyContinue
  if ($pz -and $pz.EnableTransparency -eq 0) { return $false }
  return (@(Get-LogIds $CaseLogStart @('ui.backdrop_unsupported')).Count -eq 0)
}

# ポインタを、一覧の行（0 始まり）の中央へ移し、移動の通知（WM_MOUSEMOVE）が届いて描き直されるのを待つ。
# 位置は、クライアント領域の左上から、96 DPI の画素。 `$Top` は一覧の上端、`$Height` は行の高さ。
function Move-ToListRow([int]$Row, [int]$Top, [int]$Height) {
  $p = Get-ClientScreenPoint 400 ($Top + $Height * $Row + [int]($Height / 2))
  [FurlerUi]::MoveTo($p.X, $p.Y)
  Start-Sleep -Milliseconds 150
  [FurlerUi]::MoveTo($p.X + 2, $p.Y)
  Start-Sleep -Milliseconds $script:SettleMs
}

# 指定の ID のログの行を返す（Get-LogIds は ID だけを返すため、詳細（[name: os] など）の判定に使う）。
function Get-LogLines([long]$Offset, [string]$Id) {
  if (-not (Test-Path -LiteralPath $script:LogFile)) { return @() }
  $bytes = [System.IO.File]::ReadAllBytes($script:LogFile)
  if ($bytes.Length -le $Offset) { return @() }
  $text = [System.Text.Encoding]::UTF8.GetString($bytes, [int]$Offset, $bytes.Length - [int]$Offset)
  return @($text -split "`n" | Where-Object { $_ -match "^\S+\s+(INFO|WARN|ERROR)\s+$([regex]::Escape($Id))\s" })
}

# modern のライトの背景は、COLOR_WINDOW（Windows の設定で決まる。 通常は白）。 ダークは固定の #202020（ui 要件 16.11）。
Add-Type -AssemblyName System.Drawing
$win = [System.Drawing.SystemColors]::Window
$lightBg = @([int]$win.R, [int]$win.G, [int]$win.B)
$darkBg = @(0x20, 0x20, 0x20)
$rowMin = 3000
$barMin = 30
# 入力ボックスの線は、幅 200 画素以上、太さ 2 画素以上（96 DPI）。
$focusMin = 100
$red = @(0xFF, 0x00, 0x00)
$green = @(0x00, 0xFF, 0x00)

foreach ($c in ($CaseList | Select-Object -Unique)) {
  $f = Join-Path $ProjectDir "tests\gui\configs\config_wincolor_$c.toml"
  if (-not (Test-Path -LiteralPath $f)) { throw "ケースの設定がない: $f" }
}
Initialize-UiVerify -ProjectDir $ProjectDir -Area 'ui_wincolor' -Label $Label -SettleMs $SettleMs
try {
  # レジストリの読み取りに失敗しても、abort.txt が残るように、初期化の後で行う。
  $accent = Get-AccentShades
  Write-Info ("アクセント: base=$(Format-Rgb $accent.base) dark1=$(Format-Rgb $accent.dark1) light2=$(Format-Rgb $accent.light2)")
  $logBefore = Get-LogLength
  $index = 0
  foreach ($c in $CaseList) {
    $index++
    $prefix = '{0:D2}_{1}' -f $index, $c
    Write-Info "[$prefix] tests\gui\configs\config_wincolor_$c.toml"
    $caseLog = Get-LogLength
    Set-Case "config_wincolor_$c.toml"
    if ($index -eq 1) {
      Start-Furler
    } else {
      # 表示中に F5 で再読み込みする（要件 ui/15.8 の、再起動なしの反映の一部）。
      Hide-Furler
      Show-Furler
      Invoke-Reload
    }
    Send-Text 'a'
    $hoverCase = @('l', 'm', 'n', 'o') -contains $c
    if ($hoverCase) {
      # modern は一覧の上端 57、行の高さ 36。 classic は 43、28（96 DPI の画素。 4 行目 = 添字 3）。
      if ($c -in @('n', 'o')) { Move-ToListRow 3 43 28 } else { Move-ToListRow 3 57 36 }
      Save-Shot $prefix 'furler' -KeepCursor
    } else {
      Save-Shot $prefix 'furler'
    }
    switch ($c) {
      'a' { Test-ColorCount 'WC-A-ROW' 'windows_accent の選択した行は、一覧の背景に AccentDark1 を 20 % 混ぜた色' $prefix (Get-Mix $lightBg $accent.dark1 20) $rowMin }
      'b' { Test-ColorCount 'WC-B-ROW' '割合 100 の選択した行は、AccentDark1 そのもの' $prefix $accent.dark1 $rowMin }
      'c' { Test-ColorCount 'WC-C-ROW' 'ダークの選択した行は、一覧の背景に AccentLight2 を 20 % 混ぜた色' $prefix (Get-Mix $darkBg $accent.light2 20) $rowMin }
      'd' {
        Test-ColorCount 'WC-D-ROW' '黒を割合 4 で混ぜた選択した行' $prefix (Get-Mix $lightBg @(0, 0, 0) 4) $rowMin
        Test-ColorCount 'WC-D-BAR' '指標の棒は、SystemAccentColor' $prefix $accent.base $barMin
      }
      'e' {
        Test-ColorCount 'WC-E-ROW' '指定なしの選択した行は、背景に黒を 4 % 混ぜた色（modern の既定）' $prefix (Get-Mix $lightBg @(0, 0, 0) 4) $rowMin
        Test-ColorCount 'WC-E-BAR' '指定なしの棒と入力ボックスの線は、AccentDark1（modern の既定）' $prefix $accent.dark1 $barMin
      }
      'g' {
        Add-Type -AssemblyName System.Drawing
        $hl = [System.Drawing.SystemColors]::Highlight
        Test-ColorCount 'WC-G-ROW' 'classic の選択した行は、COLOR_HIGHLIGHT（従来の配色）' $prefix @([int]$hl.R, [int]$hl.G, [int]$hl.B) $rowMin
      }
      'f' { Test-ColorCount 'WC-F-FOCUS' '入力ボックスの下端の線は、指定の色' $prefix @(0xFF, 0x00, 0xFF) $focusMin }
      'h' { Test-ColorAbsent 'WC-H-OPACITY' 'ui/16.13' 'modern で background_opacity = 25 のとき、選択した行は半透明（不透明な赤にならない）' $prefix $red $barMin (Test-BackdropReady $caseLog) }
      'i' { Test-ColorCount 'WC-I-OPACITY' '[ui.list.selection] background_opacity = 100 の指定は、既定に勝つ（選択した行は不透明）' $prefix $red $rowMin 'ui/16.13' }
      'j' { Test-ColorCount 'WC-J-OPACITY' 'modern で background_opacity の指定がないとき、選択した行は不透明' $prefix $red $rowMin 'ui/16.13' }
      'k' { Test-ColorCount 'WC-K-OPACITY' 'classic は background_opacity を引き継がない（選択した行は不透明）' $prefix $red $rowMin 'ui/16.13' }
      'l' { Test-ColorCount 'WC-L-HOVER' 'ポインタの下の行は、指定の色で塗られる（modern の既定）' $prefix $green $rowMin 'ui/16.4' }
      'm' { Test-ColorAbsent 'WC-M-HOVER' 'ui/16.4' 'hover = false のとき、ポインタの下の行を塗らない' $prefix $green $barMin $true }
      'n' { Test-ColorAbsent 'WC-N-HOVER' 'ui/16.4' 'classic の既定は、ポインタの下の行を塗らない' $prefix $green $barMin $true }
      'o' { Test-ColorCount 'WC-O-HOVER' 'classic でも hover = true なら、ポインタの下の行を塗る' $prefix $green $rowMin 'ui/16.4' }
    }
  }
  Hide-Furler
  $unavailable = Get-IdCount $logBefore 'ui.windows_color_unavailable'
  Test-Check 'WC-A-LOG' 'ui/15.9' 'アクセント カラーを読めた（警告がない）' 'ui.windows_color_unavailable が 0 件' "$unavailable 件" ($unavailable -eq 0)
  if ($CaseList -contains 'c') {
    $src = @(Get-LogLines $logBefore 'ui.dark_colors_source')
    $os = @($src | Where-Object { $_ -match '\[name: os\]' }).Count
    Test-Check 'WC-C-LOG' 'ui/16.12' 'ダークの背景と文字を、OS（DarkMode_Explorer::TaskDialog）から取れた' 'ui.dark_colors_source [name: os] が 1 件以上' "$os 件（取得元の記録は $($src.Count) 件）" ($os -ge 1)
  }
  Add-Check 'WC-LOOK' 'ui/15' 'b の文字の色、見た目の好み、アクセントの変更への追従' '見て判断する項目' '手作業の手順書（docs\verification\ui_windows_colors_runbook.md）' 'MANUAL'
} finally {
  Complete-UiVerify -Summary @("cases: $($CaseList -join ' ')", "accent_base: $(Format-Rgb $accent.base)")
}
