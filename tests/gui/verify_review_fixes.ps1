<#
.SYNOPSIS
  全体レビューの修正の実機の確認（V2）の準備と後始末を行う。

.DESCRIPTION
  作業用のフォルダーは %TEMP%\furler-v2。 監視の対象は %TEMP%\furler-v2\t。
  Furler の設定（%APPDATA%\Furler\config.toml）と保存先（%LOCALAPPDATA%\Furler）は、Setup が %TEMP%\furler-v2\backup に退避し、
  Restore が戻す。 Setup の前に、Furler を終了しておく。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 利用者の実機で、2026-11-16 以降に実行して、使えることを確認した（MakeLnk を除く）。
     不具合があれば、画面の出力を知らせてほしい。

  -Action Setup        設定を退避して、確認用の config.toml と、確認用のファイル（特殊な名前を含む）を作る
  -Action Launch       確認用の環境（PATH、ECHOARGS_OUT、作業ディレクトリ）で、Furler を起動する（-Trace で計測用の furler-trace.exe）
  -Action Flood        数千のサブフォルダーを、監視の対象へ複製する（W2、W3、W4。 複製の間に、Furler で検索する）
  -Action LogWrite     監視の対象の既存のファイルへ、書き込みを続ける（W12。 タスク マネージャーで furler の CPU 使用率を見る）
  -Action HoldHistory  history.bin を、共有を許さずに開いたままにする（A6。 Enter で解放する）
  -Action MakeLnk      アイコンの場所が UNC の .lnk を作る（U6。 -UncHost に検証機の名前を指定する）
  -Action Result       echoargs と mytool の出力、furler.log の末尾を表示する（A1〜A5）
  -Action Timing       timing.csv の区間ごとの件数、中央値、95 パーセンタイル、最大を表示し、要件と比べる（U2）。 Setup なしでも使える
  -Action Restore      Furler を終了した状態で、設定と保存先を戻し、確認用のファイルを削除する（-Keep で、ファイルを残す）

.PARAMETER Action
  上のいずれか。
.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Trace
  Launch で、dist\bin\test\furler-trace.exe を起動する。
.PARAMETER UncHost
  MakeLnk の検証機の名前（例: lab-pc）。
.PARAMETER Dirs
  Flood で作るサブフォルダーの数。 既定は 3000。
.PARAMETER Lines
  LogWrite で書く行数。 既定は 100000。
.PARAMETER Keep
  Restore で、確認用のファイルを削除しない。
#>
[CmdletBinding()]
param(
  [Parameter(Mandatory = $true)][ValidateSet('Setup', 'Launch', 'Flood', 'LogWrite', 'HoldHistory', 'MakeLnk', 'Result', 'Timing', 'Restore')][string]$Action,
  [string]$ProjectDir = '',
  [switch]$Trace,
  [string]$UncHost = '',
  [int]$Dirs = 3000,
  [int]$Lines = 100000,
  [switch]$Keep
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'gui_testdata.ps1')

$Work = Join-Path $env:TEMP 'furler-v2'
$Root = Join-Path $Work 't'
$Src = Join-Path $Work 'tree_src'
$Trap = Join-Path $Work 'cwdtrap'
$Backup = Join-Path $Work 'backup'
$After = Join-Path $Work 'after'
$ConfigDir = Join-Path $env:APPDATA 'Furler'
$LocalDir = Join-Path $env:LOCALAPPDATA 'Furler'
$Bin = Join-Path $ProjectDir 'dist\bin'
$TestBin = Join-Path $Bin 'test'
$Verify = Join-Path $ProjectDir 'dist\verify'
$Stamp = Get-Date -Format 'yyyyMMdd_HHmmss'

function Write-Info([string]$Message) { Write-Host $Message }

function Assert-NotRunning {
  $p = Get-Process -Name 'furler', 'furler-trace', 'furler-hooktrace' -ErrorAction SilentlyContinue
  if ($p) {
    throw 'Furler が起動している。 通知領域のアイコンから「終了」を選んでから、もう一度実行する。'
  }
}

function New-Dir([string]$Path) {
  if (-not (Test-Path -LiteralPath $Path)) { [void](New-Item -ItemType Directory -Path $Path -Force) }
}

function Invoke-Setup {
  Assert-NotRunning
  foreach ($need in @((Join-Path $TestBin 'echoargs.exe'), (Join-Path $Bin 'furler.exe'))) {
    if (-not (Test-Path -LiteralPath $need)) { throw "ファイルがない: $need（build\build_run.ps1 -Step Release,TestTools を先に実行する）" }
  }
  if (Test-Path -LiteralPath $Backup) {
    throw "前回の Setup の退避が残っている: $Backup。 先に -Action Restore を実行する。"
  }
  New-Dir $Backup
  New-Dir (Join-Path $Backup 'config')
  New-Dir (Join-Path $Backup 'local')
  # 設定と保存先を退避する（保存先のファイルは、移動して、空の状態から始める）。
  $cfg = Join-Path $ConfigDir 'config.toml'
  if (Test-Path -LiteralPath $cfg) { Copy-Item -LiteralPath $cfg -Destination (Join-Path $Backup 'config') }
  else { Set-Content -LiteralPath (Join-Path $Backup 'config.absent') -Value '' }
  if (Test-Path -LiteralPath $LocalDir) {
    Get-ChildItem -LiteralPath $LocalDir -File | ForEach-Object { Move-Item -LiteralPath $_.FullName -Destination (Join-Path $Backup 'local') }
  }
  New-Dir $ConfigDir
  New-Dir $LocalDir

  # 確認用のファイル（tests\gui\gui_testdata.ps1。 UI の確認の共通の処理も、同じものを使う）。
  New-GuiTestData $Work $TestBin

  # 確認用の config.toml。
  $toml = @"
# 全体レビューの修正の実機の確認用（tests\gui\verify_review_fixes.ps1 が作る。 Restore で、元の設定に戻る）。
[indexes]
default = "V2"

[[indexes.index]]
name = "V2"
search_target = "name"

[[indexes.index.definition]]
dir = '$Root'

[[indexes.index]]
name = "V2Path"
search_target = "path"

[[indexes.index.definition]]
dir = '$Root'

[ui]
close_on_blur = false

[ui.list]
rows = 10

[[launch.apps]]
name = "EchoOne"
exe = '$TestBin\echoargs.exe'
args = ["{path}"]

[[launch.apps]]
name = "EchoMany"
exe = '$TestBin\echoargs.exe'
args = ["{paths}"]

[[launch.apps]]
name = "CmdTest"
exe = 'C:\Windows\System32\cmd.exe'
args = ["/c", "{path}"]

[[launch.apps]]
name = "BareNotepad"
exe = 'notepad'
args = ["{path}"]

[[launch.apps]]
name = "MyTool"
exe = 'mytool'
args = ["{path}"]

[keys.apps]
"C-A-1" = "EchoOne"
"C-A-2" = "EchoMany"
"C-A-3" = "CmdTest"
"C-A-4" = "BareNotepad"
"C-A-5" = "MyTool"
"@
  [System.IO.File]::WriteAllText((Join-Path $ConfigDir 'config.toml'), $toml, (New-Object System.Text.UTF8Encoding($false)))
  Write-Info "準備した: $Root"
  Write-Info '次に、-Action Launch（計測も見る場合は -Trace を付ける）で Furler を起動する。'
  Write-Info '外部アプリのキー: Ctrl+Alt+1 EchoOne、2 EchoMany、3 CmdTest、4 BareNotepad、5 MyTool（対象を選んで押す）。'
}

function Invoke-Launch {
  Assert-NotRunning
  $exe = Join-Path $Bin 'furler.exe'
  if ($Trace) { $exe = Join-Path $TestBin 'furler-trace.exe' }
  if (-not (Test-Path -LiteralPath $exe)) { throw "ファイルがない: $exe" }
  # Furler は、PATH を設定の読み込みのときに読む。 mytool.cmd のあるフォルダーを、先頭に加える。
  $env:PATH = (Join-Path $Root 'bin') + ';' + $env:PATH
  $env:ECHOARGS_OUT = Join-Path $Work 'echoargs.txt'
  # 作業ディレクトリは、notepad.exe の罠を置いたフォルダー（A4）。
  Start-Process -FilePath $exe -WorkingDirectory $Trap
  Write-Info "起動した: $exe"
}

function Invoke-Flood {
  if (-not (Test-Path -LiteralPath $Root)) { throw 'Setup を先に実行する。' }
  if (Test-Path -LiteralPath $Src) { Remove-Item -LiteralPath $Src -Recurse -Force }
  Write-Info "複製元を作る（$Dirs フォルダー × 3 ファイル。 監視の対象の外）..."
  for ($i = 1; $i -le $Dirs; $i++) {
    $d = Join-Path $Src ('flood_d{0:0000}' -f $i)
    New-Dir $d
    1..3 | ForEach-Object { Set-Content -LiteralPath (Join-Path $d ("flood_f{0}.txt" -f $_)) -Value 'x' }
  }
  $dest = Join-Path $Root ('copied_' + $Stamp)
  Write-Info "複製を始める（Furler で『flood_』を検索し続ける）: $dest"
  $sw = [System.Diagnostics.Stopwatch]::StartNew()
  Copy-Item -LiteralPath $Src -Destination $dest -Recurse
  $sw.Stop()
  Write-Info ("複製の完了: {0:N1} 秒。 期待: 検索の結果が、ファイルの数（{1}）になる。" -f $sw.Elapsed.TotalSeconds, ($Dirs * 3))
}

function Invoke-LogWrite {
  if (-not (Test-Path -LiteralPath $Root)) { throw 'Setup を先に実行する。' }
  $path = Join-Path (Join-Path $Root 'log') 'furler_v2_log.txt'
  Write-Info "書き込みを続ける: $path（$Lines 行）。 タスク マネージャーで furler.exe の CPU 使用率を見る。"
  $w = New-Object System.IO.StreamWriter($path, $true)
  try {
    for ($i = 1; $i -le $Lines; $i++) {
      $w.WriteLine($i)
      if ($i % 200 -eq 0) { $w.Flush(); Start-Sleep -Milliseconds 5 }
    }
  }
  finally { $w.Dispose() }
  $newFile = Join-Path (Join-Path $Root 'log') 'furler_v2_new.txt'
  Set-Content -LiteralPath $newFile -Value 'x'
  Write-Info "完了。 新しいファイルを作った。 Furler で『furler_v2_new』が検索できることを確かめる: $newFile"
}

function Invoke-HoldHistory {
  $path = Join-Path $LocalDir 'history.bin'
  if (-not (Test-Path -LiteralPath $path)) { throw 'history.bin がない。 Furler で何かを 1 回実行してから、もう一度実行する。' }
  $f = [System.IO.File]::Open($path, 'Open', 'Read', 'None')
  try {
    Write-Info "history.bin を占有した。 Furler で、別のファイルを実行する（履歴の保存が、一時的に失敗する）。"
    [void](Read-Host '占有を外すには、Enter を押す')
  }
  finally { $f.Dispose() }
  Write-Info '占有を外した。 もう一度、何かを実行して、履歴が保存されることを確かめる（furler-inspect.exe で history.bin を見る）。'
}

function Invoke-MakeLnk {
  if (-not $UncHost) { throw '-UncHost に、検証機の名前を指定する（例: -UncHost lab-pc）。' }
  if (-not (Test-Path -LiteralPath $Root)) { throw 'Setup を先に実行する。' }
  $shell = New-Object -ComObject WScript.Shell
  $lnk = $shell.CreateShortcut((Join-Path (Join-Path $Root 'lnk') 'furler_v2_unc_icon.lnk'))
  $lnk.TargetPath = Join-Path $env:windir 'System32\notepad.exe'
  $lnk.IconLocation = "\\$UncHost\x\x.ico,0"
  $lnk.Save()
  Write-Info "作った。 Furler で『furler_v2_unc』を検索して、候補に表示する。 検証機（$UncHost）で、445/tcp への接続を記録する。"
}

function Invoke-Result {
  New-Dir $Verify
  foreach ($n in @('echoargs.txt', 'mytool.txt')) {
    $f = Join-Path $Work $n
    if (Test-Path -LiteralPath $f) { Copy-Item -LiteralPath $f -Destination (Join-Path $Verify ($Stamp + '_' + $n)) }
  }
  $out = Join-Path $Work 'echoargs.txt'
  Write-Info "--- echoargs（A1、A3 の拒否、A5 は出ない）: $out"
  if (Test-Path -LiteralPath $out) { Get-Content -LiteralPath $out -Encoding UTF8 } else { Write-Info '（なし）' }
  $mt = Join-Path $Work 'mytool.txt'
  Write-Info "--- mytool.cmd の出力（A4。 & を含むファイルは、届かないこと）: $mt"
  if (Test-Path -LiteralPath $mt) { Get-Content -LiteralPath $mt } else { Write-Info '（なし）' }
  $log = Join-Path $LocalDir 'furler.log'
  Write-Info "--- furler.log の末尾: $log"
  if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log -Tail 40 -Encoding UTF8 } else { Write-Info '（なし）' }
}

function Get-Percentile([long[]]$Sorted, [double]$P) {
  $idx = [math]::Ceiling($P * $Sorted.Count) - 1
  if ($idx -lt 0) { $idx = 0 }
  return $Sorted[[int]$idx]
}

function Invoke-Timing {
  $csv = Join-Path $LocalDir 'timing.csv'
  if (-not (Test-Path -LiteralPath $csv)) { throw "timing.csv がない: $csv（furler-trace.exe を起動して、操作してから実行する）" }
  New-Dir $Verify
  $copy = Join-Path $Verify ($Stamp + '_timing.csv')
  Copy-Item -LiteralPath $csv -Destination $copy
  Write-Info "複製した（Claude が読める）: $copy"
  $limits = @{ 'hotkey_to_ready' = 100000; 'input_to_update' = 16000; 'start_to_searchable' = 300000 }
  $rows = Import-Csv -LiteralPath $csv
  foreach ($g in ($rows | Group-Object kind)) {
    $values = [long[]]@($g.Group | ForEach-Object { [long]$_.elapsed_us } | Sort-Object)
    $median = Get-Percentile $values 0.5
    $p95 = Get-Percentile $values 0.95
    $max = $values[$values.Count - 1]
    $limit = $limits[$g.Name]
    $verdict = if ($limit) { if ($p95 -le $limit) { '合格（95 パーセンタイル）' } else { '要件を超える' } } else { '' }
    Write-Info ("{0}: 件数 {1}、中央値 {2} µs、95 パーセンタイル {3} µs、最大 {4} µs、要件 {5} µs → {6}" -f $g.Name, $values.Count, $median, $p95, $max, $limit, $verdict)
  }
}

function Invoke-Restore {
  Assert-NotRunning
  if (-not (Test-Path -LiteralPath $Backup)) { throw "退避がない: $Backup（Setup を実行していない、または戻し済み）。" }
  # 確認の結果（ログ、計測）を、dist\verify に複製する。
  New-Dir $Verify
  foreach ($n in @('furler.log', 'timing.csv')) {
    $p = Join-Path $LocalDir $n
    if (Test-Path -LiteralPath $p) { Copy-Item -LiteralPath $p -Destination (Join-Path $Verify ($Stamp + '_after_' + $n)) }
  }
  # 確認中の保存先のファイルは、別の場所へ移し、退避したものを戻す。
  New-Dir $After
  if (Test-Path -LiteralPath $LocalDir) {
    Get-ChildItem -LiteralPath $LocalDir -File | ForEach-Object { Move-Item -LiteralPath $_.FullName -Destination $After -Force }
  }
  Get-ChildItem -LiteralPath (Join-Path $Backup 'local') -File | ForEach-Object { Move-Item -LiteralPath $_.FullName -Destination $LocalDir }
  $cfg = Join-Path $ConfigDir 'config.toml'
  $saved = Join-Path (Join-Path $Backup 'config') 'config.toml'
  if (Test-Path -LiteralPath $saved) { Copy-Item -LiteralPath $saved -Destination $cfg -Force }
  elseif (Test-Path -LiteralPath $cfg) { Remove-Item -LiteralPath $cfg -Force }
  Remove-Item -LiteralPath $Backup -Recurse -Force
  if (-not $Keep) {
    foreach ($d in @($Root, $Src, $Trap, (Join-Path $Work 'gone'))) {
      if (Test-Path -LiteralPath $d) { Remove-Item -LiteralPath $d -Recurse -Force }
    }
  }
  Write-Info "戻した。 確認中の保存先のファイルは、$After にある。 結果は dist\verify に複製した。"
}

switch ($Action) {
  'Setup' { Invoke-Setup }
  'Launch' { Invoke-Launch }
  'Flood' { Invoke-Flood }
  'LogWrite' { Invoke-LogWrite }
  'HoldHistory' { Invoke-HoldHistory }
  'MakeLnk' { Invoke-MakeLnk }
  'Result' { Invoke-Result }
  'Timing' { Invoke-Timing }
  'Restore' { Invoke-Restore }
}
