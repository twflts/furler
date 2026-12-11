<#
.SYNOPSIS
  PoC-10 サイズとメモリとビルド設定（テスト ケース A40）。
.DESCRIPTION
  footprint\ の各構成を 3 秒ずつ起動し、起動時間・常駐メモリ・読み込まれた DLL を記録する。
  実行ファイルの大きさは、summary.md の一覧に含める。判定は、数値を人が基準（案）と比べて行う。
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File poc\tests\poc10_footprint.ps1
#>
[CmdletBinding()]
param(
  [string]$BinDir = '',
  [string]$Tag = 'win',
  [ValidateSet('Quick', 'Normal', 'Full')][string]$Size = 'Normal'
)
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $here 'common.ps1')
Initialize-PocTest -Name 'poc10' -HereDir $here -BinDir $BinDir -Tag $Tag -Size $Size
$ctx = $global:PocCtx
$fpDir = Join-Path $ctx.BinDir 'footprint'
foreach ($fp in (Get-ChildItem -LiteralPath $fpDir -Filter '*.exe' | Sort-Object Name)) {
  Invoke-PocCase -Id ('A40_' + $fp.BaseName) -Title ('フットプリント: ' + $fp.BaseName) -Exe ('footprint\' + $fp.Name) -TimeoutSec 60 -ArgList @('--seconds', '3')
}
$sizes = foreach ($f in (Get-ChildItem -LiteralPath $ctx.BinDir -Recurse -Filter '*.exe' | Sort-Object FullName)) {
  '| {0} | {1} |' -f $f.FullName.Substring($ctx.BinDir.Length).TrimStart('\'), $f.Length
}
Write-Utf8 (Join-Path $ctx.OutDir 'exe_sizes.md') ((@('| ファイル | バイト |', '| --- | --- |') + $sizes) -join "`r`n")

$exitCode = Complete-PocTest
exit $exitCode
