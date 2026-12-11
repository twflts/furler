<#
.SYNOPSIS
  PoC-03 パターンと正規表現（テスト ケース A09〜A12）。
.DESCRIPTION
  検索構文の意味（78 事例）、正規表現の計算量、走査の速度、孤立したサロゲートの扱いを確かめる。
  A09 は、不一致 0 件で合格とする。
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File poc\tests\poc03_patterns.ps1
#>
[CmdletBinding()]
param(
  [string]$BinDir = '',
  [string]$Tag = 'win',
  [ValidateSet('Quick', 'Normal', 'Full')][string]$Size = 'Normal'
)
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $here 'common.ps1')
Initialize-PocTest -Name 'poc03' -HereDir $here -BinDir $BinDir -Tag $Tag -Size $Size
$c = $global:PocCtx.Sizes

Invoke-PocCase -Id 'A09' -Title 'パターンの意味' -Exe 'poc-bench.exe' -TimeoutSec 300 -Check 'Semantics' -ArgList @('pattern', 'semantics', '--tag', $Tag)
Invoke-PocCase -Id 'A10' -Title '正規表現の計算量' -Exe 'poc-bench.exe' -TimeoutSec 900 -ArgList @('pattern', 'redos', '--tag', $Tag)
Invoke-PocCase -Id 'A11' -Title 'パターンの走査性能' -Exe 'poc-bench.exe' -TimeoutSec 1800 -ArgList @('pattern', 'perf', '--count', "$($c.Perf)", '--tag', $Tag)
Invoke-PocCase -Id 'A12' -Title '孤立したサロゲートの扱い' -Exe 'poc-bench.exe' -TimeoutSec 120 -ArgList @('pattern', 'utf16', '--tag', $Tag)

$exitCode = Complete-PocTest
exit $exitCode
