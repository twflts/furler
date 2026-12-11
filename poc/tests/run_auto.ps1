<#
.SYNOPSIS
  自動で実行できる PoC のテスト スクリプトを、順に実行する（PoC-01〜05、07、08、10）。
.DESCRIPTION
  各スクリプトは別のプロセスで実行し、1 つが失敗しても続ける。出力先は、スクリプトごとに分かれる。
  ビルドは行わない。ビルドからの一括実行は build\poc_run.ps1。
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File poc\tests\run_auto.ps1 -Size Quick -ScanRoot D:\Projects
#>
[CmdletBinding()]
param(
  [string]$BinDir = '',
  [string]$Tag = 'win',
  [ValidateSet('Quick', 'Normal', 'Full')][string]$Size = 'Normal',
  [string]$ScanRoot = ''
)
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$common = @('-Tag', $Tag, '-Size', $Size)
if ($BinDir -ne '') { $common += @('-BinDir', $BinDir) }
$withScan = @()
if ($ScanRoot -ne '') { $withScan = @('-ScanRoot', $ScanRoot) }

$plan = New-Object System.Collections.ArrayList
[void]$plan.Add(@('poc01_index.ps1') + $withScan)
foreach ($name in @('poc02_snapshot.ps1', 'poc03_patterns.ps1', 'poc04_display.ps1', 'poc05_config_keys.ps1')) { [void]$plan.Add(@($name)) }
[void]$plan.Add(@('poc07_watch.ps1') + $withScan)
foreach ($name in @('poc08_exec.ps1', 'poc10_footprint.ps1')) { [void]$plan.Add(@($name)) }

$failed = 0
foreach ($entry in $plan) {
  $script = Join-Path $here $entry[0]
  $extra = @()
  if ($entry.Count -gt 1) { $extra = $entry[1..($entry.Count - 1)] }
  Write-Host ("==== {0}" -f $entry[0])
  & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $script @common @extra
  if ($LASTEXITCODE -ne 0) { $failed++; Write-Host ("{0}: 終了コード {1}" -f $entry[0], $LASTEXITCODE) }
}
Write-Host ("完了。終了コードが 0 でなかったスクリプト: {0} 件" -f $failed)
if ($failed -gt 0) { exit 1 }
exit 0
