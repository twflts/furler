<#
.SYNOPSIS
  設定の再読み込み（F5）の修正（BUG-07、OPT-01）の実機の確認を、自動で行う。 共通の処理は tests\gui\verify_ui_lib.ps1。

.DESCRIPTION
  BUG-07: 起動時に [ui] icons = false だった場合に、再読み込みで true にしても、アイコンが出なかった。
  OPT-01: 再読み込みのたびに、すべてのインデックスを保存、復元、走査し直していた。 修正の後は、定義が変わらない
          インデックスは、メモリのデータを引き継ぎ、スナップショット（%LOCALAPPDATA%\Furler\idx_*.snap）を書かない。

  設定（tests\gui\configs\config_reload_<記号>.toml。 インデックスとホットキーは、ドッグフーディング用の設定と同じ）:
    a  icons = false
    b  icons = true（既定）
    c  b に、インデックス Extra（%TEMP%\furler-v2\ui\apps）を足す
    d  b の Apps から %TEMP%\furler-v2\ui\apps\*.exe を外す（Apps の定義が変わる。 Extra はない）
  試験データ: %TEMP%\furler-v2\ui（tests\gui\gui_testdata.ps1 が作る）。 apps に furler_runapp.exe がある。 apps2\furler_locked は、
  このスクリプトが、実行の間だけ、読めなくする（走査の警告 scan.access_denied を出すため。 終わりに、必ず戻す）。

  手順と期待（撮影は <手順>.png、スナップショットの一覧は files.csv の <手順>）:
    R1  a で起動し、a を入力する                  → アイコンなし
    R2  b にして F5、a を入力する                  → アイコンが出る（BUG-07）。 Apps のスナップショットの更新日時は、R1 と同じ
    R3  a にして F5、a を入力する                  → アイコンが消える。 更新日時は同じ
    R4  b にして F5、a を入力する                  → アイコンが出る。 更新日時は同じ
    R5  c にして F5、furler_runapp を入力する（Apps）    → 見つかる。 Apps は走査し直さない（OPT-01）
        F3 で Extra にし、furler_runapp を入力する      → 見つかる（Extra の走査）
    R6  d にして F5、furler_runapp を入力する（Apps）    → 見つからない（Apps の走査し直し）。 Extra のスナップショットは、
                                                    保存されていれば消える（index/6.8）
    R7  b にして F5、furler_runapp を入力する（Apps）    → 見つかる（Apps の走査し直し）

  OPT-01 の判定は、ログ（furler_log.txt）で行う。 走査の警告 scan.access_denied は、Apps を走査するたびに出る。
  定義が変わらない R2〜R5 では出ず、定義が変わる R6、R7 で出る。 スナップショットの更新日時は、定義が変わった
  インデックスの保存が試験の時間内に起きないため、判定に使えない（2026-11-30 の実行）。

  Windows の設定は変えない。 Furler の設定と、スナップショット（idx_*.snap）は、出力先に退避し、終わりに戻す。
  実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 1 分半）は、マウスとキーボードに触れない。
  結果は dist\verify\ui_reload\<日時>[_<Label>]\ に出る。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 初回の実行で不具合があれば、
     画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  表示、再読み込み、入力の後、撮影までに待つ時間（ミリ秒）。 既定 1000（アイコンの取得を待つため、外観より長い）。
.PARAMETER ScanMs
  インデックスの定義が変わる再読み込み（R5、R6、R7）の後、走査を待つ時間（ミリ秒）。 走査の終わりを外から知る手段が
  ないため、固定にする。 既定 8000。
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

# 再読み込みの後、検索語を入れ直して撮る（再読み込みで、一覧が空になるため）。
function Search-AndShot([string]$Step, [string]$Query) {
  Clear-Query
  Send-Text $Query
  Save-Shot $Step 'furler'
}

# 位置より後の、走査の警告 scan.access_denied の件数（Apps を走査し直したときに出る。 利用者の環境の、読めないフォルダーによる）。
function Get-ScanDeniedCount([long]$Offset) {
  @(Get-LogIds $Offset @('scan.') | Where-Object { $_ -eq 'scan.access_denied' }).Count
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'ui_reload' -Label $Label -SettleMs $SettleMs -LocalPatterns @('idx_*.snap')
$lockedDir = Join-Path (Join-Path (Get-GuiUiRoot) 'apps2') 'furler_locked'
if (-not (Test-Path -LiteralPath $lockedDir)) { New-GuiDir $lockedDir }
# 前回の実行が途中で止まった場合に備え、先に外してから、読めなくする（外せたことと、読めなくなったことを、項目で判定する）。
Unlock-GuiFolder $lockedDir
$wasReadable = -not (Test-GuiFolderDenied $lockedDir)
Lock-GuiFolder $lockedDir
$isDenied = Test-GuiFolderDenied $lockedDir
try {
  Write-Info '[R1] a: icons = false で起動'
  Set-Case 'config_reload_a.toml'
  Start-Furler -StartupMs $ScanMs
  Save-FileList 'R1' 'idx_*.snap'
  Search-AndShot 'R1' 'a'

  Write-Info '[R2] b: icons = true に再読み込み'
  $logR2 = Get-LogLength
  Set-Case 'config_reload_b.toml'; Invoke-Reload
  Search-AndShot 'R2' 'a'
  Save-FileList 'R2' 'idx_*.snap'

  Write-Info '[R3] a: icons = false に再読み込み'
  Set-Case 'config_reload_a.toml'; Invoke-Reload
  Search-AndShot 'R3' 'a'
  Save-FileList 'R3' 'idx_*.snap'

  Write-Info '[R4] b: icons = true に再読み込み'
  Set-Case 'config_reload_b.toml'; Invoke-Reload
  Search-AndShot 'R4' 'a'
  Save-FileList 'R4' 'idx_*.snap'

  Write-Info '[R5] c: インデックス Extra を足す'
  Set-Case 'config_reload_c.toml'; Invoke-Reload -WaitMs $ScanMs
  Search-AndShot 'R5_apps' 'furler_runapp'
  Send-Key $VK.F3; Start-Sleep -Milliseconds $SettleMs
  Search-AndShot 'R5_extra' 'furler_runapp'
  Save-FileList 'R5' 'idx_*.snap'

  # R2〜R5 の間に増えたログ（定義が変わらない再読み込み。 Apps を走査し直さない）。
  $deniedUnchanged = Get-ScanDeniedCount $logR2

  Write-Info '[R6] d: Apps の定義を変え、Extra を外す'
  $logR6 = Get-LogLength
  Set-Case 'config_reload_d.toml'; Invoke-Reload -WaitMs $ScanMs
  Search-AndShot 'R6' 'furler_runapp'
  Save-FileList 'R6' 'idx_*.snap'
  $deniedR6 = Get-ScanDeniedCount $logR6

  Write-Info '[R7] b: Apps を戻す'
  $logR7 = Get-LogLength
  Set-Case 'config_reload_b.toml'; Invoke-Reload -WaitMs $ScanMs
  Search-AndShot 'R7' 'furler_runapp'
  Save-FileList 'R7' 'idx_*.snap'
  $deniedR7 = Get-ScanDeniedCount $logR7
  Hide-Furler

  # ---- 項目の判定（tests\gui\README.md の「設定の再読み込み」） ----
  Test-Check 'RL-P0' 'index/OPT-01' '前提: 試験データの furler_locked を、読めなくできる' '読めない' "実行の前: $(if ($wasReadable) { '読めた' } else { '読めなかった' })、読めなくした後: $(if ($isDenied) { '読めない' } else { '読めた' })" ($wasReadable -and $isDenied)
  Add-ImageCheck 'RL-R2-icons' 'ui/BUG-07' 'b に再読み込みすると、アイコンが出る（R1 と違う）' 'diff_list' 'R1' 'R2' 'diff'
  Add-ImageCheck 'RL-R3-icons' 'ui/BUG-07' 'a に再読み込みすると、アイコンが消える（R1 と同じ）' 'same_list' 'R1' 'R3' 'same'
  Add-ImageCheck 'RL-R4-icons' 'ui/BUG-07' 'b に再読み込みすると、アイコンが出る（R2 と同じ）' 'same_list' 'R2' 'R4' 'same'
  Add-ImageCheck 'RL-R5-found' 'index/OPT-01' 'c（Extra を足す）で、Apps の検索語が見つかる（R7 と同じ）' 'same_list' 'R5_apps' 'R7' 'same'
  Add-ImageCheck 'RL-R6-notfound' 'index/OPT-01' 'd（Apps の定義が変わる）で、furler_runapp が見つからない（R7 と違う）' 'diff_list' 'R6' 'R7' 'diff'
  # 走査の警告は、読めないフォルダー（furler_locked）を、Apps の走査が見つけたときに出る。 定義が変わる R6、R7 で出て、変わらない R2〜R5 では出ない。
  Test-Check 'RL-OPT01-scan' 'index/OPT-01' '定義が変わる再読み込み（R6、R7）で、Apps を走査し直す（警告 scan.access_denied が出る）' '各 1 件以上' "R6: $deniedR6 件、R7: $deniedR7 件" (($deniedR6 -ge 1) -and ($deniedR7 -ge 1))
  Test-Check 'RL-OPT01-skip' 'index/OPT-01' '定義が変わらない再読み込み（R2〜R5）で、Apps を走査し直さない' '0 件' "$deniedUnchanged 件" ($deniedUnchanged -eq 0)
  Add-Check 'RL-R5-extra' 'index/OPT-01' 'F3 で Extra に切り替えても、furler_runapp が見つかる（R5_extra）' '見つかる' 'R5_extra を見て判断する' 'MANUAL'
} finally {
  Unlock-GuiFolder $lockedDir
  Complete-UiVerify -Summary @("scan_ms: $ScanMs")
}
