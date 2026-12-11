<#
.SYNOPSIS
  キー割り当ての書式（keybindings-modes の要件 2.3〜2.5、2.8、2.9、2.11、2.14、2.17、2.18）の実機の確認を、自動で行う。
  Furler の起動、設定の差し替え、キー入力、判定、撮影を行う。 項目と期待は tests\gui\README.md の「キー割り当て」。

.DESCRIPTION
  Windows の設定は変えない。 このスクリプトが行うのは、Furler の設定ファイルの差し替えと復元、Furler の起動と終了、キー入力、
  入力欄の読み取り、撮影、記録だけである。 Enter（実行）は送らない。 IME の操作は行わない（手作業の項目は、判定が MANUAL になる）。

  設定: tests\gui\configs\config_keys_{base,a,b,c,d,e}.toml
    base [keys] なし（既定のキー）。 修飾キーの送信の確認と、比較に使う
    a    C-z、C-x、Delete を none
    b    defaults = "basic"、C-j を move_down
    c    defaults = "none"
    d    上書き、重複、不正な指定
    e    ハイフン、仮想キーコード（C--、C-Minus、A--、C-vk:0xE2）
  設定ごとに、Furler を終了して、起動し直す（既定のキーが外れる設定では、F5 で読み直せないため）。

  判定: 入力欄の文字と選択は WM_GETTEXT と EM_GETSEL で、ウィンドウの表示は IsWindowVisible で、警告は furler.log で、スクリプトが判定し、
  checks.csv（PASS、FAIL、MANUAL）に残す。 一覧の選択行など、画像で確かめるものは、image_checks.csv と撮影に残し、
  scripts\check_gui_evidence.py が判定する。

  修飾キー（Ctrl、Alt）の送信は、効くかを最初に確かめ（Ctrl+A でカーソルが先頭へ動くか）、3 つの方法（仮想キー、待ちつき、スキャン コード）
  を順に試す。 どれも効かなければ、Ctrl と Alt の項目は MANUAL になる（手作業の手順書: docs\verification\keybindings_notation_runbook.md）。

  実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 5 分）は、マウスとキーボードに触れない。
  結果は dist\verify\keybindings\<日時>[_<Label>]\ に出る（checks.csv、image_checks.csv、PNG、shots.csv、summary.txt、furler_log.txt）。
  実行の後に、python3 scripts\check_gui_evidence.py <その フォルダー> で、判定を集計する。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 不具合があれば、画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  表示や入力の後、判定や撮影までに待つ時間（ミリ秒）。 既定 800。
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

$Req = 'keybindings-modes'
# 一覧に 60 件が並ぶ検索語（試験の対象 %TEMP%\furler-v2\t の items）。
$Query = 'furler_v2_item'
# キーの仮想キーコード（英字は、大文字の文字コード）。
$Key = @{ A = 0x41; J = 0x4A; K = 0x4B; N = 0x4E; X = 0x58; Z = 0x5A; D2 = 0x32 }

foreach ($c in 'base', 'a', 'b', 'c', 'd', 'e') {
  $f = Join-Path $ProjectDir "tests\gui\configs\config_keys_$c.toml"
  if (-not (Test-Path -LiteralPath $f)) { throw "ケースの設定がない: $f" }
}

# 修飾キーの項目が MANUAL のときの理由。
$ManualMod = 'Ctrl または Alt の送信が効かない（修飾キーの確認 K-P1 が FAIL）。 手作業の手順書で確かめる'

# 警告の ID の列（並べ替えて、カンマでつなぐ）。
function Join-Ids([string[]]$Ids) { (@($Ids) | Sort-Object) -join ',' }

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'keybindings' -Label $Label -SettleMs $SettleMs
try {
  # ---------------- base: 既定のキー。 修飾キーの送信と、比較 ----------------
  Save-Step 'base'
  $itemsDir = Join-Path $env:TEMP 'furler-v2\t\items'
  $itemCount = @(Get-ChildItem -LiteralPath $itemsDir -File -ErrorAction SilentlyContinue).Count
  Test-Check 'K-P0' "$Req/2.5" '試験の対象（%TEMP%\furler-v2\t\items）に 60 件のファイルがある' '60' "$itemCount" ($itemCount -eq 60)
  Restart-Furler 'config_keys_base.toml'
  Reset-Query $Query
  $q = Get-Query
  Test-Check 'K-P2' "$Req/2.5" '検索語の入力が、入力欄に入る' "'$Query'" "'$q'" ($q -eq $Query)
  $modOk = Find-ModifierMethod
  $sel = Get-Selection
  $copiedPath = ''
  # K-P3: 候補のパスを、クリップボードへ入れる機能（copy_path）で、検索結果の中身を読めること。 以降の試験が、この方法を使う。
  if ($modOk) {
    Reset-Query 'furler_v2_item_001'
    $copiedPath = Get-SelectedPathViaClipboard
    $tail = 'furler-v2\t\items\furler_v2_item_001.txt'
    Test-Check 'K-P3' "$Req/2.5" 'Ctrl+Shift+C（copy_path）で、先頭の候補のパスがクリップボードに入る' "...\$tail" "'$copiedPath'" ($copiedPath.EndsWith($tail, [System.StringComparison]::OrdinalIgnoreCase))
  } else {
    Add-Check 'K-P3' "$Req/2.5" 'Ctrl+Shift+C（copy_path）で、先頭の候補のパスがクリップボードに入る' "...\furler-v2\t\items\furler_v2_item_001.txt" $ManualMod 'MANUAL'
  }
  Test-Check 'K-P1' "$Req/2.3" '修飾キーの送信が効く（Ctrl+A で、カーソルが先頭へ動く）' '選択 0,0' ("方法 $script:ModMethod、選択 $($sel[0]),$($sel[1])") $modOk

  $cutWorks = $false
  $undoWorks = $false
  if ($modOk) {
    Reset-Query 'abc'
    Send-Key $VK.Home 1
    Send-Chord $Key.X @($VK.Ctrl)
    $q = Get-Query
    $cutWorks = ($q -eq '')
    Test-Check 'K-A0' "$Req/2.11" '比較: 既定の設定で、Ctrl+X が入力欄の選択を切り取る' "''（空）" "'$q'" $cutWorks
    Reset-Query 'abc'
    $canUndo = Test-EditCanUndo
    Send-Chord $Key.Z @($VK.Ctrl)
    $q = Get-Query
    $undoWorks = ($q -ne 'abc')
    # Ctrl+Z が入力欄で効くかは、Furler の入力欄の実装に依る。 効かないときは、none の確認（K-A1）を、手作業に回す。
    Add-Check 'K-A0z' "$Req/2.11" '比較: 既定の設定で、Ctrl+Z が入力欄の元に戻す操作になる（効かなければ MANUAL）' "'abc' でない" "'$q'（Ctrl+Z の前に、入力欄が元に戻せる状態: $canUndo）" $(if ($undoWorks) { 'PASS' } else { 'MANUAL' })
  } else {
    Add-Check 'K-A0' "$Req/2.11" '比較: 既定の設定で、Ctrl+X が入力欄の選択を切り取る' "''（空）" $ManualMod 'MANUAL'
    Add-Check 'K-A0z' "$Req/2.11" '比較: 既定の設定で、Ctrl+Z が入力欄の元に戻す操作になる' "'abc' でない" $ManualMod 'MANUAL'
  }
  Reset-Query 'abc'
  Send-Key $VK.Home
  Send-Key $VK.Delete
  $q = Get-Query
  $delWorks = ($q -eq 'bc')
  Test-Check 'K-A0d' "$Req/2.11" '比較: 既定の設定で、Delete が先頭の文字を消す' "'bc'" "'$q'" $delWorks

  # ---------------- a: none で、入力欄の標準の編集のキーを遮断 ----------------
  Save-Step 'a'
  Restart-Furler 'config_keys_a.toml'
  $ids = @(Get-LogIds $script:CaseLogStart)
  Test-Check 'K-a0' "$Req/2.4" '設定 a の読み込みで、キー割り当ての警告がない' '(なし)' "($(Join-Ids $ids))" ($ids.Count -eq 0)

  if ($modOk -and $undoWorks) {
    Reset-Query 'abc'
    Send-Chord $Key.Z @($VK.Ctrl)
    $q = Get-Query
    Test-Check 'K-A1' "$Req/2.4" 'none の Ctrl+Z で、入力が元に戻らない' "'abc'" "'$q'" ($q -eq 'abc')
  } else {
    Add-Check 'K-A1' "$Req/2.4" 'none の Ctrl+Z で、入力が元に戻らない' "'abc'" $(if ($modOk) { '既定の設定で Ctrl+Z が効かない（K-A0z）ため、判定できない。 手作業の手順書で確かめる' } else { $ManualMod }) 'MANUAL'
  }
  if ($modOk -and $cutWorks) {
    Reset-Query 'abc'
    Send-Key $VK.Home 1
    $s0 = Get-Selection
    Send-Chord $Key.X @($VK.Ctrl)
    $q = Get-Query
    Test-Check 'K-A2' "$Req/2.4" 'none の Ctrl+X で、選択した文字が切り取られない' "'abc'（選択 0,3 の状態）" "'$q'（切り取り前の選択 $($s0[0]),$($s0[1])）" (($q -eq 'abc') -and ($s0[0] -eq 0) -and ($s0[1] -eq 3))
  } else {
    Add-Check 'K-A2' "$Req/2.4" 'none の Ctrl+X で、選択した文字が切り取られない' "'abc'" $(if ($modOk) { '既定の設定で Ctrl+X が効かない（K-A0）ため、判定できない' } else { $ManualMod }) 'MANUAL'
  }
  if ($modOk) {
    Reset-Query 'abc'
    Send-Chord $Key.A @($VK.Ctrl)
    $s1 = Get-Selection
    Send-Key $VK.Delete
    $q = Get-Query
    Test-Check 'K-A3' "$Req/2.4" 'Ctrl+A（既定）でカーソルが先頭へ動き、none の Delete で文字が消えない' "選択 0,0、文字 'abc'" "選択 $($s1[0]),$($s1[1])、文字 '$q'" (($s1[0] -eq 0) -and ($s1[1] -eq 0) -and ($q -eq 'abc'))
  } else {
    Add-Check 'K-A3' "$Req/2.4" 'Ctrl+A で先頭へ動き、none の Delete で文字が消えない' "選択 0,0、文字 'abc'" $ManualMod 'MANUAL'
  }
  Reset-Query 'abc'
  Send-Key $VK.Delete
  Send-Key $VK.Home
  Send-Key $VK.Delete
  $q = Get-Query
  Test-Check 'K-A3b' "$Req/2.4" 'none の Delete で、先頭の文字が消えない（修飾キーなし）' "'abc'" "'$q'" ($q -eq 'abc')
  Send-Key $VK.End
  Send-Key $VK.Back
  $q = Get-Query
  Test-Check 'K-A4' "$Req/2.11" '遮断していない Backspace で、文字が 1 つ消える' "'ab'" "'$q'" ($q -eq 'ab')
  Add-Check 'K-A5' "$Req/2.14" 'IME の変換中に、none のキー（Delete）が遮断されない' '設定を外した場合と同じ動作' 'IME の操作は自動にしない。 手作業の手順書（a の A5）で確かめる' 'MANUAL'

  # ---------------- b: defaults = basic ----------------
  Save-Step 'b'
  Restart-Furler 'config_keys_b.toml'
  $ids = @(Get-LogIds $script:CaseLogStart)
  Test-Check 'K-b0' "$Req/2.5" '設定 b の読み込みで、キー割り当ての警告がない' '(なし)' "($(Join-Ids $ids))" ($ids.Count -eq 0)
  Reset-Query $Query
  Save-Shot 'b_base'
  Send-Key $VK.Down; Save-Shot 'b_down1'
  Send-Key $VK.Down; Save-Shot 'b_down2'
  Send-Key $VK.Up; Save-Shot 'b_up1'
  Send-Key $VK.PageDown; Save-Shot 'b_pgdn'
  Send-Key $VK.PageUp; Save-Shot 'b_pgup'
  Add-ImageCheck 'K-B1-down1' "$Req/2.5" 'basic: ↓ で選択が 1 行下へ' 'row_delta' 'b_base' 'b_down1' '1'
  Add-ImageCheck 'K-B1-down2' "$Req/2.5" 'basic: ↓ で、さらに 1 行下へ' 'row_delta' 'b_down1' 'b_down2' '1'
  Add-ImageCheck 'K-B1-up1' "$Req/2.5" 'basic: ↑ で 1 行上へ' 'row_delta' 'b_down2' 'b_up1' '-1'
  Add-ImageCheck 'K-B1-pgdn' "$Req/2.5" 'basic: PageDown で選択が動く' 'diff' 'b_up1' 'b_pgdn' 'diff'
  Add-ImageCheck 'K-B1-pgup' "$Req/2.5" 'basic: PageUp で選択が動く' 'diff' 'b_pgdn' 'b_pgup' 'diff'
  Reset-Query 'abc'
  Send-Key $VK.Left
  $s = Get-Selection
  Test-Check 'K-B1-left' "$Req/2.5" 'basic: ← で、入力欄のカーソルが 1 文字左へ' '2,2' "$($s[0]),$($s[1])" (($s[0] -eq 2) -and ($s[1] -eq 2))
  Send-Key $VK.Right
  $s = Get-Selection
  Test-Check 'K-B1-right' "$Req/2.5" 'basic: → で、入力欄のカーソルが 1 文字右へ' '3,3' "$($s[0]),$($s[1])" (($s[0] -eq 3) -and ($s[1] -eq 3))
  Reset-Query $Query
  Save-Shot 'b2_base'
  Send-Key $VK.F2; Save-Shot 'b2_f2'
  Send-Key $VK.F3; Save-Shot 'b2_f3'
  Send-Key $VK.Tab; Save-Shot 'b2_tab'
  Add-ImageCheck 'K-B2-f2' "$Req/2.5" 'basic: F2（次の検索方法）が外れている' 'same' 'b2_base' 'b2_f2' 'same'
  Add-ImageCheck 'K-B2-f3' "$Req/2.5" 'basic: F3（次のインデックス）が外れている' 'same' 'b2_base' 'b2_f3' 'same'
  Add-ImageCheck 'K-B2-tab' "$Req/2.5" 'basic: Tab（引数入力のモード）が外れている' 'same' 'b2_base' 'b2_tab' 'same'
  if ($modOk) {
    Send-Chord $Key.N @($VK.Ctrl); Save-Shot 'b2_cn'
    Send-Chord $Key.D2 @($VK.Alt); Save-Shot 'b2_a2'
    Add-ImageCheck 'K-B2-cn' "$Req/2.5" 'basic: Ctrl+N（既定の move_down）が外れている' 'same' 'b2_base' 'b2_cn' 'same'
    Add-ImageCheck 'K-B2-a2' "$Req/2.5" 'basic: Alt+2（index_2）が外れている' 'same' 'b2_base' 'b2_a2' 'same'
    Send-Chord $Key.J @($VK.Ctrl); Save-Shot 'b3_cj'
    Add-ImageCheck 'K-B3' "$Req/2.5" 'basic に足した Ctrl+J（move_down）で 1 行下へ' 'row_delta' 'b2_base' 'b3_cj' '1'
  } else {
    foreach ($id in 'K-B2-cn', 'K-B2-a2', 'K-B3') { Add-Check $id "$Req/2.5" 'Ctrl または Alt の項目' '-' $ManualMod 'MANUAL' }
  }
  Send-Key $VK.Escape
  $closed = Wait-Until { -not [FurlerUi]::IsWindowVisible((Get-FurlerWindow)) } 3000
  Test-Check 'K-B1-esc' "$Req/2.5" 'basic: Esc（close_window）でウィンドウが閉じる' '閉じる' $(if ($closed) { '閉じた' } else { '閉じない' }) $closed

  # ---------------- c: defaults = none ----------------
  Save-Step 'c'
  Restart-Furler 'config_keys_c.toml'
  $ids = @(Get-LogIds $script:CaseLogStart)
  Test-Check 'K-C1' "$Req/2.18" 'defaults = "none" で、execute にキーがない警告が 1 件' 'keys.no_execute' "($(Join-Ids $ids))" ((Join-Ids $ids) -eq 'keys.no_execute')
  Reset-Query $Query
  Save-Shot 'c_base'
  Send-Key $VK.Down; Save-Shot 'c_down'
  Add-ImageCheck 'K-C2-down' "$Req/2.5" 'none: ↓ で、一覧の選択が動かない' 'same' 'c_base' 'c_down' 'same'
  Reset-Query 'abc'
  Send-Key $VK.Left
  $s = Get-Selection
  Test-Check 'K-C3' "$Req/2.11" 'none: ← は、入力欄の標準の編集に渡り、カーソルが 1 文字左へ動く' '2,2' "$($s[0]),$($s[1])" (($s[0] -eq 2) -and ($s[1] -eq 2))
  Send-Key $VK.Escape
  Start-Sleep -Milliseconds $SettleMs
  $visible = [FurlerUi]::IsWindowVisible((Get-FurlerWindow))
  Test-Check 'K-C2-esc' "$Req/2.5" 'none: Esc でウィンドウが閉じない' '表示のまま' $(if ($visible) { '表示のまま' } else { '閉じた' }) $visible

  # ---------------- d: 上書き、重複、不正な指定 ----------------
  Save-Step 'd'
  Restart-Furler 'config_keys_d.toml'
  $ids = @(Get-LogIds $script:CaseLogStart)
  $expectIds = 'keys.action_unknown,keys.chord_invalid,keys.duplicate,keys.printable_only'
  Test-Check 'K-D1' "$Req/2.8" '警告が、重複、不正なキー、未知の機能名、文字だけのキーの 4 種類（各 1 件）。 C-n の上書きと C-z の重複の警告はない' $expectIds "($(Join-Ids $ids))" ((Join-Ids $ids) -eq $expectIds)
  Reset-Query 'a'
  $q = Get-Query
  Test-Check 'K-D6' "$Req/2.17" '文字だけのキー（a）の指定が無視され、a が入力される' "'a'" "'$q'" ($q -eq 'a')
  if ($modOk) {
    Reset-Query $Query
    Save-Shot 'd_base'
    Send-Chord $Key.N @($VK.Ctrl); Save-Shot 'd_cn'
    Send-Key $VK.Down; Save-Shot 'd_down'
    Add-ImageCheck 'K-D2-toggle' "$Req/2.5" 'C-n を toggle_select に上書き: 一覧の表示が変わる（選択の切り替え）' 'diff' 'd_base' 'd_cn' 'diff'
    Add-ImageCheck 'K-D2-down' "$Req/2.5" 'C-n の上書きの後も、Down（既定）で 1 行下へ' 'row_delta' 'd_cn' 'd_down' '1'
    Reset-Query $Query
    Save-Shot 'd3_base'
    Send-Chord $Key.K @($VK.Ctrl); Save-Shot 'd3_ck'
    Add-ImageCheck 'K-D3' "$Req/2.9" '値が異なる重複（C-k、C-K）は、どちらも無視される（Ctrl+K で何も起きない）' 'same' 'd3_base' 'd3_ck' 'same'
    Reset-Query 'abc'
    Send-Chord $Key.Z @($VK.Ctrl)
    $q = Get-Query
    Test-Check 'K-D4' "$Req/2.9" '値が同じ重複（C-z、C-Z）は 1 つになり、none で遮断される' "'abc'" "'$q'" ($q -eq 'abc')
    Reset-Query 'abc'
    Send-Chord $Key.A @($VK.Ctrl)
    $s = Get-Selection
    Test-Check 'K-D5' "$Req/2.8" '不正な指定（Ctrl+A の + 形式）は無視され、既定の C-a（先頭へ）が残る' '0,0' "$($s[0]),$($s[1])" (($s[0] -eq 0) -and ($s[1] -eq 0))
  } else {
    foreach ($id in 'K-D2-toggle', 'K-D2-down', 'K-D3', 'K-D4', 'K-D5') { Add-Check $id "$Req/2.5" 'Ctrl の項目' '-' $ManualMod 'MANUAL' }
  }

  # ---------------- e: ハイフン、仮想キーコード ----------------
  Save-Step 'e'
  Restart-Furler 'config_keys_e.toml'
  $ids = @(Get-LogIds $script:CaseLogStart)
  Test-Check 'K-E1' "$Req/2.3" 'C-- と C-Minus（同じキー、同じ値）で、キー割り当ての警告がない' '(なし)' "($(Join-Ids $ids))" ($ids.Count -eq 0)
  if ($modOk) {
    Reset-Query $Query
    Save-Shot 'e_base'
    Send-Chord $VK.Minus @($VK.Ctrl); Save-Shot 'e_cminus'
    Send-Chord $VK.Minus @($VK.Alt); Save-Shot 'e_aminus'
    Send-Chord $VK.Oem102 @($VK.Ctrl); Save-Shot 'e_cro'
    Add-ImageCheck 'K-E2' "$Req/2.3" 'Ctrl+-（C--、C-Minus）で 1 行下へ' 'row_delta' 'e_base' 'e_cminus' '1'
    Add-ImageCheck 'K-E3' "$Req/2.3" 'Alt+-（A--）で 1 行上へ' 'row_delta' 'e_cminus' 'e_aminus' '-1'
    Add-ImageCheck 'K-E4' "$Req/2.3" 'Ctrl+（仮想キー 0xE2）（C-vk:0xE2）で 1 行下へ' 'row_delta' 'e_aminus' 'e_cro' '1'
  } else {
    foreach ($id in 'K-E2', 'K-E3', 'K-E4') { Add-Check $id "$Req/2.3" 'Ctrl または Alt の項目' '-' $ManualMod 'MANUAL' }
  }
  Hide-Furler
}
finally {
  Complete-UiVerify -Summary @("modifier_method: $script:ModMethod")
}
Write-Info '次に、python3 scripts\check_gui_evidence.py で、判定を集計する（出力先は、上の「記録:」の行）。'
