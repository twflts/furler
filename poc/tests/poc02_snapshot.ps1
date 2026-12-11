<#
.SYNOPSIS
  PoC-02 スナップショット（テスト ケース A05〜A08）。
.DESCRIPTION
  圧縮方式の比較、破損への耐性、強制終了を繰り返しても壊れない保存を確かめる。
  A06（破損）と A07（原子的な保存）は自動で合否を判定する。
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File poc\tests\poc02_snapshot.ps1
#>
[CmdletBinding()]
param(
  [string]$BinDir = '',
  [string]$Tag = 'win',
  [ValidateSet('Quick', 'Normal', 'Full')][string]$Size = 'Normal'
)
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $here 'common.ps1')
Initialize-PocTest -Name 'poc02' -HereDir $here -BinDir $BinDir -Tag $Tag -Size $Size
$ctx = $global:PocCtx
$c = $ctx.Sizes
$work = Join-Path $env:TEMP ("poc02-work-{0}" -f $PID)
New-Item -ItemType Directory -Force -Path $work | Out-Null

try {
  Invoke-PocCase -Id 'A05' -Title 'スナップショットの圧縮と復元' -Exe 'poc-bench.exe' -TimeoutSec 1800 -ArgList @('snapshot', '--count', "$($c.Snap)", '--codecs', 'raw,ruzstd,lz4,deflate', '--tag', $Tag)
  Invoke-PocCase -Id 'A06' -Title 'スナップショットの破損への耐性' -Exe 'poc-bench.exe' -TimeoutSec 600 -Check 'Corrupt' -ArgList @('snapshot-corrupt', '--tag', $Tag)
  Invoke-PocCase -Id 'A07' -Title '原子的な保存（強制終了）' -Exe 'poc-bench.exe' -TimeoutSec 1800 -Check 'Atomic' -ArgList @('atomic', '--iterations', "$($c.Atomic)", '--count', '20000', '--dir', (Join-Path $work 'atomic'), '--tag', $Tag)
  if ($Size -eq 'Full') {
    Invoke-PocCase -Id 'A08' -Title '500 万件のスナップショット' -Exe 'poc-bench.exe' -TimeoutSec 3600 -ArgList @('snapshot', '--count', '5000000', '--codecs', 'raw,ruzstd,deflate', '--tag', $Tag)
  }
} finally {
  Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
$exitCode = Complete-PocTest
exit $exitCode
