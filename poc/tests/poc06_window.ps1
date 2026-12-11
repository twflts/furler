<#
.SYNOPSIS
  PoC-06 ウィンドウ、ホットキー、IME（手動のテスト）。
.DESCRIPTION
  poc-window.exe を指定の設定で起動し、確かめる項目を表示する。画面の操作は利用者が行う。
  終了は、通知領域のアイコンのメニューから行う。ログは poc-results\poc06.log に書かれる。
  記入先は docs\poc\templates\poc06_window_hotkey_sheet.md。
.PARAMETER Hotkey
  呼び出しキー（例: Win+Ctrl+I、Alt+Space、F13）。
.PARAMETER Activate
  前面化の方式（1〜4）。方式を変えて、複数回実行する。
.PARAMETER CloseOnBlur
  フォーカスを失ったとき閉じるか（on / off）。
.PARAMETER ImeLive
  IME の変換中の文字列で検索するか（on / off）。
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File poc\tests\poc06_window.ps1 -Hotkey Win+Ctrl+I -Activate 2
#>
[CmdletBinding()]
param(
  [string]$BinDir = '',
  [string]$Tag = 'win',
  [string]$Hotkey = 'Win+Ctrl+I',
  [ValidateRange(1, 4)][int]$Activate = 1,
  [ValidateSet('on', 'off')][string]$CloseOnBlur = 'on',
  [ValidateSet('on', 'off')][string]$ImeLive = 'off'
)
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $here 'common.ps1')
Initialize-PocTest -Name 'poc06' -HereDir $here -BinDir $BinDir -Tag $Tag
Write-Info '確かめる項目（詳細は docs\poc\poc06_window_hotkey.md）:'
Write-Info '  1. 呼び出しキーで表示と非表示が切り替わるか（フルスクリーンのゲーム、管理者権限のアプリの前面でも）'
Write-Info '  2. 表示したとき、入力欄にフォーカスがあり、すぐに入力できるか'
Write-Info '  3. 日本語 IME の変換中の表示、確定、Esc、閉じる動作'
Write-Info '  4. 2 台のモニターと DPI（拡大率）の異なる配置での位置と大きさ'
Write-Info '終了は通知領域のアイコンのメニューから行う。'
Read-Host '準備ができたら Enter を押す' | Out-Null
Start-PocApp -Exe 'poc-window.exe' -ArgList @('--hotkey', $Hotkey, '--activate', "$Activate", '--close-on-blur', $CloseOnBlur, '--ime-live', $ImeLive)
$exitCode = Complete-PocTest
exit $exitCode
