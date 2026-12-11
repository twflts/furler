<#
.SYNOPSIS
  外観のスタイル（ui 11、要件 ui/13）の実機の確認のうち、Furler の操作と撮影を自動で行う。 手順は docs\verification\ui_style_runbook.md。

.DESCRIPTION
  Windows の設定（テーマ、表示倍率、ハイ コントラスト、透明効果）は変えない。 利用者が設定してから、このスクリプトを実行する。
  このスクリプトが行うのは、Furler の設定ファイルの差し替え、Furler の起動と表示、キー入力、撮影、後始末だけである。
  共通の処理（退避と復元、表示、キー入力、撮影、記録）は tests\gui\verify_ui_lib.ps1 にある。

  1. Furler が起動していないことを確かめる（起動していれば、止める。 通知領域のアイコンから「終了」を選んでから、実行する）
  2. %APPDATA%\Furler\config.toml を、出力先に退避する
  3. ケースごとに、tests\gui\configs\config_style_<記号>.toml を config.toml に複製し、Furler に読み込ませる（最初は起動、以降は F5）。
     ウィンドウを表示し、検索語 a を入力して、ウィンドウの周りを含めて撮る（PNG）。 背景の素材のケースは、別のウィンドウを
     前面にした非アクティブの状態も撮る。 ケース c では、検索語を選択した状態（Shift+Home）も撮る。
     Enter（実行）は送らない（候補が一致すると、アプリケーションを起動するため。 2026-11-30 の実行で、IME の確定のつもりの
     Enter が Furler に届いた）。 IME の操作は自動にしない（CorvusSKK で試したが、IME On のキー（VK_IME_ON）と、Ctrl の組み合わせの
     キーが効かなかった。 同日。 IME は手作業で確かめる）
  4. 後始末（中断を含む）: config.toml を元に戻し（元がなければ消す）、このスクリプトが起動した Furler を終了する（Stop-Process）

  出力先: dist\verify\ui_style\<日時>[_<Label>]\ に、PNG、shots.csv（撮影ごとの前面のウィンドウ、DPI、範囲、カーソルの位置）、summary.txt（Windows の
  ビルド、テーマ、透明効果、ハイ コントラスト）、furler_log.txt（実行中に Furler のログに追記された行）を置く。

  実行中（数分）は、マウスとキーボードに触れない。 キー入力を送るため、ほかのウィンドウに入力が入るおそれがある。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 初回の実行で不具合があれば、画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Cases
  実行するケースの記号（a〜j）を、カンマで区切った 1 つの文字列で指定する（例: c,g,d）。 既定は、手順書の順
  （a,b,j,i,e,f,c,d,g,h,a）。 最後の a は、背景の素材から戻す確認（B9）。 配列で受けない理由: powershell -File で
  起動すると、c,g,d が配列にならず、1 つの文字列として渡るため（2026-11-30 の実行）。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列（例: dark、100、hc）。
.PARAMETER SettleMs
  表示や再読み込みの後、撮影までに待つ時間（ミリ秒）。 背景の素材が描かれるまでの時間で、状態から判定できないため固定にする。 既定 800。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[a-j](,[a-j])*$')][string]$Cases = 'a,b,j,i,e,f,c,d,g,h,a',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(100, 10000)][int]$SettleMs = 800
)

$ErrorActionPreference = 'Stop'
$CaseList = $Cases -split ','
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')

# 背景の素材を使うケース（非アクティブの状態も撮る）。
$BackdropCases = @('c', 'd', 'e', 'f', 'g')

# 検索語を選択した状態を撮り、選択を外す（要件 ui/13.7。 背景の素材の上の入力ボックスで、選択の反転が見えるか）。
function Save-Selection([string]$Prefix) {
  Send-Key $VK.Home 1; Start-Sleep -Milliseconds $SettleMs
  Save-Shot "${Prefix}_selected" 'furler'
  Send-Key $VK.End
}

foreach ($c in ($CaseList | Select-Object -Unique)) {
  $f = Join-Path $ProjectDir "tests\gui\configs\config_style_$c.toml"
  if (-not (Test-Path -LiteralPath $f)) { throw "ケースの設定がない: $f" }
}
Initialize-UiVerify -ProjectDir $ProjectDir -Area 'ui_style' -Label $Label -SettleMs $SettleMs
try {
  $index = 0
  foreach ($c in $CaseList) {
    $index++
    $prefix = '{0:D2}_{1}' -f $index, $c
    Write-Info "[$prefix] tests\gui\configs\config_style_$c.toml"
    Set-Case "config_style_$c.toml"
    if ($index -eq 1) {
      Start-Furler
    } else {
      # 表示中に F5 で再読み込みする（要件 ui/13.13 の、再起動なしの反映を通す）。
      Hide-Furler
      Show-Furler
      Invoke-Reload
    }
    Send-Text 'a'
    Save-Shot $prefix 'furler'
    if ($BackdropCases -contains $c) {
      Show-Decoy
      Start-Sleep -Milliseconds $SettleMs
      Save-Shot "${prefix}_inactive" 'decoy'
      Show-Furler
      Start-Sleep -Milliseconds 300
    }
    if ($c -eq 'c') { Save-Selection $prefix }
  }
  Hide-Furler

  # ---- 項目の判定（tests\gui\README.md の「外観のスタイル」。 外観は、見て判断する項目が多い） ----
  # B9: 背景の素材から、素材なしの設定に戻すと、最初の撮影と同じ見た目になる（既定のケースの並びで、最初と最後が a のとき）。
  $firstPrefix = '01_{0}' -f $CaseList[0]
  $lastPrefix = '{0:D2}_{1}' -f $CaseList.Count, $CaseList[-1]
  if (($CaseList.Count -gt 1) -and ($CaseList[0] -eq $CaseList[-1]) -and ($BackdropCases -notcontains $CaseList[0])) {
    Add-ImageCheck 'ST-B9' 'ui/13.13' '背景の素材から、素材なしに戻すと、最初の撮影と同じ見た目になる' 'same_list' $firstPrefix $lastPrefix 'same'
  } else {
    Add-Check 'ST-B9' 'ui/13.13' '背景の素材から、素材なしに戻すと、最初の撮影と同じ見た目になる' '最初と最後が、素材なしの同じケース' 'ケースの並びが既定でないため、判定しない' 'MANUAL'
  }
  Add-Check 'ST-LOOK' 'ui/13' '角、背景の素材、配色、非アクティブの見た目、検索語の選択' '見て判断する項目' '手作業の手順書（docs\verification\ui_style_runbook.md）で確かめる' 'MANUAL'
} finally {
  Complete-UiVerify -Summary @("cases: $($CaseList -join ' ')")
}
