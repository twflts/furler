<#
.SYNOPSIS
  縮小したアイコンの保存と、保存先の再読み込みの実機の確認を、自動で行う（ui の要件 12.8、12.16 の保存先）。
  手順と期待は tests\gui\README.md の「アイコンの保存」。 判定は scripts\check_gui_evidence.py が行う。

.DESCRIPTION
  設定 tests\gui\configs\config_scale_{c,g}.toml（試験データは %TEMP%\furler-v2\ui）で Furler を起動し、保存のファイル
  icons.bin と、ログの ui.icon_cache_loaded の件数で判定する。 Enter は送らない。 アプリケーションは起動しない。

  %LOCALAPPDATA%\Furler の icon_cache、icon_cache_alt、インデックスの保存は、退避して、終わりに戻す。 Windows の設定は
  変えない。 実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 1 分）は、マウスとキーボードに触れない。
  結果は dist\verify\ui_icon_cache\<日時>[_<Label>]\ に出る。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 不具合があれば、画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  入力の後、判定までに待つ時間（ミリ秒）。 既定 800。
.PARAMETER IconMs
  ウィンドウを表示した後、アイコンの取得と縮小を待つ時間（ミリ秒）。 既定 3000。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(100, 10000)][int]$SettleMs = 800,
  [ValidateRange(500, 60000)][int]$IconMs = 3000
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')

function Get-CacheFile([string]$Dir) { return Join-Path (Join-Path $script:LocalDir $Dir) 'icons.bin' }

function Test-CacheFile([string]$Dir) { return Test-Path -LiteralPath (Get-CacheFile $Dir) }

function Get-CacheNames { return "icon_cache: $(Test-CacheFile 'icon_cache')、icon_cache_alt: $(Test-CacheFile 'icon_cache_alt')" }

function Remove-Caches {
  Remove-LocalItem 'icon_cache'
  Remove-LocalItem 'icon_cache_alt'
}

# 位置より後のログの、読み込んだ件数（ui.icon_cache_loaded の [count N]）。 行がなければ空の配列。
function Get-LoadedCounts([long]$Offset) {
  if (-not (Test-Path -LiteralPath $script:LogFile)) { return @() }
  $bytes = [System.IO.File]::ReadAllBytes($script:LogFile)
  if ($bytes.Length -le $Offset) { return @() }
  $text = [System.Text.Encoding]::UTF8.GetString($bytes, [int]$Offset, $bytes.Length - [int]$Offset)
  return @([regex]::Matches($text, 'ui\.icon_cache_loaded [^\r\n]*\[count (\d+)\]') | ForEach-Object { [int]$_.Groups[1].Value })
}

# 起動して、アイコンの取得を待つ。
function Start-WithIcons([string]$CaseFile) {
  Set-Case $CaseFile
  Start-Furler
  Start-Sleep -Milliseconds $IconMs
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'ui_icon_cache' -Label $Label -SettleMs $SettleMs -LocalPatterns @('icon_cache', 'icon_cache_alt', 'idx_*.snap')
try {
  $runLogStart = Get-LogLength

  Save-Step 'reload-dir'
  # 保存のファイルがない状態で起動し、保存の前に、保存先を変える設定（g）を読み直す。 終了で、新しい保存先だけに保存される。
  Remove-Caches
  Start-WithIcons 'config_scale_c.toml'
  Set-Case 'config_scale_g.toml'
  Invoke-Reload -WaitMs $IconMs
  Save-Shot 'reload_g' 'furler'
  Stop-FurlerGracefully
  $ok = (Test-CacheFile 'icon_cache_alt') -and (-not (Test-CacheFile 'icon_cache'))
  Test-Check 'IS-RELOAD-DIR' 'ui/12.16' '保存先を変える設定を読み直すと、再起動せずに、終了の保存が新しい保存先になる' 'icon_cache_alt にだけある' (Get-CacheNames) $ok

  Save-Step 'save'
  Remove-Caches
  Start-WithIcons 'config_scale_c.toml'
  Save-Shot 'first' 'furler'
  Stop-FurlerGracefully
  Test-Check 'IS-SAVE' 'ui/12.8' '終了の後、保持した画像が、保存のファイルに保存される' 'icon_cache\icons.bin がある' (Get-CacheNames) (Test-CacheFile 'icon_cache')
  $cacheFiles = @(Get-ChildItem -LiteralPath (Join-Path $script:LocalDir 'icon_cache') -File -ErrorAction SilentlyContinue)
  Test-Check 'IS-ONE-FILE' 'ui/12.8' '保存のファイルは 1 つ' '1 個' "$($cacheFiles.Count) 個: $(@($cacheFiles | ForEach-Object { $_.Name }) -join ' ')" ($cacheFiles.Count -eq 1)

  Save-Step 'load'
  $before = Get-LogLength
  Start-WithIcons 'config_scale_c.toml'
  Save-Shot 'second' 'furler'
  $counts = @(Get-LoadedCounts $before)
  $loaded = if ($counts.Count -gt 0) { $counts[0] } else { -1 }
  Test-Check 'IS-LOAD' 'ui/12.8' '次の起動の後に、保存した画像を読み込む' '読み込んだ件数が 1 以上' "件数 $loaded（-1 は、ログの行がない）" ($loaded -ge 1)
  Stop-FurlerGracefully

  $failed = (Get-IdCount $runLogStart 'ui.icon_cache_write_failed') + (Get-IdCount $runLogStart 'ui.icon_cache_unreadable') + (Get-IdCount $runLogStart 'internal.panic')
  Test-Check 'IS-LOG' 'ui/12.8' '保存の失敗、読めないファイル、内部エラーが、ログにない' '0 件' "$failed 件" ($failed -eq 0)
} catch {
  Save-Abort $_
  throw
} finally {
  Complete-UiVerify -Summary @("icon_ms: $IconMs")
}
Write-Info '次に、python3 scripts\check_gui_evidence.py で、判定を集計する（出力先は、上の「記録:」の行）。'
