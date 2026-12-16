<#
.SYNOPSIS
  アイコンの大きさと、行と入力欄の高さ（ui 8.6）の実機の確認を、自動で行う。 手順は docs\verification\ui_icon_row_height_runbook.md。

.DESCRIPTION
  設定: tests\gui\configs\config_icon_<記号>.toml（ドッグフーディング用の設定に、次を足したもの）
    a  なし（既定）
    b  [ui.icons] size = 32
    c  [ui.icons] size = 24（大きい画像の縮小）
    d  [ui.icons] size = 48、[ui.list.font] size = 8
    e  [ui.list] row_height = 40、[ui.input] height = 40
    f  row_height = 12、[ui.input] height = 16（小さすぎる指定の切り上げと警告）
    g  [ui.font] size = 18（自動のアイコンが、書体に合わせて大きくなる）

  撮影（<手順>.png）と期待（括弧の中は 150 %）:
    A1  a で起動し、検索語を入力       → 100 % でアイコンが 16 画素
    B1  b にして F5                    → アイコンが 32（48）画素で、ぼやけない。 行がアイコンの高さまで高くなる
    C1  c にして F5                    → アイコンが 24（36）画素。 縮小の画質（粗さ、にじみ）を見る
    D1  d にして F5、↓ で選択を移す     → アイコンが 48 画素で、はみ出さない。 選択の背景がアイコンを覆う
    E1  e にして F5                    → 行と入力ボックスが 40（60）画素で、文字とアイコンが上下の中央
    F1  f にして F5                    → 警告（The height is too small ...）。 文字とアイコンが切れない
    F2  閉じて、もう一度表示する       → 警告の総数が F1 から増えない
    G1  g にして F5                    → アイコンが a より大きい（100 % で 24 か 32 画素）
    G2  a にして F5                    → A1 と同じ

  自動にしない項目: E2（日本語入力。 IME の操作は自動にしない）。 手順書のとおり、手作業で行う。

  表示倍率（100 %、150 %）は、利用者が Windows の設定で変え、-Label で区別する（例: -Label 100）。
  Windows の設定は変えない。 Furler の設定は、出力先に退避し、終わりに戻す。 実行の前に、通知領域のアイコンから
  Furler を終了する。 実行中（約 1 分）は、マウスとキーボードに触れない。 結果は dist\verify\ui_icon_rows\<日時>[_<Label>]\。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 初回の実行で不具合があれば、
     画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列（例: 100、150）。
.PARAMETER Query
  検索語。 一覧に、アイコンの異なる候補（exe、lnk、url）が並ぶ語にする。 既定 a。
.PARAMETER SettleMs
  再読み込みと入力の後、撮影までに待つ時間（ミリ秒）。 既定 1500（アイコンの取得を待つため）。
.PARAMETER StartupMs
  起動の後、インデックスの読み込みを待つ時間（ミリ秒）。 既定 5000。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidatePattern('^[A-Za-z0-9 ._-]+$')][string]$Query = 'a',
  [ValidateRange(100, 10000)][int]$SettleMs = 1500,
  [ValidateRange(1000, 120000)][int]$StartupMs = 5000
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')

# 選択行を 1 行下げて撮り、戻す（最初の行を選んだ撮影と、この撮影の、選択行の位置の差が、1 行の高さ。 check_gui_evidence.py の pitch）。
function Save-Pitch([string]$Step) {
  Send-Key $VK.Down
  Start-Sleep -Milliseconds 300
  Save-Shot "${Step}_down" 'furler'
  Send-Key $VK.Up
}

# 設定を替えて F5 を押し、検索語を入れ直して撮る（再読み込みで、一覧が空になるため）。
function Show-Case([string]$Case, [string]$Step) {
  Set-Case "config_icon_$Case.toml"
  Invoke-Reload
  Clear-Query
  Send-Text $Query
  Save-Shot $Step 'furler'
  Save-Pitch $Step
}

# 1 行の高さの項目（96 DPI の画素。 設定の値は、Furler が、DPI に合わせて拡大する）。
function Add-PitchCheck([string]$Id, [string]$What, [string]$Step, [string]$Expect) {
  Add-ImageCheck $Id 'ui/8.6' $What 'pitch' $Step "${Step}_down" $Expect
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'ui_icon_rows' -Label $Label -SettleMs $SettleMs
try {
  Write-Info '[A1] a で起動する'
  Set-Case 'config_icon_a.toml'
  Start-Furler -StartupMs $StartupMs
  Send-Text $Query
  Save-Shot 'A1' 'furler'
  Save-Pitch 'A1'

  Write-Info '[B1、C1] アイコンの大きさ 32、24'
  Show-Case 'b' 'B1'
  Show-Case 'c' 'C1'

  Write-Info '[D1] アイコン 48、書体 8 ポイント'
  Show-Case 'd' 'D1_before'
  Send-Key $VK.Down
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'D1' 'furler'

  Write-Info '[E1、F1] 行と入力欄の高さ'
  Show-Case 'e' 'E1'
  $logF1 = Get-LogLength
  Show-Case 'f' 'F1'
  $raisedF1 = @(Get-LogIds $logF1 @('ui.') | Where-Object { $_ -eq 'ui.height_raised' }).Count

  Write-Info '[F2] 閉じて、もう一度表示する'
  $logF2 = Get-LogLength
  Hide-Furler
  Show-Furler
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'F2' 'furler'
  $raisedF2 = @(Get-LogIds $logF2 @('ui.') | Where-Object { $_ -eq 'ui.height_raised' }).Count

  Write-Info '[G1、G2] 書体 18 ポイント、既定に戻す'
  Show-Case 'g' 'G1'
  Show-Case 'a' 'G2'
  Hide-Furler

  # ---- 項目の判定（tests\gui\README.md の「アイコンと行の高さ」） ----
  Add-PitchCheck 'IC-A1' 'a（既定）: 1 行が、アイコン（16）以上の高さ' 'A1' 'ge:16'
  Add-PitchCheck 'IC-B1' 'b（[ui.icons] size = 32）: 行がアイコンの高さ（32）以上に高くなる' 'B1' 'ge:32'
  Add-PitchCheck 'IC-C1' 'c（[ui.icons] size = 24）: 行がアイコンの高さ（24）以上' 'C1' 'ge:24'
  Add-PitchCheck 'IC-D1' 'd（[ui.icons] size = 48）: 行がアイコンの高さ（48）以上' 'D1_before' 'ge:48'
  Add-PitchCheck 'IC-E1' 'e（row_height = 40）: 1 行が 40' 'E1' 'eq:40'
  Add-PitchCheck 'IC-F1' 'f（row_height = 12）: 小さすぎる指定が、アイコン（16）以上に切り上げられる' 'F1' 'ge:16'
  Add-PitchCheck 'IC-G1' 'g（書体 18 ポイント）: 行が、a（A1）より高い' 'G1' 'gt:A1'
  Add-ImageCheck 'IC-G2' 'ui/8.6' 'a に戻すと、A1 と同じ' 'same_list' 'A1' 'G2' 'same'
  Test-Check 'IC-F1-log' 'ui/8.6' 'f: 警告 ui.height_raised が出る' '1 件以上' "$raisedF1 件" ($raisedF1 -ge 1)
  Test-Check 'IC-F2-log' 'ui/8.6' '閉じて、もう一度表示しても、警告 ui.height_raised が増えない' '0 件' "$raisedF2 件" ($raisedF2 -eq 0)
  foreach ($m in @(
      @('IC-B1-clarity', 'b: アイコンがぼやけない（B1）'),
      @('IC-C1-quality', 'c: 縮小の画質（粗さ、にじみ）に問題がない（C1）'),
      @('IC-D1-cover', 'd: アイコンがはみ出さず、選択の背景がアイコンを覆う（D1）'),
      @('IC-E1-center', 'e: 文字とアイコンが、行と入力ボックスの上下の中央（E1）'),
      @('IC-F1-clip', 'f: 文字とアイコンが切れない（F1）'),
      @('IC-G1-icon', 'g: アイコンが a より大きい（G1。 A1 と見比べる）'),
      @('IC-E2-ime', 'e: 日本語入力（IME）の変換中の表示（IME の操作は自動にしない）')
    )) {
    Add-Check $m[0] 'ui/8.6' $m[1] '見て判断する項目' '手作業の手順書（docs\verification\ui_icon_row_height_runbook.md）で確かめる' 'MANUAL'
  }
} finally {
  Complete-UiVerify -Summary @("query: $Query")
}
