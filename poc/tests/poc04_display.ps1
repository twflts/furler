<#
.SYNOPSIS
  PoC-04 安全な表示（テスト ケース A13）。
.DESCRIPTION
  不可視文字・制御文字・双方向制御文字の可視化と、拡張子を残した省略（31 事例）を確かめる。
  拡張子の喪失と、結合文字の直前での切断が 0 件なら合格とする。
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File poc\tests\poc04_display.ps1
#>
[CmdletBinding()]
param(
  [string]$BinDir = '',
  [string]$Tag = 'win',
  [ValidateSet('Quick', 'Normal', 'Full')][string]$Size = 'Normal'
)
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $here 'common.ps1')
Initialize-PocTest -Name 'poc04' -HereDir $here -BinDir $BinDir -Tag $Tag -Size $Size

Invoke-PocCase -Id 'A13' -Title '安全な表示' -Exe 'poc-bench.exe' -TimeoutSec 300 -Check 'Display' -ArgList @('display', '--tag', $Tag)

$exitCode = Complete-PocTest
exit $exitCode
