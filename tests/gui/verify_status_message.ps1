<#
.SYNOPSIS
  状態の行の一時の表示（ui 5.3、5.10〜5.13、keybindings-modes 1.5）の実機の確認を、自動で行う。
  あわせて、ログの下限 [log] level の反映（nfr 6.6、6.8）を確かめる。
  手順と期待は tests\gui\README.md の「状態の行の一時の表示」。 判定は scripts\check_gui_evidence.py が行う。

.DESCRIPTION
  検索語のエラー、呼び出せるキーがないときの案内、状態の行を表示しない設定での一時の表示、`Starting...` を確かめる。
  `Starting...` は、リンク先を削除したショートカット（実行すると、OS がリンク先を探して約 10 秒かかる。 2026-11-16 の
  実機の確認）で出す。 実行がすぐに終わる環境では、その項目は MANUAL にする。 OS の画面が出る前に、Furler を終了する。
  呼び出せるキーがない状態は、このスクリプトが先に Ctrl+Alt+Shift+F11 を登録して作る（終わりに解除する）。
  Enter を送るのは、リンク先を削除したショートカットだけである（起動できるプログラムはない）。 送る前に、対象を
  クリップボード（copy_path）で確かめる。 試験データ（%TEMP%\furler-v2\s）は、終わりに消す。
  事前: build\build_run.ps1 -Step Release,TestTools で、furler.exe を作る。

  実行中、クリップボードの内容が上書きされる。 Windows の設定は変えない。 Furler の設定、インデックスの保存、履歴は、
  退避して、終わりに戻す。 実行の前に、通知領域のアイコンから Furler を終了する。
  実行中（約 1 分）は、マウスとキーボードに触れない。
  結果は dist\verify\status_message\<日時>[_<Label>]\ に出る。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 不具合があれば、画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  入力の後、判定までに待つ時間（ミリ秒）。 既定 800。
.PARAMETER ScanMs
  起動の後、走査を待つ時間（ミリ秒）。 既定 3000。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(100, 10000)][int]$SettleMs = 800,
  [ValidateRange(500, 60000)][int]$ScanMs = 3000
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')
if (-not ('FurlerTest.Hot' -as [type])) {
  Add-Type -Namespace FurlerTest -Name Hot -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool RegisterHotKey(IntPtr hWnd, int id, uint fsModifiers, uint vk);
[DllImport("user32.dll")] public static extern bool UnregisterHotKey(IntPtr hWnd, int id);
'@
}

$Base = Join-Path (Join-Path $env:TEMP 'furler-v2') 's'
$Items = Join-Path $Base 'items'
$Gone = Join-Path $Base 'gone'
# Furler が返すパスは、短い名前（8.3）を展開した形になることがあるため、試験用のフォルダーは、末尾の部分で比べる。
$SlowTail = '\furler-v2\s\items\furler_s_slow.lnk'
$HotKeyId = 0x4653

function New-RunData {
  if (Test-Path -LiteralPath $Base) { Remove-Item -LiteralPath $Base -Recurse -Force }
  New-Item -ItemType Directory -Force -Path $Items, $Gone | Out-Null
  Set-Content -LiteralPath (Join-Path $Items 'furler_s_note.txt') -Value 'x'
  # リンク先を作ってから .lnk を作り、リンク先を削除する（作成の時点でリンク先がないと、LinkInfo が入らない）。
  # リンク先の中身は、実行されない 1 行の文字列にする（OS のリンクの追跡が、別のプログラムを見つけないように）。
  $target = Join-Path $Gone 'furler_s_missing_target.exe'
  Set-Content -LiteralPath $target -Value 'furler status message test'
  $lnk = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $Items 'furler_s_slow.lnk'))
  $lnk.TargetPath = $target
  $lnk.Save()
  Remove-Item -LiteralPath $target -Force
}

function Get-WindowHeight {
  $r = Get-FurlerRect
  return $r.Bottom - $r.Top
}

# 実行の前の安全の確認。 Furler が前面にあり、対象が、リンク先を削除したショートカットの 1 件だけであること。
function Assert-SlowTarget {
  $paths = @((Get-SelectedPathViaClipboard) -split '\r?\n' | Where-Object { $_ -ne '' })
  $ok = (Test-FurlerFront) -and ($paths.Count -eq 1) -and ($paths[0].EndsWith($SlowTail, [System.StringComparison]::OrdinalIgnoreCase))
  if (-not $ok -or (Test-Path -LiteralPath (Join-Path $Gone 'furler_s_missing_target.exe'))) {
    throw "実行の前の確認に失敗した（Enter を送らない）。 対象: $($paths -join ' / ')。 前面: $(Test-FurlerFront)"
  }
}

# 実行が、撮影の前に終わったか（ウィンドウが閉じた、または、起動の失敗がログに出た）。
function Test-LaunchFinished([long]$LogOffset) {
  if (-not (Test-FurlerVisible)) { return $true }
  return @(Get-LogIds $LogOffset @('launch.')).Count -gt 0
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'status_message' -Label $Label -SettleMs $SettleMs -LocalPatterns @('idx_*.snap', 'history.bin')
New-RunData
$registered = $false
try {
  Save-Step 'start'
  Restart-Furler 'config_status.toml' $ScanMs
  $modOk = Find-ModifierMethod
  Test-Check 'AS-P0' 'ui' '前提: 修飾キーの送信が効く（Ctrl+A でカーソルが先頭へ動く）' '選択 0,0' "方法 $script:ModMethod" $modOk
  if (-not $modOk) { throw 'Ctrl の送信が効かないため、対象を確かめられない' }

  Save-Step 'starting'
  Start-Query 'furler_s_slow'
  Assert-SlowTarget
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'st0' 'furler'
  $before = Get-LogLength
  $watch = [System.Diagnostics.Stopwatch]::StartNew()
  [FurlerUi]::Press([uint16]0x0D, [uint16]0)
  Save-Shot 'st_early' 'furler'
  $earlyMs = $watch.ElapsedMilliseconds
  Start-Sleep -Milliseconds 1500
  Save-Shot 'st_late' 'furler'
  if (Test-LaunchFinished $before) {
    Add-Check 'AS-START-EARLY' 'ui/5.11' '実行がすぐに終わり、確かめられない' '1.5 秒より長い実行' '撮影の前に終わった' 'MANUAL'
    Add-Check 'AS-START-SHOW' 'ui/5.11' '実行がすぐに終わり、確かめられない' '1.5 秒より長い実行' '撮影の前に終わった' 'MANUAL'
  } else {
    if ($earlyMs -lt 450) {
      Add-ImageCheck 'AS-START-EARLY' 'ui/5.11' "実行の直後（$earlyMs ミリ秒）は、状態の行が変わらない" 'same_status' 'st0' 'st_early' 'same_status'
    } else {
      Add-Check 'AS-START-EARLY' 'ui/5.11' '直後の撮影が遅く、確かめられない' '450 ミリ秒未満の撮影' "$earlyMs ミリ秒" 'MANUAL'
    }
    Add-ImageCheck 'AS-START-SHOW' 'ui/5.11' '1.5 秒後は、状態の行に Starting... が出る（文言は st_late.png）' 'diff_status' 'st0' 'st_late' 'diff_status'
  }

  # 実行中の OS の処理（と、この後に出る OS の画面）は、Furler の終了で終わらせる。
  Save-Step 'starting-hidden'
  Restart-Furler 'config_status_hidden.toml' $ScanMs
  Start-Query 'furler_s_slow'
  Assert-SlowTarget
  $h0 = Get-WindowHeight
  $before = Get-LogLength
  [FurlerUi]::Press([uint16]0x0D, [uint16]0)
  Start-Sleep -Milliseconds 1500
  Save-Shot 'st_hidden' 'furler'
  if (Test-LaunchFinished $before) {
    Add-Check 'AS-START-HIDDEN' 'ui/5.12' '実行がすぐに終わり、確かめられない' '1.5 秒より長い実行' '撮影の前に終わった' 'MANUAL'
  } else {
    $h1 = Get-WindowHeight
    Test-Check 'AS-START-HIDDEN' 'ui/5.12' '状態の行を表示しない設定では、Starting... のために状態の行を出さない' "高さ $h0 のまま" "高さ $h1" ($h1 -eq $h0)
  }

  Save-Step 'hidden'
  Restart-Furler 'config_status_hidden.toml' $ScanMs
  Start-Query 'furler_s_note'
  Save-Shot 'hid0' 'furler'
  $h0 = Get-WindowHeight
  Send-Key $VK.Tab
  Start-Sleep -Milliseconds $SettleMs
  $h1 = Get-WindowHeight
  Save-Shot 'hid1' 'furler'
  Send-Text 'q'
  $h2 = Get-WindowHeight
  Add-ImageCheck 'AS-HIDDEN-SHOW' 'ui/5.12' '状態の行を表示しない設定でも、理由の文がある間は、状態の行に出る' 'mark_status' 'hid0' 'hid1' 'appear'
  Test-Check 'AS-HIDDEN-TALL' 'ui/5.12' '文がある間は、ウィンドウが状態の行の分だけ高くなる' "$h0 より高い" "$h1" ($h1 -gt $h0)
  Test-Check 'AS-HIDDEN-CLEAR' 'ui/5.12' '入力を変えると、元の高さに戻る' "$h0" "$h2" ($h2 -eq $h0)

  Save-Step 'query-error'
  Restart-Furler 'config_status_regex.toml' $ScanMs
  Start-Query 'furler'
  Clear-Query
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'qe0' 'furler'
  Send-Text '('
  Save-Shot 'qe1' 'furler'
  Send-Key $VK.Back
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'qe2' 'furler'
  Add-ImageCheck 'AS-QERR-SHOW' 'ui/5.3' '不正な正規表現のエラーが、状態の行に出る（文言は qe1.png）' 'mark_status' 'qe0' 'qe1' 'appear'
  Add-ImageCheck 'AS-QERR-CLEAR' 'ui/5.10' '検索語を直すと、エラーが消える' 'mark_status' 'qe1' 'qe2' 'disappear'

  Save-Step 'log-level'
  Restart-Furler 'config_status_log_error.toml' $ScanMs
  $n = Get-IdCount $script:CaseLogStart 'config.unknown_key'
  Test-Check 'AS-LOG-START' 'nfr/6.6' 'level = "error" で起動すると、警告はログに書かれない' '0 件' "$n 件" ($n -eq 0)
  $before = Get-LogLength
  Set-Case 'config_status_log_info.toml'; Invoke-Reload
  $n = Get-IdCount $before 'config.unknown_key'
  Test-Check 'AS-LOG-INFO' 'nfr/6.8' 'level = "info" に変えて再読み込みすると、同じ警告がログに書かれる' '1 件以上' "$n 件" ($n -ge 1)
  $before = Get-LogLength
  Set-Case 'config_status_log_error.toml'; Invoke-Reload
  $n = Get-IdCount $before 'config.unknown_key'
  Test-Check 'AS-LOG-ERROR' 'nfr/6.8' 'level = "error" に戻して再読み込みすると、警告はログに書かれない' '0 件' "$n 件" ($n -eq 0)

  Save-Step 'no-call-key'
  # MOD_ALT 1、MOD_CONTROL 2、MOD_SHIFT 4。 0x7A は F11。
  $registered = [FurlerTest.Hot]::RegisterHotKey([IntPtr]::Zero, $HotKeyId, 7, 0x7A)
  if (-not $registered) {
    foreach ($id in 'AS-HINT-PRE', 'AS-HINT-SHOW', 'AS-HINT-AGAIN') {
      Add-Check $id 'keybindings-modes/1.5' 'Ctrl+Alt+Shift+F11 を登録できず、確かめられない' '登録できる' '他のプログラムが使用中' 'MANUAL'
    }
  } else {
    Restart-Furler 'config_status_nokey.toml' $ScanMs
    $failed = Get-IdCount $script:CaseLogStart 'hotkey.register_failed'
    Test-Check 'AS-HINT-PRE' 'keybindings-modes/1.5' '前提: 呼び出しキーの登録に失敗する' '1 件' "$failed 件" ($failed -eq 1)
    Show-Furler
    Save-Shot 'hint1' 'furler'
    Send-Text 'f'
    Save-Shot 'hint2' 'furler'
    Hide-Furler
    Hide-Furler
    if (Test-FurlerVisible) { throw 'ウィンドウを閉じられない（案内の 2 回目の表示の前）' }
    Show-Furler
    Save-Shot 'hint3' 'furler'
    Add-ImageCheck 'AS-HINT-SHOW' 'ui/5.13' '案内が出て、入力を変えると消える（文言は hint1.png）' 'mark_status' 'hint1' 'hint2' 'disappear'
    Add-ImageCheck 'AS-HINT-AGAIN' 'ui/5.13' '次の表示で、案内がまた出る' 'mark_status' 'hint2' 'hint3' 'appear'
  }
} finally {
  if ($registered) { [void][FurlerTest.Hot]::UnregisterHotKey([IntPtr]::Zero, $HotKeyId) }
  Complete-UiVerify -Summary @("scan_ms: $ScanMs")
  if (Test-Path -LiteralPath $Base) { Remove-Item -LiteralPath $Base -Recurse -Force -ErrorAction SilentlyContinue }
}
Write-Info '次に、python3 scripts\check_gui_evidence.py で、判定を集計する（出力先は、上の「記録:」の行）。'
