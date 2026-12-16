<#
.SYNOPSIS
  PoC の Podman ビルドから、Windows での一連のテストの実行までを、止まらずに行う。

.DESCRIPTION
  1. 前提の確認（PowerShell、Podman、管理者権限でないこと）
  2. ビルド用イメージの作成（未作成のときのみ）
  3. コンテナ内で PoC をビルドし、dist\bin\poc に出力する
  4. dist\bin\poc の実行ファイルで、自動テストを順に実行する（失敗しても続ける）
  5. 結果を dist\verify\poc\<日時>_<識別>\ に集め、summary.md に判定をまとめる

  画面を操作して確かめる項目（PoC-06、PoC-09、PoC-11 の一部）は、自動では行わない。
  -IncludeInteractive を付けると、順に起動して案内する。

  Windows PowerShell 5.1 と PowerShell 7 の両方で動く書き方にしてある。
  ※ 作成した環境に PowerShell がなかったため、このスクリプトは未実行で、
     構文の検査もできていない。最初の実行で不具合があれば、ログを知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。省略時は、このスクリプトの 1 つ上のフォルダー。
.PARAMETER Tag
  実行した機器を区別する短い名前。個人を特定する名前は使わない。既定は win。
.PARAMETER Size
  測定の規模。Quick（数分）、Normal（既定。約 15 分）、Full（500 万件を含む。30 分以上）。
.PARAMETER SkipImage
  イメージの作成を省略する。
.PARAMETER SkipBuild
  ビルドを省略し、dist\bin\poc の既存の実行ファイルでテストする。
.PARAMETER SkipTests
  テストを省略し、ビルドだけを行う。
.PARAMETER Only
  実行する PoC の番号。例: -Only 01,07
.PARAMETER ScanRoot
  列挙と分布の集計の対象フォルダー。既定は、ドキュメント（なければ Roaming の AppData）。
.PARAMETER WatchRoot
  監視の試験の場所。この下に専用の作業フォルダー（poc-work-<PID>）を作り、実行後にそのフォルダーだけを削除する。既定は %TEMP%。
.PARAMETER IncludeInteractive
  画面を操作する項目を、順に起動して案内する（止まる）。
.PARAMETER StopOnError
  テストが失敗したら、そこで止める。
.PARAMETER AllowAdmin
  管理者権限で実行することを許す（PoC-07 の結果が、標準ユーザの結果ではなくなる）。

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File build\poc_run.ps1
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File build\poc_run.ps1 -Size Quick -Only 01,02
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [string]$Tag = 'win',
  [ValidateSet('Quick', 'Normal', 'Full')][string]$Size = 'Normal',
  [switch]$SkipImage,
  [switch]$SkipBuild,
  [switch]$SkipTests,
  [string[]]$Only = @(),
  [string]$ScanRoot = '',
  [string]$WatchRoot = '',
  [switch]$IncludeInteractive,
  [switch]$StopOnError,
  [switch]$AllowAdmin
)

$ErrorActionPreference = 'Continue'
# -File で渡すと、カンマ区切りの配列が 1 つの文字列になるため、ここで分割する。
$Only = @($Only | ForEach-Object { "$_" -split ',' } | Where-Object { $_ -ne '' })
# 既定値では $PSScriptRoot が空になる環境があるため、本体で求める。
if ($ProjectDir -eq '') {
  $scriptPath = $MyInvocation.MyCommand.Path
  if ([string]::IsNullOrEmpty($scriptPath)) { $scriptPath = $PSCommandPath }
  if ([string]::IsNullOrEmpty($scriptPath)) {
    Write-Error 'スクリプトの場所を判定できない。-ProjectDir にプロジェクトのルートを指定する。'
    exit 2
  }
  $ProjectDir = Split-Path -Parent (Split-Path -Parent $scriptPath)
}
$Stamp = Get-Date -Format 'yyyyMMdd_HHmmss'
$ProjectDir = (Resolve-Path -LiteralPath $ProjectDir).Path
# イメージの名前の版は、build\Containerfile の `FROM .../rust:X.Y.Z-...` から読む（版の正本は Containerfile だけ。
# scripts/check_rust_version.py が、他の記載との一致を検査する）。
$ContainerfileText = (Get-Content -LiteralPath (Join-Path (Join-Path $ProjectDir 'build') 'Containerfile') -Encoding UTF8) -join "`n"
$RustTag = [regex]::Match($ContainerfileText, '(?m)^FROM\s+\S*/rust:([^\s@]+)')
if (-not $RustTag.Success) {
  Write-Error 'build\Containerfile から Rust の版を読めない。'
  exit 2
}
$Image = 'localhost/furler-build:rust' + $RustTag.Groups[1].Value
$DistDir = Join-Path $ProjectDir 'dist'
$LogDir = Join-Path $DistDir 'logs'
$BinDir = Join-Path (Join-Path $DistDir 'bin') 'poc'
$ResultsDir = Join-Path (Join-Path (Join-Path $DistDir 'verify') 'poc') ("{0}_{1}" -f $Stamp, $Tag)
$script:Results = New-Object System.Collections.ArrayList
$script:Failed = 0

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

# コマンドを実行し、出力を画面とログに残す。終了コードを返す。
function Invoke-Logged {
  param([string]$Name, [string]$Exe, [string[]]$ArgList)
  $log = Join-Path $LogDir ("{0}_{1}.log" -f $Name, $Stamp)
  Write-Utf8 $log ("# command: {0} {1}`r`n# start: {2}`r`n" -f $Exe, ($ArgList -join ' '), (Get-Date -Format 'yyyy-MM-ddTHH:mm:sszzz'))
  $previous = $ErrorActionPreference
  $ErrorActionPreference = 'Continue'
  & $Exe @ArgList 2>&1 | ForEach-Object {
    $line = "$_"
    Write-Host $line
    Add-Content -Path $log -Value $line -Encoding UTF8
  }
  $code = $LASTEXITCODE
  $ErrorActionPreference = $previous
  Add-Content -Path $log -Value ("# exit: {0}" -f $code) -Encoding UTF8
  Copy-Item -LiteralPath $log -Destination (Join-Path $LogDir ("{0}_latest.log" -f $Name)) -Force
  return $code
}

function Get-EnvironmentText {
  $lines = New-Object System.Collections.ArrayList
  [void]$lines.Add("- 実行日時: $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss zzz')")
  [void]$lines.Add("- 識別: $Tag、規模: $Size")
  [void]$lines.Add("- PowerShell: $($PSVersionTable.PSVersion)")
  [void]$lines.Add("- 管理者権限: $(Test-Elevated)")
  try {
    $os = Get-CimInstance Win32_OperatingSystem
    [void]$lines.Add("- OS: $($os.Caption) ビルド $($os.BuildNumber)")
    $cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
    [void]$lines.Add("- CPU: $($cpu.Name)（論理 $($cpu.NumberOfLogicalProcessors)）")
    [void]$lines.Add("- メモリ: $([math]::Round($os.TotalVisibleMemorySize / 1MB, 1)) GiB")
    foreach ($d in (Get-CimInstance Win32_LogicalDisk)) {
      [void]$lines.Add("- ドライブ: $($d.DeviceID) $($d.FileSystem)（種別 $($d.DriveType)）")
    }
  } catch { [void]$lines.Add("- CIM の取得に失敗: $_") }
  try {
    Add-Type -AssemblyName System.Windows.Forms
    [void]$lines.Add("- モニター数: $([System.Windows.Forms.Screen]::AllScreens.Count)")
  } catch { }
  try {
    $fs = Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem' -ErrorAction Stop
    [void]$lines.Add("- LongPathsEnabled: $($fs.LongPathsEnabled)")
  } catch { [void]$lines.Add('- LongPathsEnabled: 取得できない') }
  try {
    $ci = Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\CI\Policy' -ErrorAction Stop
    [void]$lines.Add("- VerifiedAndReputablePolicyState: $($ci.VerifiedAndReputablePolicyState)（値の意味は未確認。記録のみ）")
  } catch { [void]$lines.Add('- VerifiedAndReputablePolicyState: 取得できない') }
  try {
    $mp = Get-MpComputerStatus -ErrorAction Stop
    [void]$lines.Add("- Defender: リアルタイム保護 $($mp.RealTimeProtectionEnabled)")
  } catch { [void]$lines.Add('- Defender: 取得できない') }
  try {
    $podmanVersion = (& podman --version 2>&1) -join ' '
    [void]$lines.Add("- Podman: $podmanVersion")
  } catch { }
  return ($lines -join "`r`n")
}

# 1 つのテスト項目を実行して、結果を記録する。
function Invoke-Step {
  param([hashtable]$Step)
  if ($Only.Count -gt 0 -and ($Only -notcontains $Step.Poc)) { return }
  Write-Info ("[{0}] {1} を開始" -f $Step.Id, $Step.Title)
  $exe = Join-Path $BinDir $Step.Exe
  $stdout = Join-Path $ResultsDir ("{0}_stdout.log" -f $Step.Id)
  $stderr = Join-Path $ResultsDir ("{0}_stderr.log" -f $Step.Id)
  $verdict = ''
  $code = -1
  $text = ''
  $watch = [System.Diagnostics.Stopwatch]::StartNew()
  try {
    if ($Step.Pre) { & $Step.Pre }
    if (-not (Test-Path -LiteralPath $exe)) { throw "実行ファイルがない: $exe" }
    $argLine = ($Step.Args | ForEach-Object { ConvertTo-QuotedArg $_ }) -join ' '
    $params = @{
      FilePath = $exe; WorkingDirectory = $BinDir; PassThru = $true; WindowStyle = 'Hidden'
      RedirectStandardOutput = $stdout; RedirectStandardError = $stderr
    }
    if ($argLine.Length -gt 0) { $params['ArgumentList'] = $argLine }
    $process = Start-Process @params
    $null = $process.Handle
    if ($process.WaitForExit($Step.TimeoutSec * 1000)) {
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
      elseif ($Step.Check) {
        $ok = & $Step.Check $text $code
        if ($null -eq $ok) { $verdict = '完了' } elseif ($ok) { $verdict = '合格' } else { $verdict = '不合格' }
      } else { $verdict = '完了' }
    }
  } catch {
    $verdict = '失敗'
    Write-Info ("[{0}] 例外: {1}" -f $Step.Id, $_)
  } finally {
    if ($Step.Post) { try { & $Step.Post } catch { } }
  }
  $watch.Stop()
  [void]$script:Results.Add([pscustomobject]@{
      Id = $Step.Id; Poc = $Step.Poc; Title = $Step.Title; Verdict = $verdict
      Code = $code; Seconds = [math]::Round($watch.Elapsed.TotalSeconds, 1)
    })
  if ($verdict -in @('失敗', 'タイムアウト', '不合格')) { $script:Failed++ }
  Write-Info ("[{0}] {1}（{2} 秒）" -f $Step.Id, $verdict, [math]::Round($watch.Elapsed.TotalSeconds, 1))
  if ($StopOnError -and $verdict -in @('失敗', 'タイムアウト', '不合格')) {
    throw "StopOnError: $($Step.Id) が $verdict"
  }
}

# ---- 判定の関数 ------------------------------------------------------------

$CheckSemantics = { param($t, $c) ($c -eq 0) -and ($t -match '不一致: 0 件') }
$CheckKeys = { param($t, $c) ($c -eq 0) -and ($t -match '不一致 0 件') }
$CheckDisplay = {
  param($t, $c)
  ($c -eq 0) -and ($t -match '拡張子が失われた: 0 件') -and ($t -match '結合文字の直前で切れた: 0 件')
}
$CheckCorrupt = {
  param($t, $c)
  $bad = $false
  foreach ($line in ($t -split "`n")) {
    if ($line -match '^\|[^|]+\|[^|]+\|\s*(\d+)\s*\|\s*(\d+)\s*\|\s*(\d+)\s*\|') {
      if ([int]$Matches[1] -ne 0 -or [int]$Matches[3] -ne 0) { $bad = $true }
    }
  }
  (-not $bad)
}
$CheckAtomic = { param($t, $c) ($c -eq 0) -and ($t -match '壊れたスナップショットが残った: 0 回') }
$CheckStress = { param($t, $c) ($c -eq 0) -and ($t -notmatch '検出されない欠落') }
$CheckSelftest = {
  param($t, $c)
  $bad = $false
  foreach ($line in ($t -split "`n")) {
    if ($line -match '^\|\s*(作成|内容の変更|名前変更|別フォルダーへの移動[^|]*|削除)\s*\|\s*(\d+)\s*\|\s*(\d+)\s*\|') {
      if ([int]$Matches[2] -ne [int]$Matches[3]) { $bad = $true }
    }
  }
  (-not $bad)
}
$CheckDiff = { param($t, $c) ($c -eq 0) -and ($t -match '追加の見逃し 0 件、削除の見逃し 0 件') }

function Get-Steps {
  $c = switch ($Size) {
    'Quick' { @{ Index = 100000; Updates = 200000; Snap = 100000; Atomic = 30; Perf = 500000; Stress = 5000; Ops = 50 } }
    'Full' { @{ Index = 500000; Updates = 1000000; Snap = 500000; Atomic = 200; Perf = 5000000; Stress = 50000; Ops = 200 } }
    default { @{ Index = 500000; Updates = 1000000; Snap = 500000; Atomic = 100; Perf = 1000000; Stress = 20000; Ops = 200 } }
  }
  $bench = 'poc-bench.exe'
  $watchExe = 'poc-watch.exe'
  $exec = 'poc-exec.exe'
  $tree = Join-Path $WatchRoot 'difftree'
  $snap = Join-Path $WatchRoot 'snapshot.txt'
  # Pre のブロックは Get-Steps の終了後に実行されるため、局所変数は参照できない。ブロック内で求め直す。
  $steps = New-Object System.Collections.ArrayList
  function Add-Step { param([hashtable]$s) [void]$steps.Add($s) }

  Add-Step @{ Id = 'A01'; Poc = '01'; Title = '索引と検索の性能'; Exe = $bench; Args = @('index', '--count', "$($c.Index)", '--tag', $Tag); TimeoutSec = 1800 }
  Add-Step @{ Id = 'A02'; Poc = '01'; Title = '変更の適用の費用（名前のみ）'; Exe = $bench; Args = @('updates', '--count', "$($c.Updates)", '--path-mode', 'name', '--tag', $Tag); TimeoutSec = 900 }
  Add-Step @{ Id = 'A03'; Poc = '01'; Title = '変更の適用の費用（ディレクトリ表）'; Exe = $bench; Args = @('updates', '--count', "$($c.Updates)", '--path-mode', 'p2', '--tag', $Tag); TimeoutSec = 900 }
  if ($Size -eq 'Full') {
    Add-Step @{ Id = 'A04'; Poc = '01'; Title = '500 万件の索引と検索'; Exe = $bench; Args = @('index', '--count', '5000000', '--variants', 'b,p2', '--iterations', '50', '--tag', $Tag); TimeoutSec = 3600 }
  }
  Add-Step @{ Id = 'A05'; Poc = '02'; Title = 'スナップショットの圧縮と復元'; Exe = $bench; Args = @('snapshot', '--count', "$($c.Snap)", '--codecs', 'raw,ruzstd,lz4,deflate', '--tag', $Tag); TimeoutSec = 1800 }
  Add-Step @{ Id = 'A06'; Poc = '02'; Title = 'スナップショットの破損への耐性'; Exe = $bench; Args = @('snapshot-corrupt', '--tag', $Tag); TimeoutSec = 600; Check = $CheckCorrupt }
  Add-Step @{ Id = 'A07'; Poc = '02'; Title = '原子的な保存（強制終了）'; Exe = $bench; Args = @('atomic', '--iterations', "$($c.Atomic)", '--dir', (Join-Path $WatchRoot 'atomic'), '--count', '20000', '--tag', $Tag); TimeoutSec = 1800; Check = $CheckAtomic }
  if ($Size -eq 'Full') {
    Add-Step @{ Id = 'A08'; Poc = '02'; Title = '500 万件のスナップショット'; Exe = $bench; Args = @('snapshot', '--count', '5000000', '--codecs', 'raw,ruzstd,deflate', '--tag', $Tag); TimeoutSec = 3600 }
  }
  Add-Step @{ Id = 'A09'; Poc = '03'; Title = 'パターンの意味'; Exe = $bench; Args = @('pattern', 'semantics', '--tag', $Tag); TimeoutSec = 300; Check = $CheckSemantics }
  Add-Step @{ Id = 'A10'; Poc = '03'; Title = '正規表現の計算量'; Exe = $bench; Args = @('pattern', 'redos', '--tag', $Tag); TimeoutSec = 900 }
  Add-Step @{ Id = 'A11'; Poc = '03'; Title = 'パターンの走査性能'; Exe = $bench; Args = @('pattern', 'perf', '--count', "$($c.Perf)", '--tag', $Tag); TimeoutSec = 1800 }
  Add-Step @{ Id = 'A12'; Poc = '03'; Title = '孤立したサロゲートの扱い'; Exe = $bench; Args = @('pattern', 'utf16', '--tag', $Tag); TimeoutSec = 120 }
  Add-Step @{ Id = 'A13'; Poc = '04'; Title = '安全な表示'; Exe = $bench; Args = @('display', '--tag', $Tag); TimeoutSec = 300; Check = $CheckDisplay }
  Add-Step @{ Id = 'A14'; Poc = '05'; Title = '設定の解析方式'; Exe = $bench; Args = @('config', '--tag', $Tag); TimeoutSec = 600 }
  Add-Step @{ Id = 'A15'; Poc = '05'; Title = 'キー表記と割り当て'; Exe = $bench; Args = @('keys', '--tag', $Tag); TimeoutSec = 120; Check = $CheckKeys }
  Add-Step @{ Id = 'A16'; Poc = '01'; Title = '実際の名前の分布の集計'; Exe = $bench; Args = @('scanstat', $ScanRoot, '--profile-out', 'profile.txt'); TimeoutSec = 1800 }
  Add-Step @{ Id = 'A17'; Poc = '01'; Title = '実際の分布での索引と検索'; Exe = $bench; Args = @('index', '--count', "$($c.Index)", '--profile', 'profile.txt', '--variants', 'b,p2', '--tag', "$Tag-real"); TimeoutSec = 1800 }

  Add-Step @{ Id = 'A20'; Poc = '07'; Title = '監視と列挙の可否'; Exe = $watchExe; Args = @('access'); TimeoutSec = 120 }
  Add-Step @{ Id = 'A21'; Poc = '07'; Title = '変更の通知の遅延'; Exe = $watchExe; Args = @('selftest', $WatchRoot, '--ops', "$($c.Ops)"); TimeoutSec = 600; Check = $CheckSelftest }
  Add-Step @{ Id = 'A22'; Poc = '07'; Title = '大量の変更と溢れ'; Exe = $watchExe; Args = @('stress', $WatchRoot, '--files', "$($c.Stress)"); TimeoutSec = 1800; Check = $CheckStress }
  Add-Step @{ Id = 'A22b'; Poc = '07'; Title = '読み取りを遅らせた溢れの検出'; Exe = $watchExe; Args = @('stress', $WatchRoot, '--files', "$($c.Stress)", '--stall-ms', '50'); TimeoutSec = 1800; Check = $CheckStress }
  Add-Step @{ Id = 'A23'; Poc = '07'; Title = '列挙の速度（1 回目）'; Exe = $watchExe; Args = @('enum', $ScanRoot); TimeoutSec = 3600 }
  Add-Step @{ Id = 'A24'; Poc = '07'; Title = '列挙の速度（2 回目）'; Exe = $watchExe; Args = @('enum', $ScanRoot); TimeoutSec = 3600 }
  Add-Step @{
    Id = 'A28'; Poc = '07'; Title = '循環するジャンクションの列挙'; Exe = $watchExe
    Args = @('enum', (Join-Path $WatchRoot 'loop'), '--method', 'fast'); TimeoutSec = 60
    Pre = {
      $loopRoot = Join-Path $WatchRoot 'loop'
      New-Item -ItemType Directory -Force -Path (Join-Path $loopRoot 'a') | Out-Null
      New-Item -ItemType Junction -Path (Join-Path $loopRoot 'a\back') -Target $loopRoot | Out-Null
    }
  }
  Add-Step @{ Id = 'A25'; Poc = '07'; Title = '260 文字を超えるパス'; Exe = $watchExe; Args = @('deep', $WatchRoot); TimeoutSec = 300 }
  Add-Step @{
    Id = 'A26'; Poc = '07'; Title = '差分走査の準備（スナップショットの保存）'; Exe = $watchExe
    Args = @('enum', $tree, '--method', 'fast', '--save', $snap); TimeoutSec = 300
    Pre = {
      $tree = Join-Path $WatchRoot 'difftree'
      if (Test-Path -LiteralPath $tree) { Remove-Item -LiteralPath $tree -Recurse -Force }
      for ($d = 0; $d -lt 50; $d++) {
        $dir = Join-Path $tree ("d{0:D2}\sub" -f $d)
        New-Item -ItemType Directory -Path $dir -Force | Out-Null
        for ($f = 0; $f -lt 40; $f++) { [System.IO.File]::WriteAllText((Join-Path $dir ("f{0:D3}.txt" -f $f)), 'x') }
      }
    }
  }
  Add-Step @{
    Id = 'A27'; Poc = '07'; Title = '差分走査と枝刈りの見逃し'; Exe = $watchExe
    Args = @('diff', $tree, '--snapshot', $snap, '--prune'); TimeoutSec = 300; Check = $CheckDiff
    Pre = {
      # 追加 20 件、削除 10 件、フォルダーの名前変更 1 件を、スナップショットの後に行う。
      $tree = Join-Path $WatchRoot 'difftree'
      Start-Sleep -Seconds 2
      for ($f = 100; $f -lt 120; $f++) { [System.IO.File]::WriteAllText((Join-Path $tree ("d03\sub\g{0:D3}.txt" -f $f)), 'x') }
      for ($f = 0; $f -lt 10; $f++) { Remove-Item -LiteralPath (Join-Path $tree ("d07\sub\f{0:D3}.txt" -f $f)) -Force }
      Rename-Item -LiteralPath (Join-Path $tree 'd10') -NewName 'd10_renamed'
      [System.IO.File]::WriteAllText((Join-Path $tree 'd20\sub\deep_new.txt'), 'x')
    }
  }

  Add-Step @{ Id = 'A30'; Poc = '08'; Title = '特殊な名前のファイルの作成'; Exe = $exec; Args = @('make-files'); TimeoutSec = 120 }
  Add-Step @{ Id = 'A31'; Poc = '08'; Title = '引数の引用（全経路）'; Exe = $exec; Args = @('quote'); TimeoutSec = 900 }
  Add-Step @{ Id = 'A32'; Poc = '08'; Title = 'パスの正準化と短い名前'; Exe = $exec; Args = @('canon', 'C:\Windows\..\Windows\System32', 'C:\PROGRA~1', $env:TEMP, '.', 'C:/Windows//System32/'); TimeoutSec = 60 }
  $runInputs = @('notepad', 'notepad a.txt', '"C:\Program Files\x\y.exe" arg', 'C:\Program Files\x y\z.exe', '%USERPROFILE%', 'https://example.com', 'mailto:a@example.com', 'ms-settings:', 'shell:startup', '\\server\share\x', 'not_exist_command')
  $n = 0
  foreach ($runInput in $runInputs) {
    $n++
    Add-Step @{ Id = ('A33_{0:D2}' -f $n); Poc = '08'; Title = "実行モードの解釈: $runInput"; Exe = $exec; Args = @('runmode', $runInput, '--dry'); TimeoutSec = 60 }
  }
  Add-Step @{ Id = 'A34'; Poc = '08'; Title = '存在しない対象の実行'; Exe = $exec; Args = @('assoc', 'C:\poc_not_exist_12345.xyz'); TimeoutSec = 60 }
  Add-Step @{
    Id = 'A35'; Poc = '08'; Title = '関連付けのない拡張子の実行'; Exe = $exec
    Args = @('assoc', (Join-Path $WatchRoot 'noassoc.pocnoassoc')); TimeoutSec = 60
    Pre = { [System.IO.File]::WriteAllText((Join-Path $WatchRoot 'noassoc.pocnoassoc'), 'x') }
  }

  $footprints = @()
  $fpDir = Join-Path $BinDir 'footprint'
  if (Test-Path -LiteralPath $fpDir) { $footprints = Get-ChildItem -LiteralPath $fpDir -Filter '*.exe' | Sort-Object Name }
  foreach ($fp in $footprints) {
    Add-Step @{ Id = ('A40_' + $fp.BaseName); Poc = '10'; Title = ('フットプリント: ' + $fp.BaseName); Exe = ('footprint\' + $fp.Name); Args = @('--seconds', '3'); TimeoutSec = 60 }
  }

  return $steps
}

# 画面を操作する項目を、順に起動して案内する。
function Invoke-Interactive {
  $items = @(
    @{ Poc = '06'; Exe = 'poc-window.exe'; Args = @('--hotkey', 'Win+Ctrl+I', '--activate', '1'); Sheet = 'poc06_window_hotkey_sheet.md'
       Guide = '呼び出しキー、前面化、IME、DPI、閉じる動作を確かめる。他の前面化の方式は、--activate 2〜4 で再起動する。終了は通知領域のアイコンのメニュー。' },
    @{ Poc = '09'; Exe = 'poc-mock.exe'; Args = @('--source', 'startmenu', '--source', 'evil'); Sheet = 'poc09_mock_feedback.md'
       Guide = 'docs/poc/poc09_ui_mock.md の 16 のシナリオを実施する。設定は mock.toml。終了は通知領域のアイコンのメニュー。' },
    @{ Poc = '08'; Exe = 'poc-exec.exe'; Args = @('assoc', 'C:\Windows\notepad.exe', $env:TEMP); Sheet = 'poc08_exec_sheet.md'
       Guide = '関連付けの実行と、起動したアプリケーションが前面に出るかを確かめる。.txt、.pdf、.png、.lnk なども、poc-exec assoc で試す。' }
  )
  foreach ($item in $items) {
    if ($Only.Count -gt 0 -and ($Only -notcontains $item.Poc)) { continue }
    Write-Info ("【PoC-{0}】{1}" -f $item.Poc, $item.Guide)
    Write-Info ("チェックシート: docs\poc\templates\{0}" -f $item.Sheet)
    Read-Host '準備ができたら Enter を押す' | Out-Null
    $argLine = ($item.Args | ForEach-Object { ConvertTo-QuotedArg $_ }) -join ' '
    Start-Process -FilePath (Join-Path $BinDir $item.Exe) -ArgumentList $argLine -WorkingDirectory $BinDir -Wait
  }
}

function Write-Summary {
  param([string]$BuildNote)
  $lines = New-Object System.Collections.ArrayList
  [void]$lines.Add('# PoC の自動テストの結果')
  [void]$lines.Add('')
  [void]$lines.Add('## 実行環境')
  [void]$lines.Add('')
  [void]$lines.Add((Get-EnvironmentText))
  [void]$lines.Add('')
  [void]$lines.Add('## ビルド')
  [void]$lines.Add('')
  [void]$lines.Add($BuildNote)
  [void]$lines.Add('')
  [void]$lines.Add('## テスト項目')
  [void]$lines.Add('')
  [void]$lines.Add('| ID | PoC | 内容 | 判定 | 終了コード | 秒 |')
  [void]$lines.Add('| --- | --- | --- | --- | --- | --- |')
  foreach ($r in $script:Results) {
    [void]$lines.Add(("| {0} | {1} | {2} | {3} | {4} | {5} |" -f $r.Id, $r.Poc, ($r.Title -replace '\|', '/'), $r.Verdict, $r.Code, $r.Seconds))
  }
  $counts = $script:Results | Group-Object Verdict | ForEach-Object { "{0} {1}" -f $_.Name, $_.Count }
  [void]$lines.Add('')
  [void]$lines.Add("集計: $($counts -join '、')")
  [void]$lines.Add('')
  [void]$lines.Add('判定の意味: 合格 = 自動の基準を満たした、不合格 = 基準を満たさない、失敗 = 実行に失敗、タイムアウト、完了 = 実行できた（数値の判定は人が行う）。')
  [void]$lines.Add('')
  [void]$lines.Add('## 実行ファイルの大きさ')
  [void]$lines.Add('')
  [void]$lines.Add('| ファイル | バイト |')
  [void]$lines.Add('| --- | --- |')
  foreach ($f in (Get-ChildItem -LiteralPath $BinDir -Recurse -Filter '*.exe' -ErrorAction SilentlyContinue | Sort-Object FullName)) {
    $relative = $f.FullName.Substring($BinDir.Length).TrimStart('\')
    [void]$lines.Add(("| {0} | {1} |" -f $relative, $f.Length))
  }
  [void]$lines.Add('')
  [void]$lines.Add('## 手動で行う項目')
  [void]$lines.Add('')
  [void]$lines.Add('- PoC-06 ウィンドウ、ホットキー、IME: docs/poc/templates/poc06_window_hotkey_sheet.md')
  [void]$lines.Add('- PoC-09 操作モック: docs/poc/templates/poc09_mock_feedback.md')
  [void]$lines.Add('- PoC-08 の関連付けの実行（アプリケーションが開く項目）: docs/poc/templates/poc08_exec_sheet.md')
  [void]$lines.Add('- PoC-11 配布と実行制限: docs/poc/templates/poc11_distribution_sheet.md')
  [void]$lines.Add('- 手順は docs/poc/poc_runbook.md、項目の一覧は docs/poc/poc_test_items.md')
  Write-Utf8 (Join-Path $ResultsDir 'summary.md') ($lines -join "`r`n")
}

# ---- 本体 ------------------------------------------------------------------

function Invoke-Main {
  New-Item -ItemType Directory -Force -Path $LogDir, $BinDir, $ResultsDir | Out-Null
  Write-Info "プロジェクト: $ProjectDir"
  Write-Info "結果の出力先: $ResultsDir"
  if ((Test-Elevated) -and -not $AllowAdmin) {
    Write-Error '管理者権限で実行されている。PoC-07 は標準ユーザで行う必要がある。通常の PowerShell で再実行するか、-AllowAdmin を付ける。'
    return 2
  }
  $buildNote = '省略'
  if (-not $SkipBuild) {
    if (-not (Get-Command podman -ErrorAction SilentlyContinue)) {
      Write-Error 'podman が見つからない。Podman をインストールし、podman machine を起動してから再実行する。'
      return 2
    }
    & podman info *> $null
    if ($LASTEXITCODE -ne 0) {
      Write-Error 'podman info に失敗した。podman machine init と podman machine start を実行してから再実行する。'
      return 2
    }
    if (-not $SkipImage) {
      & podman image exists $Image
      if ($LASTEXITCODE -ne 0) {
        Write-Info 'ビルド用イメージを作成する（数分かかる）'
        $code = Invoke-Logged -Name 'image' -Exe 'podman' -ArgList @('build', '--tag', $Image, '--file', (Join-Path (Join-Path $ProjectDir 'build') 'Containerfile'), (Join-Path $ProjectDir 'build'))
        if ($code -ne 0) { Write-Error "イメージの作成に失敗した（終了コード $code）。dist\logs\image_latest.log を確認する。"; return 1 }
      } else { Write-Info 'ビルド用イメージは作成済み' }
    }
    Write-Info 'コンテナで PoC をビルドする（初回は依存の取得のため数分かかる）'
    $code = Invoke-Logged -Name 'poc' -Exe 'podman' -ArgList @(
      'run', '--rm', '--cap-drop=all', '--security-opt=no-new-privileges',
      '--volume', ("{0}:/work" -f $ProjectDir), '--workdir', '/work',
      '--env', 'CARGO_HOME=/work/dist/cargo-home', $Image, 'bash', 'build/poc_build.sh')
    if ($code -ne 0) { Write-Error "PoC のビルドに失敗した（終了コード $code）。dist\logs\poc_latest.log を確認する。"; return 1 }
    $buildNote = "成功（ログ: dist\logs\poc_$Stamp.log）"
  }
  $required = @('poc-bench.exe', 'poc-watch.exe', 'poc-exec.exe', 'argecho.exe', 'poc-window.exe', 'poc-mock.exe', 'mock.toml')
  $missing = $required | Where-Object { -not (Test-Path -LiteralPath (Join-Path $BinDir $_)) }
  if ($missing) { Write-Error ("dist\bin\poc に不足: {0}" -f ($missing -join ', ')); return 1 }
  if ($SkipTests) { Write-Info 'テストを省略した'; return 0 }

  if ($ScanRoot -eq '') {
    $ScanRoot = [Environment]::GetFolderPath('MyDocuments')
    if (-not (Test-Path -LiteralPath $ScanRoot)) { $ScanRoot = $env:APPDATA }
  }
  if ($WatchRoot -eq '') { $WatchRoot = $env:TEMP }
  # 指定された場所の既存の内容を消さないよう、専用のサブフォルダーを作業フォルダーにする。
  $WatchRoot = Join-Path $WatchRoot ("poc-work-{0}" -f $PID)
  New-Item -ItemType Directory -Force -Path $WatchRoot | Out-Null
  Write-Info "列挙の対象: $ScanRoot（結果には名前とパスを含めない）"
  Write-Info "作業フォルダー: $WatchRoot"

  $previousResults = Join-Path $BinDir 'poc-results'
  if ((Test-Path -LiteralPath $previousResults) -and (Get-ChildItem -LiteralPath $previousResults -Force | Select-Object -First 1)) {
    Move-Item -LiteralPath $previousResults -Destination (Join-Path $BinDir ("poc-results_before_{0}" -f $Stamp))
  }
  Write-Utf8 (Join-Path $ResultsDir 'environment.md') (Get-EnvironmentText)

  try {
    foreach ($step in (Get-Steps)) { Invoke-Step $step }
    if ($IncludeInteractive) { Invoke-Interactive }
  } catch {
    Write-Info ("中断: {0}" -f $_)
  } finally {
    $collected = Join-Path $ResultsDir 'poc-results'
    New-Item -ItemType Directory -Force -Path $collected | Out-Null
    if (Test-Path -LiteralPath $previousResults) { Copy-Item -Path (Join-Path $previousResults '*') -Destination $collected -Recurse -Force }
    $fpResults = Join-Path (Join-Path $BinDir 'footprint') 'poc-results'
    if (Test-Path -LiteralPath $fpResults) {
      $fpCollected = Join-Path $collected 'footprint'
      New-Item -ItemType Directory -Force -Path $fpCollected | Out-Null
      Copy-Item -Path (Join-Path $fpResults '*') -Destination $fpCollected -Recurse -Force
    }
    $profileFile = Join-Path $BinDir 'profile.txt'
    if (Test-Path -LiteralPath $profileFile) { Copy-Item -LiteralPath $profileFile -Destination $ResultsDir -Force }
    Get-ChildItem -Path $LogDir -Filter '*_latest.log' | Copy-Item -Destination $ResultsDir -Force
    Write-Summary -BuildNote $buildNote
    Remove-Item -LiteralPath $WatchRoot -Recurse -Force -ErrorAction SilentlyContinue
  }
  Write-Info ("完了。判定の一覧: {0}" -f (Join-Path $ResultsDir 'summary.md'))
  Write-Info ("失敗・不合格・タイムアウト: {0} 件" -f $script:Failed)
  if ($script:Failed -gt 0) { return 1 }
  return 0
}

# 関数内の想定外の出力が混ざっても、終了コードは最後の値とする。
$exitCode = @(Invoke-Main)[-1]
exit ([int]$exitCode)
