<#
.SYNOPSIS
  文字の装飾（ui 14）の実機の確認のうち、Furler の操作と撮影を自動で行う。 手順と期待は docs\verification\ui_decor_runbook.md。

.DESCRIPTION
  Windows の設定（テーマ、表示倍率、ハイ コントラスト）は変えない。 このスクリプトが行うのは、Furler の設定ファイルの差し替え、
  Furler の起動と表示、キー入力、撮影、後始末だけである。 共通の処理は tests\gui\verify_ui_lib.ps1 にある。

  設定: tests\gui\configs\config_decor_<記号>.toml（インデックス Kinds だけ。 試験データ %TEMP%\furler-v2\ui\kinds）
    a  基準: 既定の装飾（拡張子の下線）だけ
    b  規則: 拡張子を太字で青、フォルダーを斜体、ジャンクションを取り消し線
    g、i  斜体の右端（g: すべて斜体。 i: g に、名前の後ろの空白）
    h  b から、拡張子の色の指定を除く
    c  [ui.list] default_decoration = false（拡張子の下線は、補いで付く。 警告 ui.ext_plain_restored が 1 回）
    d  default_decoration = false、allow_plain_extension = true（補わない。 警告なし）
    e  検索語に一致した部分を、太字、下線、赤にする
    f  ラベル Run: を、太字、下線、赤にする

  撮影（<名前>.png）と判定:
    A   a で、検索語 furler_k                  基準
    B   b に再読み込み、同じ検索語             A から変わる（規則が効く）                          DC-B-diff
    A2  a に戻して再読み込み                   A と同じ（再読み込みで、規則が外れる）              DC-R-same
    C   c に再読み込み                         A と同じ（補いで、拡張子の下線が残る）              DC-N-same、DC-N-log（警告 1 回）
    D   d に再読み込み                         A から変わる（拡張子の下線がなくなる）              DC-P-diff、DC-P-log（警告なし）
    E0  a で、検索語 k_a                       基準（検索語に一致した部分）
    E   e に再読み込み、同じ検索語             E0 から変わる（一致した部分の装飾）                  DC-H-diff
    F0  a で、F4（実行のモード）               基準（ラベル Run:）
    F1  f に再読み込み、F4                     F0 から変わる（ラベルの装飾）                        DC-L-diff
    G1  g（すべて斜体）                         G2 と同じ（斜体の右端が欠けない）                    DC-I-same
    G2  i（g に、名前の後ろの空白）
    H0  a で、F3（Apps）、furler_runapp、Tab    基準（ラベル Args:）
    H1  f で、同じ操作                               H0 から変わる（ラベルの装飾。 Args と Run は別）      DC-ARGS
    HC1 b、HC2 h（拡張子の色の指定がない）      通常: 変わる。 ハイ コントラスト: 同じ               DC-HC

  ハイ コントラストの確認は、利用者が Windows で有効にしてから、もう一度実行する（-Label hc。 スクリプトは、設定を変えない）。
  自動にしない項目（見て判断する）: 字形、選択した行の色、太字と斜体の幅、背景の素材の上の描画。
  手順書のとおり、手作業で行う。 Enter（実行）は送らない。

  実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 1 分）は、マウスとキーボードに触れない。
  結果は dist\verify\ui_decor\<日時>[_<Label>]\ に出る。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 初回の実行で不具合があれば、
     画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  キー入力と再読み込みの後、撮影までに待つ時間（ミリ秒）。 既定 1000。
.PARAMETER ScanMs
  起動の後、走査を待つ時間（ミリ秒）。 既定 8000。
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

# 設定を置いて再読み込みし、検索語を入れ直して、撮影する。 再読み込みの前に、ログの位置を残す（警告の数を読むため）。
function Switch-AndShot([string]$CaseFile, [string]$Query, [string]$Step) {
  Set-Case $CaseFile
  $script:StepLogStart = Get-LogLength
  Invoke-Reload -WaitMs $SettleMs
  Clear-Query
  if ($Query) { Send-Text $Query }
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot $Step 'furler'
}

# 直前の Switch-AndShot の後に、ログへ増えた ui.ext_plain_restored の数。
function Get-RestoredCount {
  @(Get-LogIds $script:StepLogStart @('ui.ext_plain_restored') | Where-Object { $_ -eq 'ui.ext_plain_restored' }).Count
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'ui_decor' -Label $Label -SettleMs $SettleMs
try {
  $query = 'furler_k'
  Write-Info '[A] a で起動する（基準）'
  Set-Case 'config_decor_a.toml'
  Start-Furler -StartupMs $ScanMs
  Clear-Query
  Send-Text $query
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'A' 'furler'

  Write-Info '[B] b（規則）に再読み込みする'
  Switch-AndShot 'config_decor_b.toml' $query 'B'
  Write-Info '[A2] a に戻す'
  Switch-AndShot 'config_decor_a.toml' $query 'A2'

  Write-Info '[C] c（defaults = none）。 補いで拡張子の下線が残り、警告が 1 回出る'
  Switch-AndShot 'config_decor_c.toml' $query 'C'
  $restoredC = Get-RestoredCount
  Write-Info '[D] d（allow_plain_extension）。 補わない'
  Switch-AndShot 'config_decor_d.toml' $query 'D'
  $restoredD = Get-RestoredCount

  Write-Info '[E] 検索語に一致した部分'
  Switch-AndShot 'config_decor_a.toml' 'k_a' 'E0'
  Switch-AndShot 'config_decor_e.toml' 'k_a' 'E'

  Write-Info '[F] ラベル Run:'
  Switch-AndShot 'config_decor_a.toml' '' 'F0_normal'
  Send-Key $VK.F4
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'F0' 'furler'
  Send-Key $VK.F4
  Switch-AndShot 'config_decor_f.toml' '' 'F1_normal'
  Send-Key $VK.F4
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'F1' 'furler'
  Send-Key $VK.F4

  Write-Info '[G] 斜体の右端が、切り取りで欠けない'
  Switch-AndShot 'config_decor_g.toml' '' 'G1'
  Switch-AndShot 'config_decor_i.toml' '' 'G2'

  Write-Info '[H] Args: のラベル（Tab で、引数入力のモード。 F3 で Apps に切り替え、exe を選ぶ）'
  # Tab は、引数を受け取れる項目（exe、com）が 1 件選ばれているときだけ効く（Kinds は txt だけ）。 再読み込みは、既定のインデックス
  # （Kinds）に戻すため、再読み込みのたびに、F3 で Apps に切り替える。 引数入力のモードの Escape は、ウィンドウを閉じず、通常のモードに戻る。
  $argsQuery = 'furler_runapp'
  Switch-AndShot 'config_decor_a.toml' '' 'H0_normal'
  Send-Key $VK.F3
  Clear-Query
  Send-Text $argsQuery
  Start-Sleep -Milliseconds $SettleMs
  Send-Key $VK.Tab
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'H0' 'furler'
  Send-Key $VK.Escape
  Switch-AndShot 'config_decor_f.toml' '' 'H1_normal'
  Send-Key $VK.F3
  Clear-Query
  Send-Text $argsQuery
  Start-Sleep -Milliseconds $SettleMs
  Send-Key $VK.Tab
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'H1' 'furler'
  Send-Key $VK.Escape

  Write-Info '[HC] 固定の色（b と、色の指定を除いた h）'
  Switch-AndShot 'config_decor_b.toml' $query 'HC1'
  Switch-AndShot 'config_decor_h.toml' $query 'HC2'
  $highContrast = [System.Windows.Forms.SystemInformation]::HighContrast
  Hide-Furler

  # ---- 項目の判定（tests\gui\README.md の「文字の装飾」。 一覧の中身は、試験データで決まるが、撮影どうしの関係で判定する） ----
  Add-ImageCheck 'DC-B-diff' 'ui/14.1' '規則（b）で、一覧が基準 A から変わる' 'diff_list' 'A' 'B' 'diff'
  Add-ImageCheck 'DC-R-same' 'ui/14.15' '基準（a）に戻して再読み込みすると、一覧が A と同じになる' 'same_list' 'A' 'A2' 'same'
  Add-ImageCheck 'DC-N-same' 'ui/14.10' 'defaults = none でも、補いで拡張子の下線が付き、一覧が A と同じになる' 'same_list' 'A' 'C' 'same'
  Test-Check 'DC-N-log' 'ui/14.10' 'defaults = none で、警告 ui.ext_plain_restored が、再読み込みごとに 1 回出る' '1' "$restoredC" ($restoredC -eq 1)
  Add-ImageCheck 'DC-P-diff' 'ui/14.11' 'allow_plain_extension で補わず、拡張子の下線がなくなり、一覧が A から変わる' 'diff_list' 'A' 'D' 'diff'
  Test-Check 'DC-P-log' 'ui/14.11' 'allow_plain_extension では、警告 ui.ext_plain_restored が出ない' '0' "$restoredD" ($restoredD -eq 0)
  Add-ImageCheck 'DC-H-diff' 'ui/14.6' '検索語に一致した部分の規則（e）で、一覧が E0 から変わる' 'diff_list' 'E0' 'E' 'diff'
  Add-ImageCheck 'DC-L-diff' 'ui/14.12' 'ラベル Run: の装飾（f）で、入力欄が F0 から変わる' 'diff_input' 'F0' 'F1' 'diff'
  Add-ImageCheck 'DC-I-same' 'ui/14.13' '名前の後ろの空白の有無で、斜体の右端が欠けず、一覧が同じになる' 'same_list' 'G1' 'G2' 'same'
  Add-ImageCheck 'DC-ARGS' 'ui/14.12' 'ラベル Args: の装飾（f の共通の指定。 Run: とは別）で、入力欄が H0 から変わる' 'diff_input' 'H0' 'H1' 'diff'
  if ($highContrast) {
    Add-ImageCheck 'DC-HC' 'ui/14.16' 'ハイ コントラスト: 固定の色を使わず、色の指定の有無で、一覧が同じになる' 'same_list' 'HC1' 'HC2' 'same'
  } else {
    Add-ImageCheck 'DC-HC' 'ui/14.7' '通常: 固定の色が効き、色の指定の有無で、一覧が変わる（ハイ コントラストの確認は、Windows で有効にして、もう一度実行する）' 'diff_list' 'HC1' 'HC2' 'diff'
  }
  foreach ($m in @(
      @('DC-LOOK', 'B: 拡張子が太字の青、フォルダーが斜体、ジャンクションが取り消し線。 字形と読みやすさ'),
      @('DC-SEL', 'B: 現在の行（選択した行）の拡張子の色が、選択の文字色になる。 太字は反映される'),
      @('DC-WIDTH', '太字と斜体の桁の揃い（文字が重ならない）。 背景の素材の上の取り消し線と下線')
    )) {
    Add-Check $m[0] 'ui/14' $m[1] '見て判断する項目' '手作業の手順書（docs\verification\ui_decor_runbook.md）で確かめる' 'MANUAL'
  }
} finally {
  Complete-UiVerify -Summary @("scan_ms: $ScanMs")
}
