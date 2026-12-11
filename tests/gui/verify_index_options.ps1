<#
.SYNOPSIS
  索引の対象のオプション（隠し、システム、リンクを辿る、存在しないディレクトリ、短い名前、除外。 path-rules 4.2〜4.5、5.3、6.3、3.5）の
  実機の確認を、自動で行う。 手順と期待は tests\gui\README.md の「索引の対象のオプション」。

.DESCRIPTION
  試験データ（%TEMP%\furler-v2\p）を作り、設定（tests\gui\configs\config_pr_{a,b,c,d,e}.toml）ごとに Furler を起動し直して、
  ファイル名を検索し、先頭の候補のパスを、クリップボード（copy_path。 Ctrl+Shift+C）で読んで、「ある」「ない」を判定する。
  アプリケーションは起動しない。 Enter は送らない。 試験データは、終わりに消す（リンクを先に外す）。

  判定: checks.csv（PASS、FAIL、MANUAL）。 python3 scripts\check_gui_evidence.py <出力先> で集計する。
  実行中、クリップボードの内容が上書きされる。 Windows の設定は変えない。 Furler の設定は、退避して、終わりに戻す。
  実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 3 分）は、マウスとキーボードに触れない。
  結果は dist\verify\index_options\<日時>[_<Label>]\ に出る。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 不具合があれば、画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  入力の後、判定までに待つ時間（ミリ秒）。 既定 800。
.PARAMETER ScanMs
  起動の後、索引の作成（走査）を待つ時間（ミリ秒）。 既定 3000。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(100, 10000)][int]$SettleMs = 800,
  [ValidateRange(500, 60000)][int]$ScanMs = 3000
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')

$Req = 'path-rules'
# 項目ごとの要件の番号（Test-Indexed の判定に使う）。
$ReqOf = @{
  'IX-A-normal' = "$Req/4.2"; 'IX-A-hidden' = "$Req/4.2"; 'IX-A-inside' = "$Req/4.2"; 'IX-A-deep' = "$Req/4.1"
  'IX-A-git' = "$Req/3.2"; 'IX-A-system' = "$Req/4.3"; 'IX-A-link' = "$Req/4.4"
  'IX-B-normal' = "$Req/4.2"; 'IX-B-hidden' = "$Req/4.2"; 'IX-B-inside' = "$Req/4.2"; 'IX-B-system' = "$Req/4.3"
  'IX-B-deep' = "$Req/4.1"; 'IX-B-git' = "$Req/3.2"; 'IX-B-link' = "$Req/4.4 $Req/4.5"
  'IX-C-others' = "$Req/5.3"; 'IX-D-short' = "$Req/6.3"; 'IX-E-normal' = "$Req/3.3"; 'IX-E-git' = "$Req/3.3 $Req/3.5"
}
$ManualMod = 'Ctrl または Shift の送信が効かない（K-P1 と同じ確認が FAIL）。 手作業で確かめる'

foreach ($c in 'a', 'b', 'c', 'd', 'e') {
  $f = Join-Path $ProjectDir "tests\gui\configs\config_pr_$c.toml"
  if (-not (Test-Path -LiteralPath $f)) { throw "ケースの設定がない: $f" }
}

# ファイル名（拡張子なし）を検索し、先頭の候補のパスがあるか（$true）、ないか（$false）を判定する。 ある場合は、末尾が名前と一致すること。
function Test-Indexed([string]$Id, [string]$What, [string]$Name, [bool]$Expected) {
  $expect = if ($Expected) { "$Name.txt が見つかる" } else { "$Name.txt が見つからない" }
  if (-not $script:ModOk) {
    Add-Check $Id $ReqOf[$Id] $What $expect $ManualMod 'MANUAL'
    return
  }
  Reset-Query $Name
  $path = Get-SelectedPathViaClipboard
  $found = $path.EndsWith("\$Name.txt", [System.StringComparison]::OrdinalIgnoreCase)
  $ok = if ($Expected) { $found } else { $path -eq '' }
  Test-Check $Id $ReqOf[$Id] $What $expect "先頭の候補: '$path'" $ok
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'index_options' -Label $Label -SettleMs $SettleMs -LocalPatterns @('idx_*.snap')
Remove-GuiIndexData
$shortPath = New-GuiIndexData
$base = Get-GuiIndexRoot
$env:FURLER_PR_SHORT = if ($shortPath) { $shortPath } else { Join-Path $base 'short8\Long Folder Name With Spaces' }
try {
  $hiddenOk = ((Get-Item -LiteralPath (Join-Path $base 'root\pr_hidden.txt') -Force).Attributes -band [IO.FileAttributes]::Hidden) -ne 0
  $systemOk = ((Get-Item -LiteralPath (Join-Path $base 'root\pr_system.txt') -Force).Attributes -band [IO.FileAttributes]::System) -ne 0
  Test-Check 'IX-P0' "$Req/4.2" '前提: 試験データの、隠し、システムの属性が付いている' '隠し、システムとも付く' "隠し: $hiddenOk、システム: $systemOk" ($hiddenOk -and $systemOk)

  # ---------------- a: 既定のオプション ----------------
  Save-Step 'a'
  Restart-Furler 'config_pr_a.toml' $ScanMs
  $script:ModOk = Find-ModifierMethod
  Test-Check 'IX-P1' "$Req/4.2" '前提: 修飾キーの送信が効く（Ctrl+A でカーソルが先頭へ動く）' '選択 0,0' ("方法 $script:ModMethod") $script:ModOk
  Test-Indexed 'IX-A-normal' 'a: 通常のファイルが対象' 'pr_normal' $true
  Test-Indexed 'IX-A-hidden' 'a: 隠しファイルが対象（既定）' 'pr_hidden' $true
  Test-Indexed 'IX-A-inside' 'a: 隠しフォルダーの中のファイルが対象（既定）' 'pr_inside' $true
  Test-Indexed 'IX-A-deep' 'a: サブフォルダーの中のファイルが対象（再帰。 既定）' 'pr_deep' $true
  Test-Indexed 'IX-A-git' 'a: .git の中のファイルが対象（除外しない）' 'pr_gitfile' $true
  Test-Indexed 'IX-A-system' 'a: システム ファイルは対象外（既定）' 'pr_system' $false
  Test-Indexed 'IX-A-link' 'a: ジャンクションの先のファイルは対象外（辿らない。 既定）' 'pr_target' $false

  # ---------------- b: 隠しを対象外、システムを対象、リンクを辿る ----------------
  Save-Step 'b'
  Restart-Furler 'config_pr_b.toml' $ScanMs
  Test-Indexed 'IX-B-normal' 'b: 通常のファイルが対象' 'pr_normal' $true
  Test-Indexed 'IX-B-hidden' 'b: 隠しファイルは対象外' 'pr_hidden' $false
  Test-Indexed 'IX-B-inside' 'b: 隠しフォルダーの中のファイルは対象外' 'pr_inside' $false
  Test-Indexed 'IX-B-system' 'b: システム ファイルが対象' 'pr_system' $true
  Test-Indexed 'IX-B-deep' 'b: サブフォルダーの中のファイルが対象' 'pr_deep' $true
  Test-Indexed 'IX-B-git' 'b: .git の中のファイルが対象' 'pr_gitfile' $true
  # 循環するリンク（back）を辿っても、走査が終わり、リンクの先が見つかる（無限に続かない。 4.5）。
  Test-Indexed 'IX-B-link' 'b: ジャンクションの先のファイルが対象（辿る）。 循環があっても、走査が終わる' 'pr_target' $true
  Add-Check 'IX-B-cycle-warn' "$Req/4.5" 'b: 循環を打ち切ったとき、警告が出る' '警告が出る' '警告の表示は、画面で確かめる（手作業の手順書。 警告の ID が、ログから特定できない）' 'MANUAL'

  # ---------------- c: 存在しないディレクトリ ----------------
  Save-Step 'c'
  Restart-Furler 'config_pr_c.toml' $ScanMs
  $ids = @(Get-LogIds $script:CaseLogStart @('rules.'))
  $missing = @($ids | Where-Object { $_ -eq 'rules.dir_missing' }).Count
  Test-Check 'IX-C-warn' "$Req/5.3" 'c: 存在しないディレクトリで、警告 rules.dir_missing が出る' '1 件' "$missing 件" ($missing -eq 1)
  Test-Indexed 'IX-C-others' 'c: 存在しないディレクトリがあっても、他の定義が使われる' 'pr_normal' $true

  # ---------------- d: 短い名前（8.3） ----------------
  Save-Step 'd'
  Restart-Furler 'config_pr_d.toml' $ScanMs
  if ($shortPath) {
    Test-Indexed 'IX-D-short' 'd: 8.3 形式の短い名前で指定しても、ファイルが見つかる' 'pr_short' $true
  } else {
    Add-Check 'IX-D-short' "$Req/6.3" 'd: 8.3 形式の短い名前で指定しても、ファイルが見つかる' 'pr_short.txt が見つかる' 'この環境では、8.3 名を取得できない（8.3 名が無効なボリューム）。 判定しない' 'MANUAL'
  }

  # ---------------- e: .git を除外 ----------------
  Save-Step 'e'
  Restart-Furler 'config_pr_e.toml' $ScanMs
  Test-Indexed 'IX-E-normal' 'e: 除外していないファイルが対象' 'pr_normal' $true
  Test-Indexed 'IX-E-git' 'e: 除外した .git の中のファイルは対象外' 'pr_gitfile' $false
  Hide-Furler
} finally {
  Remove-Item Env:\FURLER_PR_SHORT -ErrorAction SilentlyContinue
  Remove-GuiIndexData
  Complete-UiVerify -Summary @("short_path: $(if ($shortPath) { 'あり' } else { 'なし' })")
}
Write-Info '次に、python3 scripts\check_gui_evidence.py で、判定を集計する（出力先は、上の「記録:」の行）。'
