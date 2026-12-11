<#
.SYNOPSIS
  監視と起動時の差分走査（watcher-scanner の要件 1、2.5、2.6、3.1、4.1、4.4）の実機の確認を、自動で行う。
  手順と期待は tests\gui\README.md の「監視と差分走査」。 判定は scripts\check_gui_evidence.py が行う。

.DESCRIPTION
  試験データ（%TEMP%\furler-v2\w\root）を作り、ファイルの作成、名前変更、移動、削除を行い、操作の ReflectMs（既定 1000）ミリ秒後に
  検索語の全体を打って、先頭の候補のパスを、クリップボード（copy_path。 Ctrl+Shift+C）で読んで、「ある」「ない」を判定する。
  検索結果は、入力がなければ更新されないため、操作の後に打つ。 要件 1.3（反映は 1 秒以内）の判定は、打鍵と候補の確定の時間を含む
  近似である（正確な時間は、timing-trace の版で測る）。
  アプリケーションは起動しない。 Enter は送らない。 試験データは、終わりに消す。

  実行中、クリップボードの内容が上書きされる。 Windows の設定は変えない。 Furler の設定とインデックスの保存は、退避して、終わりに戻す。
  実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 3 分）は、マウスとキーボードに触れない。
  標準ユーザの権限で実行する（要件 1.2）。 結果は dist\verify\watch\<日時>[_<Label>]\ に出る。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 不具合があれば、画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  入力の後、判定までに待つ時間（ミリ秒）。 既定 600。
.PARAMETER ScanMs
  起動の後、走査を待つ時間（ミリ秒）。 既定 4000。
.PARAMETER ReflectMs
  操作の後、検索語を打つまでに待つ時間（ミリ秒）。 既定 1000（要件 1.3）。
.PARAMETER BurstCount
  大量の変更（要件 1.6）で作るファイルの数。 既定 20000。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(100, 10000)][int]$SettleMs = 600,
  [ValidateRange(500, 60000)][int]$ScanMs = 4000,
  [ValidateRange(100, 10000)][int]$ReflectMs = 1000,
  [ValidateRange(100, 100000)][int]$BurstCount = 20000
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')

$Req = 'watcher-scanner'
$Base = Join-Path (Join-Path $env:TEMP 'furler-v2') 'w'
$Root = Join-Path $Base 'root'

# 検索語の全体を打ち、先頭の候補のパス（候補がなければ空）を返す。 前の検索語は、呼び出し側が消しておく。
function Get-Candidate([string]$Name) {
  Send-Text $Name
  return Get-SelectedPathViaClipboard
}

# 候補の有無を判定して残す。 Tail が空でなければ、先頭の候補のパスが Tail で終わる。 空なら、候補がない。
function Test-Candidate([string]$Id, [string]$ReqId, [string]$What, [string]$Name, [string]$Tail) {
  Clear-Query
  $path = Get-Candidate $Name
  $expect = if ($Tail) { "先頭の候補が $Tail で終わる" } else { "$Name の候補がない" }
  $ok = if ($Tail) { $path.EndsWith($Tail, [System.StringComparison]::OrdinalIgnoreCase) } else { $path -eq '' }
  Test-Check $Id $ReqId $What $expect "先頭の候補: '$path'" $ok
}

# 操作を行い、ReflectMs の後に判定する（要件 1.3）。 操作の前に検索語を消し、操作の後に、全体を打つ。
function Test-AfterChange([string]$Id, [string]$ReqId, [string]$What, [string]$Name, [string]$Tail, [scriptblock]$Change) {
  Clear-Query
  & $Change
  Start-Sleep -Milliseconds $ReflectMs
  $path = Get-Candidate $Name
  $expect = if ($Tail) { "先頭の候補が $Tail で終わる" } else { "$Name の候補がない" }
  $ok = if ($Tail) { $path.EndsWith($Tail, [System.StringComparison]::OrdinalIgnoreCase) } else { $path -eq '' }
  Test-Check $Id $ReqId $What $expect "先頭の候補: '$path'" $ok
}

# 260 文字を超えるパスを含むため、.NET の API で消す（Windows PowerShell の Remove-Item は、\\?\ のパスを扱えないことがある）。
function Remove-Tree([string]$Path) {
  if (Test-Path -LiteralPath $Path) { [System.IO.Directory]::Delete('\\?\' + $Path, $true) }
}

$locked = Join-Path $Root 'wt_locked'
Initialize-UiVerify -ProjectDir $ProjectDir -Area 'watch' -Label $Label -SettleMs $SettleMs -LocalPatterns @('idx_*.snap')
Unlock-GuiFolder $locked
Remove-Tree $Base
New-Item -ItemType Directory -Force -Path $Root | Out-Null
Set-Content -LiteralPath (Join-Path $Root 'wt_seed.txt') -Value 'seed'
try {
  $principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
  $isAdmin = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
  if ($isAdmin) {
    Add-Check 'WT-USER' "$Req/1.2" '標準ユーザの権限で、変更を検知する' '管理者でない' '管理者の権限で実行した。 標準ユーザで、もう一度実行する' 'MANUAL'
  } else {
    Add-Check 'WT-USER' "$Req/1.2" '標準ユーザの権限で、変更を検知する' '管理者でない' '管理者でない（以下の項目は、この権限での結果）' 'PASS'
  }

  Save-Step 'start'
  Restart-Furler 'config_watch.toml' $ScanMs
  $modOk = Find-ModifierMethod
  Test-Check 'WT-P0' "$Req/1.1" '前提: 修飾キーの送信が効く（Ctrl+A でカーソルが先頭へ動く）' '選択 0,0' ("方法 $script:ModMethod") $modOk
  if (-not $modOk) { throw 'Ctrl の送信が効かないため、クリップボードで判定できない' }
  Test-Candidate 'WT-SEED' "$Req/1.1" '前提: 起動時の走査で、最初のファイルが見つかる' 'wt_seed' '\wt_seed.txt'

  Save-Step 'create'
  Test-AfterChange 'WT-CREATE' "$Req/1.3" 'ファイルの作成が、1 秒以内に反映される' 'wt_create' '\wt_create.txt' {
    Set-Content -LiteralPath (Join-Path $Root 'wt_create.txt') -Value 'x'
  }
  Test-AfterChange 'WT-NEWDIR' "$Req/1.4" '監視の開始後に作ったフォルダーの配下の作成も、反映される' 'wt_inner' '\wt_dir\wt_inner.txt' {
    New-Item -ItemType Directory -Force -Path (Join-Path $Root 'wt_dir') | Out-Null
    Set-Content -LiteralPath (Join-Path $Root 'wt_dir\wt_inner.txt') -Value 'x'
  }

  Save-Step 'rename'
  Test-AfterChange 'WT-RENAME-NEW' "$Req/1.5" 'ファイルの名前変更の後、新しい名前で見つかる' 'wt_renamed' '\wt_renamed.txt' {
    Rename-Item -LiteralPath (Join-Path $Root 'wt_create.txt') -NewName 'wt_renamed.txt'
  }
  Test-Candidate 'WT-RENAME-OLD' "$Req/1.5" '名前変更の後、旧い名前は見つからない' 'wt_create' ''
  Test-AfterChange 'WT-RENAME-DIR' "$Req/1.5" 'フォルダーの名前変更の後、配下が新しいパスで見つかる' 'wt_inner' '\wt_dir2\wt_inner.txt' {
    Rename-Item -LiteralPath (Join-Path $Root 'wt_dir') -NewName 'wt_dir2'
  }

  Save-Step 'move'
  New-Item -ItemType Directory -Force -Path (Join-Path $Root 'wt_dest') | Out-Null
  Test-AfterChange 'WT-MOVE' "$Req/1.1" 'フォルダーの移動の後、配下が移動先のパスで見つかる' 'wt_inner' '\wt_dest\wt_dir2\wt_inner.txt' {
    Move-Item -LiteralPath (Join-Path $Root 'wt_dir2') -Destination (Join-Path $Root 'wt_dest')
  }

  Save-Step 'delete'
  Test-AfterChange 'WT-DELETE-FILE' "$Req/1.3" 'ファイルの削除が、1 秒以内に反映される' 'wt_renamed' '' {
    Remove-Item -LiteralPath (Join-Path $Root 'wt_renamed.txt') -Force
  }
  Test-AfterChange 'WT-DELETE-DIR' "$Req/1.1" 'フォルダーの削除で、配下も消える' 'wt_inner' '' {
    Remove-Item -LiteralPath (Join-Path $Root 'wt_dest') -Recurse -Force
  }

  Save-Step 'burst'
  $burst = Join-Path $Root 'wt_burst'
  New-Item -ItemType Directory -Force -Path $burst | Out-Null
  $sw = [System.Diagnostics.Stopwatch]::StartNew()
  foreach ($i in 1..$BurstCount) { [System.IO.File]::WriteAllText((Join-Path $burst ('wtb_{0:000000}.txt' -f $i)), 'x') }
  $createSeconds = $sw.Elapsed.TotalSeconds
  Start-Sleep -Seconds 10
  $samples = @(1, 2, 3)
  $samples += @(1..8 | ForEach-Object { [int][Math]::Floor($BurstCount * $_ / 8) })
  $missing = New-Object System.Collections.Generic.List[string]
  foreach ($n in @($samples | Select-Object -Unique)) {
    $name = 'wtb_{0:000000}' -f $n
    Clear-Query
    $path = Get-Candidate $name
    if (-not $path.EndsWith("\$name.txt", [System.StringComparison]::OrdinalIgnoreCase)) { $missing.Add($name) }
  }
  Test-Check 'WT-BURST' "$Req/1.6" "大量の作成（$BurstCount 件）の後、抜き取りのファイルがすべて見つかる" '見つからないものがない' "見つからない: $($missing -join ', ')（作成に $([int]$createSeconds) 秒）" ($missing.Count -eq 0)
  Remove-Item -LiteralPath $burst -Recurse -Force
  Start-Sleep -Seconds 5
  Test-Candidate 'WT-BURST-DELETE' "$Req/1.6" '大量の削除の後、消えている' 'wtb_000001' ''

  Save-Step 'longpath'
  $deep = $Root
  while (($deep.Length + 'wt_long.txt'.Length) -lt 300) { $deep = Join-Path $deep ('d' * 40) }
  Test-AfterChange 'WT-LONGPATH' "$Req/4.4" '260 文字を超えるパスのファイルが、監視で反映される' 'wt_long' '\wt_long.txt' {
    [void][System.IO.Directory]::CreateDirectory('\\?\' + $deep)
    [System.IO.File]::WriteAllText('\\?\' + (Join-Path $deep 'wt_long.txt'), 'x')
  }

  Save-Step 'diff-scan'
  Set-Content -LiteralPath (Join-Path $Root 'wt_removed.txt') -Value 'x'
  Start-Sleep -Milliseconds $ReflectMs
  $before = Get-LogLength
  Stop-FurlerGracefully
  # 設定は hook_keys を持つため、終了の時点で、フックのスレッドが動いている。 終了の処理が panic すると、ログに残る。
  $panics = Get-IdCount $before 'internal.panic'
  Test-Check 'WT-EXIT' 'nfr' '終了の処理で、内部エラー（internal.panic）が出ない' '0 件' "$panics 件" ($panics -eq 0)
  Remove-Item -LiteralPath (Join-Path $Root 'wt_removed.txt') -Force
  Set-Content -LiteralPath (Join-Path $Root 'wt_added.txt') -Value 'x'
  Restart-Furler 'config_watch.toml' $ScanMs
  Test-Candidate 'WT-DIFF-ADD' "$Req/3.1" '停止中に作ったファイルが、起動時の差分走査で見つかる' 'wt_added' '\wt_added.txt'
  Test-Candidate 'WT-DIFF-DEL' "$Req/3.1" '停止中に消したファイルが、起動時の差分走査で消える' 'wt_removed' ''

  Save-Step 'locked'
  New-Item -ItemType Directory -Force -Path $locked | Out-Null
  Set-Content -LiteralPath (Join-Path $locked 'wt_secret.txt') -Value 'x'
  Lock-GuiFolder $locked
  Restart-Furler 'config_watch.toml' $ScanMs
  $denied = Get-IdCount $script:CaseLogStart 'scan.access_denied'
  Test-Check 'WT-LOCKED-WARN' "$Req/4.1" '読めないフォルダーで、警告 scan.access_denied が出る' '1 件以上' "$denied 件" ($denied -ge 1)
  Test-Candidate 'WT-LOCKED-OTHER' "$Req/4.1" '読めないフォルダーがあっても、ほかは検索できる' 'wt_seed' '\wt_seed.txt'
  Unlock-GuiFolder $locked
  Remove-Item -LiteralPath $locked -Recurse -Force

  Save-Step 'gone'
  $before = Get-LogLength
  Remove-Tree $Root
  Start-Sleep -Seconds 3
  Test-Candidate 'WT-GONE' "$Req/2.5" '対象のフォルダーを削除すると、配下が消える' 'wt_seed' ''
  $gone = Get-IdCount $before 'watch.root_gone'
  Test-Check 'WT-GONE-WARN' "$Req/2.5" '対象のフォルダーの削除で、警告 watch.root_gone が出る' '1 件以上' "$gone 件" ($gone -ge 1)
  $before = Get-LogLength
  New-Item -ItemType Directory -Force -Path $Root | Out-Null
  Set-Content -LiteralPath (Join-Path $Root 'wt_back.txt') -Value 'x'
  # 存在の確認は 10 秒間隔（要件 2.6）。 余裕を持って 15 秒待つ。
  Start-Sleep -Seconds 15
  Test-Candidate 'WT-BACK' "$Req/2.6" '対象のフォルダーを作り直すと、15 秒以内に配下が見つかる' 'wt_back' '\wt_back.txt'
  $back = Get-IdCount $before 'watch.root_back'
  Test-Check 'WT-BACK-LOG' "$Req/2.6" '作り直しの検知で、watch.root_back が出る' '1 件以上' "$back 件" ($back -ge 1)
  Hide-Furler

  Add-Check 'WT-OVERFLOW' "$Req/2.1" '通知の取りこぼしの可能性で、要再走査になる' '見て判断する項目' '通知の溢れは、操作で確実に起こせない。 手作業で確かめる' 'MANUAL'
  Add-Check 'WT-RETRY' "$Req/2.3" '監視の一時的な失敗の後、再試行する（3 回まで、10 秒間隔）' '見て判断する項目' '失敗を、操作で確実に起こせない。 手作業で確かめる' 'MANUAL'
  Add-Check 'WT-SCALE' "$Req/3.4" '50 万エントリの差分走査が 30 秒以内' '見て判断する項目' '大きな試験データが要る。 timing-trace の版で測る' 'MANUAL'
} finally {
  Unlock-GuiFolder $locked
  Complete-UiVerify -Summary @("scan_ms: $ScanMs", "reflect_ms: $ReflectMs", "burst_count: $BurstCount")
  Remove-Tree $Base
}
Write-Info '次に、python3 scripts\check_gui_evidence.py で、判定を集計する（出力先は、上の「記録:」の行）。'
