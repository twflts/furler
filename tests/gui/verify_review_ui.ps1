<#
.SYNOPSIS
  全体レビュー（bug_reports/20261212）の、画面の修正の実機の確認を、自動で行う。 共通の処理は tests\gui\verify_ui_lib.ps1。

.DESCRIPTION
  WIN-01: Mica（`[ui.backdrop] type`）と入力欄のカーソル色（caret）を指定すると、カーソルを Furler が描く。 その経路で、WM_GETFONT の再入による
          スタック オーバーフローが起き得ると指摘された（再現は、これまでの実機の確認で未確認）。 修正は、再入のガード。
  WIN-02: アイコンを取得できない候補で、描画が続けて起きた（CPU 使用率が張り付く）。 修正は、失敗した取得の結果を表に残す。
  WIN-04: 画面のスレッドの COM の初期化。 通知領域のアイコンからの「設定ファイルを開く」は、手作業（RV-WIN04-open）。

  設定（tests\gui\configs\config_review_a.toml）: Mica、入力欄のカーソル色。 インデックスとホットキーは、ほかの確認と同じ。

  手順と期待:
    V1  起動して表示し、a を入力し、F5 で 3 回読み直す     → プロセスが生きている。 入力欄に a が残る（WIN-01）
    V2  存在しないファイルが一覧に出た状態で、表示したまま 5 秒待つ
        furler_runapp.exe を候補にし、索引の後で消す       → 5 秒の CPU 時間が 1.5 秒未満（WIN-02。 描画の連続では、ほぼ 5 秒になる）

  Windows の設定は変えない。 Furler の設定は、出力先に退避し、終わりに戻す。 実行の前に、通知領域のアイコンから Furler を終了する。
  実行中（約 30 秒）は、マウスとキーボードに触れない。 結果は dist\verify\review_ui\<日時>[_<Label>]\ に出る。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 初回の実行で不具合があれば、
     画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  表示、再読み込み、入力の後、撮影までに待つ時間（ミリ秒）。 既定 1000。
.PARAMETER StartupMs
  起動の後、インデックスの読み込みを待つ時間（ミリ秒）。 既定 5000。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(100, 10000)][int]$SettleMs = 1000,
  [ValidateRange(1000, 120000)][int]$StartupMs = 5000
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')

# furler.exe の、累積の CPU 時間（秒）。
function Get-FurlerCpuSeconds {
  $p = Get-Process -Name 'furler' -ErrorAction SilentlyContinue | Select-Object -First 1
  if (-not $p) { return -1 }
  return $p.TotalProcessorTime.TotalSeconds
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'review_ui' -Label $Label -SettleMs $SettleMs -LocalPatterns @('idx_*.snap')
$gone = Join-Path (Join-Path (Get-GuiUiRoot) 'apps') 'furler_runapp.exe'
$goneBackup = Join-Path $script:Out 'furler_runapp.exe.orig'
$goneMoved = $false
try {
  Write-Info '[V1] Mica とカーソル色で起動し、入力と再読み込みを繰り返す'
  Set-Case 'config_review_a.toml'
  Start-Furler -StartupMs $StartupMs
  Send-Text 'a'
  for ($i = 0; $i -lt 3; $i++) { Invoke-Reload }
  Start-Sleep -Milliseconds $SettleMs
  $alive = [bool](Get-Process -Name 'furler' -ErrorAction SilentlyContinue)
  $typed = if ($alive) { Get-Query } else { '' }
  Save-Shot 'V1' 'furler'
  Test-Check 'RV-WIN01-alive' 'ui/WIN-01' 'Mica とカーソル色の指定で、表示、入力、再読み込みを繰り返しても、プロセスが終了しない' '生きている' $(if ($alive) { '生きている' } else { '終了した' }) $alive
  Test-Check 'RV-WIN01-input' 'ui/WIN-01' '再読み込みの後も、入力欄に入力した文字が残る' 'a' $typed ($typed -eq 'a')

  Write-Info '[V2] 候補の実体を消して、表示したまま待つ'
  Clear-Query
  Send-Text 'furler_runapp'
  Start-Sleep -Milliseconds $SettleMs
  # 一覧に出た後、実体を、監視が反映するより先に、続けて、一覧を描き直させる（入力し直す）。
  Move-Item -LiteralPath $gone -Destination $goneBackup -Force
  $goneMoved = $true
  Clear-Query
  Send-Text 'furler_runapp'
  Start-Sleep -Milliseconds 300
  $cpu0 = Get-FurlerCpuSeconds
  Start-Sleep -Seconds 5
  $cpu1 = Get-FurlerCpuSeconds
  $delta = [Math]::Round($cpu1 - $cpu0, 2)
  Save-Shot 'V2' 'furler'
  Test-Check 'RV-WIN02-cpu' 'ui/WIN-02' '実体のない候補を表示したまま 5 秒待つ間の CPU 時間が 1.5 秒未満（描画が続けば、ほぼ 5 秒）' '1.5 秒未満' "$delta 秒" (($cpu0 -ge 0) -and ($delta -lt 1.5))
  Add-Check 'RV-WIN04-open' 'ui/WIN-04' '通知領域のアイコンの「設定ファイルを開く」で、設定ファイルが、既定のエディターで開く' '開く' '手作業（docs/verification/）' 'MANUAL'
  Hide-Furler
} finally {
  if ($goneMoved -and (Test-Path -LiteralPath $goneBackup)) { Move-Item -LiteralPath $goneBackup -Destination $gone -Force }
  Complete-UiVerify -Summary @("startup_ms: $StartupMs")
}
