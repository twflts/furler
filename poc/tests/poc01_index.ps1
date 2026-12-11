<#
.SYNOPSIS
  PoC-01 索引と検索の性能（テスト ケース A01〜A04、A16、A17）。
.DESCRIPTION
  poc-bench で、索引の構成、検索の速度、変更の適用の費用、実際のファイル名の分布を測る。
  判定は、数値を docs\poc\poc01_index_search_perf.md の判定の基準（案）と比べて人が行う。
.PARAMETER ScanRoot
  名前の分布を集計する対象。ファイル数の多いフォルダーを指定する。既定はドキュメント。
  集計の結果に、名前とパスは含まれない。
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File poc\tests\poc01_index.ps1 -Size Quick
#>
[CmdletBinding()]
param(
  [string]$BinDir = '',
  [string]$Tag = 'win',
  [ValidateSet('Quick', 'Normal', 'Full')][string]$Size = 'Normal',
  [string]$ScanRoot = ''
)
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $here 'common.ps1')
Initialize-PocTest -Name 'poc01' -HereDir $here -BinDir $BinDir -Tag $Tag -Size $Size
$ctx = $global:PocCtx
$c = $ctx.Sizes
if ($ScanRoot -eq '') { $ScanRoot = Get-DefaultScanRoot }
Write-Info "名前の分布の集計の対象: $ScanRoot"

Invoke-PocCase -Id 'A01' -Title '索引と検索の性能' -Exe 'poc-bench.exe' -TimeoutSec 1800 -ArgList @('index', '--count', "$($c.Index)", '--tag', $Tag)
Invoke-PocCase -Id 'A02' -Title '変更の適用の費用（名前のみ）' -Exe 'poc-bench.exe' -TimeoutSec 900 -ArgList @('updates', '--count', "$($c.Updates)", '--path-mode', 'name', '--tag', $Tag)
Invoke-PocCase -Id 'A03' -Title '変更の適用の費用（ディレクトリ表）' -Exe 'poc-bench.exe' -TimeoutSec 900 -ArgList @('updates', '--count', "$($c.Updates)", '--path-mode', 'p2', '--tag', $Tag)
if ($Size -eq 'Full') {
  Invoke-PocCase -Id 'A04' -Title '500 万件の索引と検索' -Exe 'poc-bench.exe' -TimeoutSec 3600 -ArgList @('index', '--count', '5000000', '--variants', 'b,p2', '--iterations', '50', '--tag', $Tag)
}
Invoke-PocCase -Id 'A16' -Title '実際の名前の分布の集計' -Exe 'poc-bench.exe' -TimeoutSec 1800 -ArgList @('scanstat', $ScanRoot, '--profile-out', 'profile.txt')
Invoke-PocCase -Id 'A17' -Title '実際の分布での索引と検索' -Exe 'poc-bench.exe' -TimeoutSec 1800 -ArgList @('index', '--count', "$($c.Index)", '--profile', 'profile.txt', '--variants', 'b,p2', '--tag', "$Tag-real")

$exitCode = Complete-PocTest
exit $exitCode
