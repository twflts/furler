<#
.SYNOPSIS
  PoC-05 設定とキー割り当て（テスト ケース A14、A15）。
.DESCRIPTION
  設定の解析方式（toml / basic-toml / 手書き）の比較と、キー表記と割り当ての衝突の検出を確かめる。
  A15 は、不一致 0 件で合格とする。
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File poc\tests\poc05_config_keys.ps1
#>
[CmdletBinding()]
param(
  [string]$BinDir = '',
  [string]$Tag = 'win',
  [ValidateSet('Quick', 'Normal', 'Full')][string]$Size = 'Normal'
)
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $here 'common.ps1')
Initialize-PocTest -Name 'poc05' -HereDir $here -BinDir $BinDir -Tag $Tag -Size $Size

Invoke-PocCase -Id 'A14' -Title '設定の解析方式' -Exe 'poc-bench.exe' -TimeoutSec 600 -ArgList @('config', '--tag', $Tag)
Invoke-PocCase -Id 'A15' -Title 'キー表記と割り当て' -Exe 'poc-bench.exe' -TimeoutSec 120 -Check 'Keys' -ArgList @('keys', '--tag', $Tag)

$exitCode = Complete-PocTest
exit $exitCode
