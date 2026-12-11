<#
.SYNOPSIS
  PoC-09 操作モック（手動のテスト）。
.DESCRIPTION
  poc-mock.exe を起動する。16 のシナリオ（docs\poc\poc09_ui_mock.md）を実施し、
  docs\poc\templates\poc09_mock_feedback.md に記入する。終了は、通知領域のアイコンのメニューから行う。
.PARAMETER Source
  索引の対象。startmenu、evil（攻撃の事例）、synthetic:<件数>、またはフォルダーのパス。複数指定できる。
.PARAMETER Settings
  設定ファイル。省略時は、成果物のフォルダーの mock.toml。
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File poc\tests\poc09_mock.ps1 -Source startmenu,evil
#>
[CmdletBinding()]
param(
  [string]$BinDir = '',
  [string]$Tag = 'win',
  [string[]]$Source = @('startmenu'),
  [string]$Settings = ''
)
# -File で渡すと、カンマ区切りの配列が 1 つの文字列になるため、ここで分割する。
$Source = @($Source | ForEach-Object { "$_" -split ',' } | Where-Object { $_ -ne '' })
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $here 'common.ps1')
Initialize-PocTest -Name 'poc09' -HereDir $here -BinDir $BinDir -Tag $Tag
$appArgs = New-Object System.Collections.ArrayList
foreach ($s in $Source) { [void]$appArgs.Add('--source'); [void]$appArgs.Add($s) }
if ($Settings -ne '') { [void]$appArgs.Add('--settings'); [void]$appArgs.Add($Settings) }
Write-Info 'docs\poc\poc09_ui_mock.md の 16 のシナリオを実施し、poc09_mock_feedback.md に記入する。'
Write-Info '操作キー: Enter 実行、Ctrl+Enter 外部アプリ、Esc 閉じる、F2 検索モード、F3 インデックス、F4 実行モード、F5 設定の再読み込み。'
Read-Host '準備ができたら Enter を押す' | Out-Null
Start-PocApp -Exe 'poc-mock.exe' -ArgList $appArgs.ToArray()
$exitCode = Complete-PocTest
exit $exitCode
