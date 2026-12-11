<#
.SYNOPSIS
  種類の要素と絞り込み、種類の並び（ui 10.5）の実機の確認を、自動で行う。 手順は docs\verification\ui_kind_filter_runbook.md。

.DESCRIPTION
  設定: tests\gui\configs\config_kind_a.toml（インデックス Kinds、行の書式の種類の要素、外部アプリケーション）、
        tests\gui\configs\config_kind_b.toml（a に [search] kind_order = "folders_first" を足したもの）。
  インデックス Kinds は、試験データ %TEMP%\furler-v2\ui\kinds（tests\gui\gui_testdata.ps1 が作る）の直下である。 ファイルとフォルダーが、
  名前の順に交互に並び、フォルダー furler_k_b2 へのジャンクション furler_k_appli_junction がある。

  撮影（<手順>.png）と期待:
    K1        a で起動、F3 で Kinds、検索語を空    → フォルダーの後に \、ジャンクションの後に \@。 アイコンも見る（I1）
    K2        検索語 appli                         → ジャンクション furler_k_appli_junction が、後ろに \@ を付けて出る（K1 は先頭の
                                                     10 行だけで、ジャンクションが写らないため）
    T1        F6 を 1 回                           → 状態の行に Files。 候補はファイルだけ
    T2        F6 をもう 1 回                       → Folders。 候補はフォルダーだけ
    T3        F6 をもう 1 回                       → Files、Folders が消え、K1 と同じ
    T4_a      F6 を 2 回（Folders）、a を入力       → フォルダーだけ
    T4_ap     続けて p を入力                      → フォルダーだけ
    T5        Esc で閉じ、もう一度表示             → Files、Folders が出ない
    T6_run    F4 で実行のモード                    → 実行のモードの表示
    T6_f6     F6                                   → 状態の行の表示が変わらない（T6_run と同じ）
    T6_back   F4 で戻る
    O1        b にして F5、F3 で Kinds、検索語を空  → フォルダーがすべて先、その後にファイル
    O2        a にして F5、F3 で Kinds、検索語を空  → K1 と同じ並び

  自動にしない項目: X1〜X4（Ctrl+Alt+E、Ctrl+Alt+O。 スクリプトの Ctrl と Alt が効かない環境があり、メモ帳と
  エクスプローラーを開くため）。 手順書のとおり、手作業で行う。

  Windows の設定は変えない。 Furler の設定と、スナップショット（idx_*.snap）は、出力先に退避し、終わりに戻す。
  実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 1 分）は、マウスとキーボードに触れない。
  結果は dist\verify\ui_kind\<日時>[_<Label>]\ に出る。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 初回の実行で不具合があれば、
     画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  キー入力の後、撮影までに待つ時間（ミリ秒）。 既定 1000。
.PARAMETER ScanMs
  起動と、インデックスの定義が変わる再読み込みの後、走査を待つ時間（ミリ秒）。 既定 8000。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(100, 10000)][int]$SettleMs = 1000,
  [ValidateRange(1000, 120000)][int]$ScanMs = 8000
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')

function Send-AndShot([int]$KeyCode, [string]$Step) {
  Send-Key $KeyCode
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot $Step 'furler'
}

# 既定のインデックス（Apps）から、F3 で Kinds に切り替え、検索語を空にする。
function Show-Kinds([string]$Step) {
  Send-Key $VK.F3
  Clear-Query
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot $Step 'furler'
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'ui_kind' -Label $Label -SettleMs $SettleMs -LocalPatterns @('idx_*.snap')
try {
  Write-Info '[K1] a で起動し、Kinds に切り替える'
  Set-Case 'config_kind_a.toml'
  Start-Furler -StartupMs $ScanMs
  Show-Kinds 'K1'
  Send-Text 'appli'; Save-Shot 'K2' 'furler'
  Clear-Query

  Write-Info '[T1〜T3] F6 で種類を切り替える'
  Send-AndShot $VK.F6 'T1'
  Send-AndShot $VK.F6 'T2'
  Send-AndShot $VK.F6 'T3'

  Write-Info '[T4] Folders で、a、p を入力する'
  Send-Key $VK.F6
  Send-Key $VK.F6
  Send-Text 'a'; Save-Shot 'T4_a' 'furler'
  Send-Text 'p'; Save-Shot 'T4_ap' 'furler'

  Write-Info '[T5] 閉じて、もう一度表示する'
  Hide-Furler
  Show-Furler
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'T5' 'furler'

  Write-Info '[T6] 実行のモードで F6 を押す'
  Send-AndShot $VK.F4 'T6_run'
  Send-AndShot $VK.F6 'T6_f6'
  Send-AndShot $VK.F4 'T6_back'

  Write-Info '[O1] b: フォルダーを先に並べる'
  Set-Case 'config_kind_b.toml'; Invoke-Reload -WaitMs $ScanMs
  Show-Kinds 'O1'

  Write-Info '[O2] a に戻す'
  Set-Case 'config_kind_a.toml'; Invoke-Reload -WaitMs $ScanMs
  Show-Kinds 'O2'
  Hide-Furler

  # ---- 項目の判定（tests\gui\README.md の「種類の絞り込み」。 一覧の中身は、利用者のフォルダーで決まるため、撮影どうしの関係で判定する） ----
  Add-ImageCheck 'KD-T1' 'search/6.2 keybindings-modes/3.9' 'F6 を 1 回（Files）で、一覧が K1 から変わる' 'diff' 'K1' 'T1' 'diff'
  Add-ImageCheck 'KD-T2' 'search/6.2 keybindings-modes/3.9' 'F6 をもう 1 回（Folders）で、一覧が T1 から変わる' 'diff' 'T1' 'T2' 'diff'
  Add-ImageCheck 'KD-T3' 'search/6.1 keybindings-modes/3.9' 'F6 をもう 1 回で、絞り込みが外れ、K1 と同じになる' 'same' 'K1' 'T3' 'same'
  Add-ImageCheck 'KD-T6' 'keybindings-modes/3.9' '実行のモードで F6 を押しても、状態の行が変わらない' 'same' 'T6_run' 'T6_f6' 'same'
  Add-ImageCheck 'KD-O1' 'search/5.5' 'folders_first で、並びが K1 から変わる' 'diff' 'K1' 'O1' 'diff'
  Add-ImageCheck 'KD-O2' 'search/5.5' '設定を戻すと、並びが K1 と同じになる' 'same' 'K1' 'O2' 'same'
  foreach ($m in @(
      @('KD-K1', 'ui/8.10', 'K1: フォルダーの後に \、ジャンクションの後に \@ が付く。 アイコンも見る'),
      @('KD-K2', 'ui/8.10', 'K2: ジャンクション furler_k_appli_junction が、後ろに \@ を付けて出る'),
      @('KD-T1-content', 'ui/8.11 search/6.2', 'T1: 状態の行に Files と出て、候補がファイルだけ'),
      @('KD-T2-content', 'ui/8.11 search/6.2', 'T2: 状態の行に Folders と出て、候補がフォルダーだけ'),
      @('KD-T4', 'search/6.2 search/6.4', 'T4_a、T4_ap: Folders で a、p を入力しても、フォルダーだけ'),
      @('KD-T5', 'search/6.1', 'T5: 閉じて、もう一度表示すると、Files、Folders が出ない'),
      @('KD-O1-content', 'search/5.5', 'O1: フォルダーがすべて先、その後にファイル'),
      @('KD-X', 'actions/3.12 actions/3.13', 'X1〜X4: Ctrl+Alt+E、Ctrl+Alt+O（メモ帳とエクスプローラーを開く）')
    )) {
    Add-Check $m[0] $m[1] $m[2] '見て判断する項目' '手作業の手順書（docs\verification\ui_kind_filter_runbook.md）で確かめる' 'MANUAL'
  }
} finally {
  Complete-UiVerify -Summary @("scan_ms: $ScanMs")
}
