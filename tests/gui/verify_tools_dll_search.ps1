<#
.SYNOPSIS
  診断ツール（furler-report.exe、furler-inspect.exe）が、実行ファイルのフォルダーに置かれた同名の DLL を
  読み込まないことを確かめる（nfr の要件 1.7。 全体レビュー ACT-09）。
  手順と期待は tests\gui\README.md の「診断ツールの DLL の探索先」。 判定は scripts\check_gui_evidence.py が行う。

.DESCRIPTION
  診断ツールは終了が速く、終了の前に、読み込み済みの DLL の一覧を取れない。 そこで、標準出力を読まない起動で、出力を詰まらせ
  （パイプの上限は約 4 KB）、プロセスを生かしたまま Modules を読む。
    1 回目: dist\bin\tools の実行ファイルを %TEMP% の空のフォルダーに複製して起動し、System32 から読み込まれた DLL の名前を集める。
    次に、同じ名前の本物の DLL（System32 のファイル）を、実行ファイルのフォルダーに複製する。 偽の DLL は作らない。
    2 回目: 起動し直し、実行ファイルのフォルダーから読み込まれた DLL が 0 個であることを確かめる。
  furler-inspect には、合成の履歴ファイル（300 件。 作業用のフォルダーの中）を渡す。 実際の保存先（%LOCALAPPDATA%\Furler）は読まない。
  furler-report は、実際の保存先を読み取る（出力が詰まる大きさになる必要がある。 詰まらずに終了したときは、前提の項目が FAIL になる）。

  Windows の設定とレジストリは変えない。 作業用のフォルダーは、終わりに消す。 Furler の起動は、不要である（起動中は、中止する）。
  結果は dist\verify\tools_dll_search\<日時>[_<Label>]\ に出る（modules.csv に、ツールごとの読み込み元）。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 不具合があれば、画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER WaitMs
  起動の後、DLL の読み込みを待つ時間（ミリ秒）。 既定 1500。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(300, 30000)][int]$WaitMs = 1500
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
$Utf8 = New-Object System.Text.UTF8Encoding($false)
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')
. (Join-Path $PSScriptRoot 'gui_history.ps1')

$System32 = Join-Path $env:SystemRoot 'System32'
$ToolsDir = Join-Path $ProjectDir 'dist\bin\tools'
$HistoryEntries = 300   # 出力が、パイプの上限（約 4 KB）を超える件数

# ツールを起動し、標準出力を読まずに、出力を詰まらせる。 生きている間に、読み込まれた DLL のパスの一覧を返す。
# 待つ間に終了した（出力が詰まらなかった）ときは、$null。 終わりに、プロセスを終了させる。
function Get-ToolModules([string]$Folder, [string]$Exe, [string[]]$ToolArgs) {
  $psi = New-Object System.Diagnostics.ProcessStartInfo
  $psi.FileName = (Join-Path $Folder $Exe)
  $psi.Arguments = ($ToolArgs | ForEach-Object { '"' + $_ + '"' }) -join ' '
  $psi.WorkingDirectory = $Folder
  $psi.UseShellExecute = $false
  $psi.RedirectStandardOutput = $true
  $psi.CreateNoWindow = $true
  $p = [System.Diagnostics.Process]::Start($psi)
  try {
    Start-Sleep -Milliseconds $WaitMs
    if ($p.HasExited) { return $null }
    return @($p.Modules | ForEach-Object { $_.FileName } | Where-Object { $_ -like '*.dll' })
  } finally {
    if (-not $p.HasExited) { $p.Kill() }
    $p.Dispose()
  }
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'tools_dll_search' -Label $Label -SettleMs 800
$work = Join-Path $env:TEMP ('furler-tools-dll-' + (Get-Date -Format 'yyyyMMddHHmmss'))
try {
  [void](New-Item -ItemType Directory -Path $work)
  foreach ($n in 'furler-report.exe', 'furler-inspect.exe') {
    $src = Join-Path $ToolsDir $n
    if (-not (Test-Path -LiteralPath $src)) { throw "$n がない: $src（先にビルドする）" }
    Copy-Item -LiteralPath $src -Destination (Join-Path $work $n)
  }
  $entries = 1..$HistoryEntries | ForEach-Object { [pscustomobject]@{ Path = ('C:\furler-synthetic\dir\file_{0:D4}.txt' -f $_); Count = $_; Last = 1700000000 + $_ } }
  $historyFile = Join-Path $work 'history.bin'
  [System.IO.File]::WriteAllBytes($historyFile, (New-HistoryBytes $entries))

  $cases = @(
    @{ Exe = 'furler-inspect.exe'; ToolArgs = @($historyFile, '--list', '--limit', '0'); IdPre = 'TD-INSPECT-PRE'; IdLoaded = 'TD-INSPECT-LOADED' },
    @{ Exe = 'furler-report.exe'; ToolArgs = @('--full'); IdPre = 'TD-REPORT-PRE'; IdLoaded = 'TD-REPORT-LOADED' }
  )
  $rows = @('tool,dll,loaded_from')
  foreach ($c in $cases) {
    Save-Step $c.Exe
    $first = Get-ToolModules $work $c.Exe $c.ToolArgs
    $names = @()
    if ($first) {
      $names = @($first | Where-Object { (Split-Path -Parent $_) -eq $System32 } | ForEach-Object { Split-Path -Leaf $_ } | Sort-Object -Unique)
    }
    $actual = if ($null -eq $first) { '起動の直後に終了した（出力が詰まらなかった）' } else { "$($names.Count) 個" }
    Test-Check $c.IdPre 'nfr/1.7' "前提: $($c.Exe) が、出力で詰まった状態で、System32 の DLL を読み込んでいる" '1 個以上' $actual ($names.Count -ge 1)

    $copied = @()
    foreach ($n in $names) {
      $dest = Join-Path $work $n
      if (-not (Test-Path -LiteralPath $dest)) { Copy-Item -LiteralPath (Join-Path $System32 $n) -Destination $dest; $copied += $dest }
    }
    $second = Get-ToolModules $work $c.Exe $c.ToolArgs
    if ($null -eq $second) {
      Test-Check $c.IdLoaded 'nfr/1.7' "$($c.Exe): 実行ファイルのフォルダーに置いた同名の DLL を、読み込まない" '0 個' '2 回目の起動の直後に終了した' $false
    } else {
      $bad = @($second | Where-Object { (Split-Path -Parent $_) -eq $work } | ForEach-Object { Split-Path -Leaf $_ } | Sort-Object -Unique)
      foreach ($d in $second) { $rows += ('{0},{1},{2}' -f $c.Exe, (Split-Path -Leaf $d), $(if ((Split-Path -Parent $d) -eq $work) { 'app_folder' } else { Split-Path -Parent $d })) }
      Test-Check $c.IdLoaded 'nfr/1.7' "$($c.Exe): 実行ファイルのフォルダーに置いた同名の DLL を、読み込まない" '0 個' "$($bad.Count) 個: $($bad -join ' ')" ($bad.Count -eq 0)
    }
    $copied | Remove-Item -Force -ErrorAction SilentlyContinue
  }
  Set-Content -LiteralPath (Join-Path $script:Out 'modules.csv') -Encoding UTF8 -Value $rows
} catch {
  Save-Abort $_
  throw
} finally {
  if (Test-Path -LiteralPath $work) {
    Start-Sleep -Milliseconds 500
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $work) { Write-Warning "作業用のフォルダーを消せなかった: $work" }
  }
  Complete-UiVerify -Summary @("wait_ms: $WaitMs")
}
Write-Info '次に、python3 scripts\check_gui_evidence.py で、判定を集計する（出力先は、上の「記録:」の行）。'
