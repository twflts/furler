<#
.SYNOPSIS
  Furler の非機能要件のうち、実行ファイルの大きさ、常駐メモリ、アイドルの CPU 時間、保存先のフォルダーの差分を測る。

.DESCRIPTION
  対象の要件: nfr/3.1（大きさ）、nfr/3.2（常駐メモリ）、nfr/3.6（アイドルの CPU）、nfr/4.5（保存先を除くファイル作成の有無）。
  手順:
    1. 実行ファイルの大きさを測る
    2. 保存先（%APPDATA%\Furler、%LOCALAPPDATA%\Furler）と、実行ファイルのフォルダーの一覧を取る（起動前）
    3. furler.exe を起動し、-WarmupSeconds 待つ。 ウィンドウは非表示のまま、入力はしない
    4. プライベート ワーキング セット（タスク マネージャーの「アクティブなプライベート ワーキング セット」と同じ値）を測る
    5. -IdleSeconds の間の CPU 時間の増分を測る
    6. 一覧を再度取り（起動後）、起動前との差分を求める
    7. プロセスを終了する（Stop-Process。 スナップショットの保存は行われない）
    8. 結果を dist\verify\nfr\<日時>_<Tag>\ の summary.md と checks.csv に書く
  判定は checks.csv（PASS、FAIL、MANUAL）に残す。 python3 scripts\check_gui_evidence.py <出力先> で集計する。

  常駐メモリ（nfr/3.2）は、50 万件の索引を読み込んだ状態の要件である。 索引の件数は、このスクリプトでは読めないため、-Entries で指定する。
  判定は、50 万件以上で 100 MiB 以下なら PASS、50 万件以下で 100 MiB を超えたら FAIL、ほか（件数の指定がない場合を含む）は MANUAL。
  事前に、config.toml で対象のフォルダー（50 万件ほどのファイルがあるもの）を指定し、一度起動して索引を作ってから実行する。
  レジストリの書き込みは、このスクリプトでは測らない（scripts/check_win_api.py の静的な検査で確認する）。

  Windows PowerShell 5.1 と PowerShell 7 の両方で動く書き方にしてある。
  ※ 作成した環境に PowerShell がなかったため、このスクリプトは未実行で、構文の検査もできていない。
     最初の実行で不具合があれば、画面の出力を知らせてほしい。

.PARAMETER Exe
  測定する furler.exe。 既定は、プロジェクトの dist\bin\furler.exe（timing-trace なしの release のビルド）。
.PARAMETER Entries
  読み込む索引の件数（Furler の状態の行の、全件の数）。 常駐メモリの判定に使う。 既定は 0（不明。 判定は MANUAL）。
.PARAMETER Tag
  実行した機器を区別する短い名前。 個人を特定する名前は使わない。 既定は win。
.PARAMETER WarmupSeconds
  起動してから測定を始めるまでの待ち時間。 既定は 60 秒。
.PARAMETER IdleSeconds
  CPU 時間を測る長さ。 既定は 60 秒。
.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File tests\gui\verify_nfr.ps1
#>
[CmdletBinding()]
param(
  [string]$Exe = '',
  [ValidatePattern('^[A-Za-z0-9_-]+$')][string]$Tag = 'win',
  [ValidateRange(0, 10000000)][int]$Entries = 0,
  [int]$WarmupSeconds = 60,
  [int]$IdleSeconds = 60,
  [string]$ProjectDir = ''
)

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

# 要件の値（docs/specs/nfr/requirements.md の要件 3）
$MaxExeBytes = 2000000                      # 2 MB（10 進）
$MaxPrivateWorkingSetBytes = 100MB          # 100 MiB
$MaxIdleCpuRatio = 0.001                    # 0.1%
$NormalEntries = 500000                     # 通常規模（要件 2.1）

if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
if (-not $Exe) { $Exe = Join-Path $ProjectDir 'dist\bin\furler.exe' }
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) {
  throw "実行ファイルがない: $Exe（先に bash build/podman_build.sh release を実行する）"
}
if (Get-Process -Name 'furler' -ErrorAction SilentlyContinue) {
  throw 'furler.exe が、すでに起動している。 終了してから、再度実行する（単一インスタンスのため、測定できない）。'
}

$exeFull = (Resolve-Path -LiteralPath $Exe).Path
$exeDir = Split-Path -Parent $exeFull
$storageDirs = @(
  (Join-Path $env:APPDATA 'Furler'),
  (Join-Path $env:LOCALAPPDATA 'Furler')
)

# 一覧: 相対パス、大きさ、最終更新日時（UTC の ticks）を 1 行にする
function Get-Listing([string]$Dir) {
  if (-not (Test-Path -LiteralPath $Dir)) { return @() }
  $base = (Resolve-Path -LiteralPath $Dir).Path.TrimEnd('\')
  Get-ChildItem -LiteralPath $Dir -Recurse -Force -File -ErrorAction SilentlyContinue |
    ForEach-Object { '{0}|{1}|{2}' -f $_.FullName.Substring($base.Length), $_.Length, $_.LastWriteTimeUtc.Ticks }
}

# 差分: 追加（+）、削除（-）、変更（~）のパスの一覧
function Get-Diff([string[]]$Before, [string[]]$After) {
  $b = @{}; foreach ($l in $Before) { $p = $l.Split('|'); $b[$p[0]] = $l }
  $a = @{}; foreach ($l in $After) { $p = $l.Split('|'); $a[$p[0]] = $l }
  $out = New-Object System.Collections.Generic.List[string]
  foreach ($k in $a.Keys) {
    if (-not $b.ContainsKey($k)) { $out.Add("+ $k") }
    elseif ($b[$k] -ne $a[$k]) { $out.Add("~ $k") }
  }
  foreach ($k in $b.Keys) { if (-not $a.ContainsKey($k)) { $out.Add("- $k") } }
  return ($out | Sort-Object)
}

$result = New-Object System.Collections.Generic.List[string]
function Add-Line([string]$s) { $result.Add($s); Write-Host $s }
function Verdict([bool]$ok) { if ($ok) { '合格' } else { '不合格' } }

# 1. 大きさ（nfr/3.1）
$exeBytes = (Get-Item -LiteralPath $exeFull).Length

# 2. 起動前の一覧
$before = @{}
foreach ($d in $storageDirs + $exeDir) { $before[$d] = @(Get-Listing $d) }

# 3. 起動
Write-Host "起動する: $exeFull"
$proc = Start-Process -FilePath $exeFull -PassThru
try {
  Write-Host "$WarmupSeconds 秒待つ（ウィンドウには、触れない）"
  Start-Sleep -Seconds $WarmupSeconds
  if ($proc.HasExited) { throw "furler.exe が、起動後に終了した（終了コード $($proc.ExitCode)）" }

  # 4. プライベート ワーキング セット
  $perf = Get-CimInstance -ClassName Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $($proc.Id)"
  $privateWs = [int64]$perf.WorkingSetPrivate
  $proc.Refresh()
  $workingSet = $proc.WorkingSet64

  # 5. CPU 時間の増分
  $cpu0 = $proc.TotalProcessorTime
  $t0 = Get-Date
  Write-Host "$IdleSeconds 秒、CPU 時間を測る"
  Start-Sleep -Seconds $IdleSeconds
  $proc.Refresh()
  $cpu1 = $proc.TotalProcessorTime
  $elapsed = ((Get-Date) - $t0).TotalSeconds
  $cpuDeltaMs = ($cpu1 - $cpu0).TotalMilliseconds
  $cpuRatio = $cpuDeltaMs / 1000.0 / $elapsed

  # 6. 起動後の一覧（プロセスが動作している間に取る）
  $after = @{}
  foreach ($d in $storageDirs + $exeDir) { $after[$d] = @(Get-Listing $d) }
}
finally {
  # 7. 終了
  if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}

# 8. 結果
$stamp = Get-Date -Format 'yyyyMMdd_HHmmss'
$outDir = Join-Path $ProjectDir "dist\verify\nfr\${stamp}_$Tag"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

Add-Line '# nfr の実機の計測'
Add-Line ''
Add-Line "- 実行ファイル: $exeFull"
Add-Line "- 機器の識別: $Tag"
Add-Line "- OS: $([System.Environment]::OSVersion.VersionString)"
Add-Line "- 測定の条件: 起動後 $WarmupSeconds 秒待ち、入力なし。 CPU 時間は $IdleSeconds 秒"
Add-Line ''
Add-Line '## 結果'
Add-Line ''
Add-Line ('- nfr/3.1 実行ファイルの大きさ: {0:N0} バイト（上限 {1:N0}）: {2}' -f $exeBytes, $MaxExeBytes, (Verdict ($exeBytes -le $MaxExeBytes)))
Add-Line ('- nfr/3.2 プライベート ワーキング セット: {0:N1} MiB（上限 100 MiB）: {1}。 参考: ワーキング セット {2:N1} MiB' -f ($privateWs / 1MB), (Verdict ($privateWs -le $MaxPrivateWorkingSetBytes)), ($workingSet / 1MB))
Add-Line '  - 判定は、50 万件の索引を読み込んだ状態で測った場合にだけ有効である。 索引の件数は、利用者が記録する'
Add-Line ('- nfr/3.6 アイドルの CPU: 増分 {0:N0} ms / {1:N1} s = {2:P3}（上限 0.1%）: {3}' -f $cpuDeltaMs, $elapsed, $cpuRatio, (Verdict ($cpuRatio -lt $MaxIdleCpuRatio)))
Add-Line ''
Add-Line '## 保存先を除くファイル作成（nfr/4.5）'
Add-Line ''
$exeDiff = @(Get-Diff $before[$exeDir] $after[$exeDir])
$exeOk = ($exeDiff.Count -eq 0)
Add-Line ('- 実行ファイルのフォルダーの変化: {0} 件: {1}' -f $exeDiff.Count, (Verdict $exeOk))
foreach ($l in $exeDiff) { Add-Line "  - $l" }
foreach ($d in $storageDirs) {
  $diff = @(Get-Diff $before[$d] $after[$d])
  Add-Line ('- 保存先 {0} の変化: {1} 件（保存先のため、許可。 内容を確認する）' -f $d, $diff.Count)
  foreach ($l in $diff) { Add-Line "  - $l" }
}
Add-Line '- レジストリの書き込み: このスクリプトでは測らない。 scripts/check_win_api.py の結果を参照する'
Add-Line ''
Add-Line '## 備考'
Add-Line ''
Add-Line '- 測定後に Stop-Process で終了したため、終了時のスナップショットの保存は行われていない'

# 9. 判定（checks.csv）
$checks = New-Object System.Collections.Generic.List[string]
$checks.Add('id,requirement,what,expect,actual,result')
function Add-Check([string]$Id, [string]$Req, [string]$What, [string]$Expect, [string]$Actual, [string]$Verdict) {
  $fields = @($Id, $Req, $What, $Expect, $Actual, $Verdict) | ForEach-Object { '"' + ($_ -replace '"', '""') + '"' }
  $checks.Add($fields -join ',')
}
function PassFail([bool]$ok) { if ($ok) { 'PASS' } else { 'FAIL' } }

Add-Check 'NF-SIZE' 'nfr/3.1' '実行ファイルの大きさ' ('{0} バイト以下' -f $MaxExeBytes) "$exeBytes バイト" (PassFail ($exeBytes -le $MaxExeBytes))

$memFits = $privateWs -le $MaxPrivateWorkingSetBytes
$memVerdict = 'MANUAL'
if ($memFits -and $Entries -ge $NormalEntries) { $memVerdict = 'PASS' }
if (-not $memFits -and $Entries -gt 0 -and $Entries -le $NormalEntries) { $memVerdict = 'FAIL' }
$entriesText = if ($Entries -gt 0) { "$Entries 件" } else { '件数の指定なし' }
Add-Check 'NF-MEM' 'nfr/3.2' 'プライベート ワーキング セット（50 万件）' '100 MiB 以下' ('{0:N1} MiB（{1}）' -f ($privateWs / 1MB), $entriesText) $memVerdict

Add-Check 'NF-CPU' 'nfr/3.6' 'ウィンドウ非表示、入力なしの CPU 使用率' '0.1% 未満' ('{0:P3}（{1:N0} ms / {2:N1} s）' -f $cpuRatio, $cpuDeltaMs, $elapsed) (PassFail ($cpuRatio -lt $MaxIdleCpuRatio))
Add-Check 'NF-EXEDIR' 'nfr/4.5' '実行ファイルのフォルダーに、ファイルを作成、変更しない' '変化 0 件' ('{0} 件: {1}' -f $exeDiff.Count, ($exeDiff -join ' / ')) (PassFail $exeOk)
Add-Check 'NF-TIMING' 'nfr/3.3' '表示、起動、入力の応答（3.3、3.4、3.5）' '見て判断する項目' 'timing-trace の版で測る（このスクリプトは測らない）' 'MANUAL'
[System.IO.File]::WriteAllLines((Join-Path $outDir 'checks.csv'), $checks, (New-Object System.Text.UTF8Encoding($false)))

$summary = Join-Path $outDir 'summary.md'
[System.IO.File]::WriteAllLines($summary, $result, (New-Object System.Text.UTF8Encoding($false)))
Write-Host ''
Write-Host "結果を書いた: $summary"
Write-Host "次に、python3 scripts\check_gui_evidence.py $outDir で、判定を集計する。"
