<#
  PoC のテスト スクリプトの共通部品。各スクリプトが、先頭で `. (Join-Path $here 'common.ps1')` と読み込む。
  単独では実行しない。

  Windows PowerShell 5.1 と PowerShell 7 の両方で動く書き方にしてある。
  ※ 作成した環境に PowerShell がなく、build\poc_run.ps1 で実行できた部分の書き方を踏襲している。
     このファイル自体は、作成した環境で未実行。
#>

function Write-Info {
  param([string]$Message)
  Write-Host ("[{0}] {1}" -f (Get-Date -Format 'HH:mm:ss'), $Message)
}

function ConvertTo-QuotedArg {
  param([string]$Arg)
  if ($Arg -match '[\s"]') { return '"' + ($Arg -replace '"', '\"') + '"' }
  return $Arg
}

function Test-Elevated {
  $id = [Security.Principal.WindowsIdentity]::GetCurrent()
  $principal = New-Object Security.Principal.WindowsPrincipal($id)
  return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Write-Utf8 {
  param([string]$Path, [string]$Text)
  [System.IO.File]::WriteAllText($Path, $Text, (New-Object System.Text.UTF8Encoding($false)))
}

# 測定の規模ごとの件数。
function Get-PocSizes {
  param([string]$Size)
  switch ($Size) {
    'Quick' { return @{ Index = 100000; Updates = 200000; Snap = 100000; Atomic = 30; Perf = 500000; Stress = 5000; Ops = 50 } }
    'Full' { return @{ Index = 500000; Updates = 1000000; Snap = 500000; Atomic = 200; Perf = 5000000; Stress = 50000; Ops = 200 } }
    default { return @{ Index = 500000; Updates = 1000000; Snap = 500000; Atomic = 100; Perf = 1000000; Stress = 20000; Ops = 200 } }
  }
}

# 列挙の対象の既定（ドキュメント。なければ Roaming の AppData）。
function Get-DefaultScanRoot {
  $root = [Environment]::GetFolderPath('MyDocuments')
  if (-not (Test-Path -LiteralPath $root)) { $root = $env:APPDATA }
  return $root
}

# テストの実行前に呼ぶ。成果物のフォルダーと出力先を決め、実行の状態を $global:PocCtx に置く。
#  -HereDir: 呼び出したスクリプトのあるフォルダー（poc\tests または dist\bin\poc\tests）
function Initialize-PocTest {
  param(
    [string]$Name,
    [string]$HereDir,
    [string]$BinDir = '',
    [string]$Tag = 'win',
    [string]$Size = 'Normal',
    [switch]$RequireStandardUser,
    [switch]$AllowAdmin
  )
  if ($BinDir -eq '') {
    $beside = Join-Path $HereDir '..'
    if (Test-Path -LiteralPath (Join-Path $beside 'poc-bench.exe')) { $BinDir = $beside }
    else { $BinDir = Join-Path $HereDir '..\..\dist\bin\poc' }
  }
  if (-not (Test-Path -LiteralPath $BinDir)) {
    Write-Error "成果物のフォルダーがない: $BinDir。先に build\poc_run.ps1 でビルドする。"
    exit 2
  }
  $BinDir = (Resolve-Path -LiteralPath $BinDir).Path
  if ($RequireStandardUser -and (Test-Elevated) -and -not $AllowAdmin) {
    Write-Error '管理者権限で実行されている。標準ユーザの PowerShell で再実行するか、-AllowAdmin を付ける。'
    exit 2
  }
  $stamp = Get-Date -Format 'yyyyMMdd_HHmmss'
  $verifyRoot = [System.IO.Path]::GetFullPath((Join-Path $BinDir '..\..\verify\poc'))
  $outDir = Join-Path $verifyRoot ("{0}_{1}_{2}" -f $stamp, $Tag, $Name)
  New-Item -ItemType Directory -Force -Path $outDir | Out-Null
  $global:PocCtx = @{
    Name = $Name; BinDir = $BinDir; Tag = $Tag; Size = $Size; Sizes = (Get-PocSizes $Size)
    OutDir = $outDir; Start = Get-Date; Results = (New-Object System.Collections.ArrayList); Failed = 0
  }
  Write-Info ("{0}: 成果物 {1}" -f $Name, $BinDir)
  Write-Info ("{0}: 出力先 {1}" -f $Name, $outDir)
}

# ---- 判定の関数（Check に名前だけ渡す。Test-<名前>Ok が $true なら合格） ----------------

function Test-SemanticsOk { param($t, $c) ($c -eq 0) -and ($t -match '不一致: 0 件') }
function Test-KeysOk { param($t, $c) ($c -eq 0) -and ($t -match '不一致 0 件') }
function Test-DisplayOk {
  param($t, $c)
  ($c -eq 0) -and ($t -match '拡張子が失われた: 0 件') -and ($t -match '結合文字の直前で切れた: 0 件')
}
function Test-CorruptOk {
  param($t, $c)
  # 表の列: 方式 | 入力 | 正常に読めた | 拒否 | 異常終了 | 最大 ms
  $bad = $false
  foreach ($line in ($t -split "`n")) {
    if ($line -match '^\|[^|]+\|[^|]+\|\s*(\d+)\s*\|\s*(\d+)\s*\|\s*(\d+)\s*\|') {
      if ([int]$Matches[1] -ne 0 -or [int]$Matches[3] -ne 0) { $bad = $true }
    }
  }
  return (-not $bad)
}
function Test-AtomicOk { param($t, $c) ($c -eq 0) -and ($t -match '壊れたスナップショットが残った: 0 回') }
function Test-StressOk { param($t, $c) ($c -eq 0) -and ($t -notmatch '検出されない欠落') }
function Test-SelftestOk {
  param($t, $c)
  # 表の列: 操作 | 期待 | 受信 | ...
  $bad = $false
  foreach ($line in ($t -split "`n")) {
    if ($line -match '^\|\s*(作成|内容の変更|名前変更|別フォルダーへの移動[^|]*|削除)\s*\|\s*(\d+)\s*\|\s*(\d+)\s*\|') {
      if ([int]$Matches[2] -ne [int]$Matches[3]) { $bad = $true }
    }
  }
  return (-not $bad)
}
function Test-DiffOk { param($t, $c) ($c -eq 0) -and ($t -match '追加の見逃し 0 件、削除の見逃し 0 件') }

# ---- テスト ケースの実行 ------------------------------------------------------------

# 1 つのテスト ケースを実行し、標準出力と標準エラーを出力先に保存して、判定を記録する。
#  -Check: 判定の関数名（例: 'Semantics'）。省略すると、終了コード 0 で「完了」とする。
#  -Pre / -Post: 実行の前後に呼ぶスクリプト ブロック（呼び出し元の変数を参照できる）。
function Invoke-PocCase {
  param(
    [string]$Id,
    [string]$Title,
    [string]$Exe,
    [string[]]$ArgList = @(),
    [int]$TimeoutSec = 600,
    [string]$Check = '',
    [scriptblock]$Pre = $null,
    [scriptblock]$Post = $null
  )
  $ctx = $global:PocCtx
  Write-Info ("[{0}] {1} を開始" -f $Id, $Title)
  $exePath = Join-Path $ctx.BinDir $Exe
  $stdout = Join-Path $ctx.OutDir ("{0}_stdout.log" -f $Id)
  $stderr = Join-Path $ctx.OutDir ("{0}_stderr.log" -f $Id)
  $verdict = ''
  $code = -1
  $text = ''
  $watch = [System.Diagnostics.Stopwatch]::StartNew()
  try {
    if ($Pre) { & $Pre }
    if (-not (Test-Path -LiteralPath $exePath)) { throw "実行ファイルがない: $exePath" }
    $argLine = ($ArgList | ForEach-Object { ConvertTo-QuotedArg $_ }) -join ' '
    $params = @{
      FilePath = $exePath; WorkingDirectory = $ctx.BinDir; PassThru = $true; WindowStyle = 'Hidden'
      RedirectStandardOutput = $stdout; RedirectStandardError = $stderr
    }
    if ($argLine.Length -gt 0) { $params['ArgumentList'] = $argLine }
    $process = Start-Process @params
    $null = $process.Handle
    if ($process.WaitForExit($TimeoutSec * 1000)) {
      $process.WaitForExit()
      $code = $process.ExitCode
    } else {
      & taskkill.exe /T /F /PID $process.Id | Out-Null
      $verdict = 'タイムアウト'
    }
    if (Test-Path -LiteralPath $stdout) { $text = Get-Content -LiteralPath $stdout -Raw -Encoding UTF8 }
    if ($null -eq $text) { $text = '' }
    if ($verdict -eq '') {
      if ($code -ne 0) { $verdict = '失敗' }
      elseif ($Check -ne '') {
        if (& ("Test-{0}Ok" -f $Check) $text $code) { $verdict = '合格' } else { $verdict = '不合格' }
      } else { $verdict = '完了' }
    }
  } catch {
    $verdict = '失敗'
    Write-Info ("[{0}] 例外: {1}" -f $Id, $_)
  } finally {
    if ($Post) { try { & $Post } catch { } }
  }
  $watch.Stop()
  [void]$ctx.Results.Add([pscustomobject]@{
      Id = $Id; Title = $Title; Verdict = $verdict; Code = $code; Seconds = [math]::Round($watch.Elapsed.TotalSeconds, 1)
    })
  if ($verdict -in @('失敗', 'タイムアウト', '不合格')) { $ctx.Failed++ }
  Write-Info ("[{0}] {1}（{2} 秒）" -f $Id, $verdict, [math]::Round($watch.Elapsed.TotalSeconds, 1))
}

# 実行の後に呼ぶ。このスクリプトの実行中に作られたレポートを集め、summary.md を書き、終了コードを返す。
function Complete-PocTest {
  $ctx = $global:PocCtx
  $collected = Join-Path $ctx.OutDir 'poc-results'
  New-Item -ItemType Directory -Force -Path $collected | Out-Null
  foreach ($dir in @((Join-Path $ctx.BinDir 'poc-results'), (Join-Path (Join-Path $ctx.BinDir 'footprint') 'poc-results'))) {
    if (-not (Test-Path -LiteralPath $dir)) { continue }
    $label = ''
    if ($dir -like '*footprint*') { $label = 'footprint' }
    $dest = Join-Path $collected $label
    New-Item -ItemType Directory -Force -Path $dest | Out-Null
    Get-ChildItem -LiteralPath $dir -File | Where-Object { $_.LastWriteTime -ge $ctx.Start.AddSeconds(-1) } |
      Copy-Item -Destination $dest -Force
  }
  $profileFile = Join-Path $ctx.BinDir 'profile.txt'
  if ((Test-Path -LiteralPath $profileFile) -and ((Get-Item -LiteralPath $profileFile).LastWriteTime -ge $ctx.Start.AddSeconds(-1))) {
    Copy-Item -LiteralPath $profileFile -Destination $ctx.OutDir -Force
  }
  $lines = New-Object System.Collections.ArrayList
  [void]$lines.Add("# $($ctx.Name) のテスト結果")
  [void]$lines.Add('')
  [void]$lines.Add("- 実行日時: $($ctx.Start.ToString('yyyy-MM-dd HH:mm:ss zzz'))")
  [void]$lines.Add("- 識別: $($ctx.Tag)、規模: $($ctx.Size)")
  [void]$lines.Add("- PowerShell: $($PSVersionTable.PSVersion)、管理者権限: $(Test-Elevated)")
  try {
    $os = Get-CimInstance Win32_OperatingSystem
    [void]$lines.Add("- OS: $($os.Caption) ビルド $($os.BuildNumber)")
  } catch { }
  [void]$lines.Add('')
  [void]$lines.Add('| ID | 内容 | 判定 | 終了コード | 秒 |')
  [void]$lines.Add('| --- | --- | --- | --- | --- |')
  foreach ($r in $ctx.Results) {
    [void]$lines.Add(("| {0} | {1} | {2} | {3} | {4} |" -f $r.Id, ($r.Title -replace '\|', '/'), $r.Verdict, $r.Code, $r.Seconds))
  }
  $counts = $ctx.Results | Group-Object Verdict | ForEach-Object { "{0} {1}" -f $_.Name, $_.Count }
  [void]$lines.Add('')
  [void]$lines.Add("集計: $($counts -join '、')")
  Write-Utf8 (Join-Path $ctx.OutDir 'summary.md') ($lines -join "`r`n")
  Write-Info ("{0}: 完了。{1}" -f $ctx.Name, (Join-Path $ctx.OutDir 'summary.md'))
  Write-Info ("{0}: 失敗・不合格・タイムアウト {1} 件" -f $ctx.Name, $ctx.Failed)
  if ($ctx.Failed -gt 0) { return 1 }
  return 0
}

# 画面を持つアプリケーションを起動し、終了まで待つ（手動の項目で使う）。
function Start-PocApp {
  param([string]$Exe, [string[]]$ArgList = @())
  $ctx = $global:PocCtx
  $argLine = ($ArgList | ForEach-Object { ConvertTo-QuotedArg $_ }) -join ' '
  $params = @{ FilePath = (Join-Path $ctx.BinDir $Exe); WorkingDirectory = $ctx.BinDir; Wait = $true }
  if ($argLine.Length -gt 0) { $params['ArgumentList'] = $argLine }
  Start-Process @params
}
