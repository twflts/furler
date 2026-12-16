<#
.SYNOPSIS
  全体レビュー（bug_reports/20261212）の Medium・Low の修正のうち、画面の操作で確かめられるものの実機の確認を、自動で行う。
  共通の処理は tests\gui\verify_ui_lib.ps1。

.DESCRIPTION
  シナリオ（-Scenario で選べる。 既定は全部）:
    A  WATCH-13、WATCH-18: 監視の対象のフォルダーを消し、すぐ作り直し、F5 で再読み込みする。 作り直した後に増えたファイルが、
       検索で見つかる（監視が止まっていた間の変更を、差分走査で拾う）。 警告 watch.root_gone に、インデックスの名前が付く。
    B  WATCH-09: 走査の途中（Windows のフォルダー全体の作成）で終了する。 終了が 5 秒以内に終わる。
    C  WIN-17: 終了の保存が失敗する（スナップショットのファイルを、共有なしで開いておく）。 ログに store.write_failed が残る。
    D  WIN-08: Mica、タイトル バー、入力欄の背景色の指定を、F5 で切り替えることを繰り返しても、終了しない。
    E  KEY-06、KEY-08: 割り当てた（none）Ctrl+Backspace と Ctrl+Space で、入力欄に文字が入らない。 履歴の消去の確認のダイアログの表示中に、
       ホットキーを押しても、ダイアログとウィンドウが残る。
    F  WIN-12: 終了の保存の後、icon_cache に icons.bin だけが残る。 前回の取り残しの icons.bin.tmp は、消える。

  直接は確かめられないもの（MANUAL。 docs/verification/review_20261212_runbook.md）: WATCH-08（監視を始められない）、WATCH-12（OS による
  読み取りの中断）、KEY-11（フックの終了の失敗）、WIN-13（モニターの取得の失敗）、WIN-17 のトレイ メニュー、WIN-18 の DWM 境界、
  ACT-06/KEY-13（External Launcher の遷移）。

  Windows の設定は変えない。 Furler の設定と、%LOCALAPPDATA%\Furler のインデックスの保存（idx_*.snap）、アイコンの保存
  （icon_cache、icon_cache_alt）は、出力先に退避し、終わりに戻す。 クリップボードは上書きされる。 Enter は送らない。
  実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 3 分）は、マウスとキーボードに触れない。
  結果は dist\verify\review_m4\<日時>[_<Label>]\ に出る。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 初回の実行で不具合があれば、
     画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER Scenario
  実行するシナリオ（A〜F）。 一部だけ実行した記録は、実行していない項目が MISSING になる。
.PARAMETER SettleMs
  表示、入力、再読み込みの後、判定までに待つ時間（ミリ秒）。 既定 1000。
.PARAMETER StartupMs
  起動の後、インデックスの読み込みを待つ時間（ミリ秒）。 既定 4000。
.PARAMETER ScanQuitMs
  シナリオ B で、起動の後、終了を要求するまでの時間（ミリ秒）。 既定 1500。
.PARAMETER Trace
  診断ビルド（dist\bin\test\furler-hooktrace.exe。 build_run.ps1 -Step TestTools で作る）で実行し、入力欄に届いた Space、Backspace、
  IME のキーと、空白と制御文字の WM_CHAR の経過を、記録の hook_trace.txt に残す（KEY-06 の調査用）。 入力した文字は、記録しない。
.PARAMETER IconMs
  シナリオ F で、ウィンドウを表示した後、アイコンの取得と縮小を待つ時間（ミリ秒）。 既定 3000。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateSet('A', 'B', 'C', 'D', 'E', 'F')][string[]]$Scenario = @('A', 'B', 'C', 'D', 'E', 'F'),
  [ValidateRange(100, 10000)][int]$SettleMs = 1000,
  [ValidateRange(1000, 120000)][int]$StartupMs = 4000,
  [ValidateRange(200, 60000)][int]$ScanQuitMs = 1500,
  [ValidateRange(500, 60000)][int]$IconMs = 3000,
  [switch]$Trace
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')

$m4Dir = Join-Path (Join-Path $env:TEMP 'furler-v2') 'm4'
$root = Join-Path $m4Dir 'root'
$script:Notes = @()

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class FurlerImm {
    [DllImport("imm32.dll")] static extern IntPtr ImmGetContext(IntPtr h);
    [DllImport("imm32.dll")] static extern bool ImmGetOpenStatus(IntPtr c);
    [DllImport("imm32.dll")] static extern bool ImmReleaseContext(IntPtr h, IntPtr c);
    // 入力欄の IME が、オン（日本語の入力）か。 読み取りだけで、状態は変えない。
    public static bool IsOpen(IntPtr h) {
        IntPtr c = ImmGetContext(h);
        if (c == IntPtr.Zero) { return false; }
        bool open = ImmGetOpenStatus(c);
        ImmReleaseContext(h, c);
        return open;
    }
}
'@

# 監視の対象のフォルダーを、作り直す。 Files は、中に作るファイル。
function New-M4Root([string[]]$Files = @('m4_before.txt')) {
  if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root -Recurse -Force }
  [void](New-Item -ItemType Directory -Path $root -Force)
  foreach ($f in $Files) { Set-Content -LiteralPath (Join-Path $root $f) -Value 'x' }
}

# 位置より後に増えた furler.log の文字列。
function Get-LogText([long]$Offset) {
  if (-not (Test-Path -LiteralPath $script:LogFile)) { return '' }
  $bytes = [System.IO.File]::ReadAllBytes($script:LogFile)
  if ($bytes.Length -le $Offset) { return '' }
  return [System.Text.Encoding]::UTF8.GetString($bytes, [int]$Offset, $bytes.Length - [int]$Offset)
}

# 制御文字を <U+XXXX> にして、見える形にする。
function Format-Text([string]$Text) {
  return (($Text.ToCharArray() | ForEach-Object { if ([int]$_ -lt 32 -or [int]$_ -eq 127) { '<U+{0:X4}>' -f [int]$_ } else { [string]$_ } }) -join '')
}

# 名前を検索し、先頭の候補のパスに、名前が含まれるか（copy_path で読む。 修飾キーの送信が効くときだけ使う）。
function Test-Found([string]$Name) {
  Reset-Query $Name
  Start-Sleep -Milliseconds $SettleMs
  $path = Get-SelectedPathViaClipboard
  return ($path -like "*$Name*")
}

function Remove-AllSnapshots {
  foreach ($f in @(Get-ChildItem -LiteralPath $script:LocalDir -Filter 'idx_*.snap' -ErrorAction SilentlyContinue)) { Remove-LocalItem $f.Name }
}

# シナリオを実行する。 中断しても、残りのシナリオを続ける。 終わりに、Furler を止め、試験のフォルダーを消す。
function Invoke-Scenario([string]$Key, [scriptblock]$Body) {
  if ($Scenario -notcontains $Key) { return }
  Write-Info "==== シナリオ $Key ===="
  try {
    & $Body
  } catch {
    Write-Warning "シナリオ $Key が中断した: $($_.Exception.Message)"
    $script:Notes += "scenario_${Key}_aborted: $($_.Exception.Message)"
    try { Save-Shot "abort_$Key" 'furler' } catch { Write-Warning "中断の画面を撮影できない: $($_.Exception.Message)" }
  } finally {
    Get-Process -Name 'furler' -ErrorAction SilentlyContinue | Stop-Process
    [void](Wait-Until { -not (Get-Process -Name 'furler' -ErrorAction SilentlyContinue) } 5000)
    $script:Started = $false
    if (Test-Path -LiteralPath $m4Dir) { Remove-Item -LiteralPath $m4Dir -Recurse -Force -ErrorAction SilentlyContinue }
  }
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'review_m4' -Label $Label -SettleMs $SettleMs -LocalPatterns @('idx_*.snap', 'icon_cache', 'icon_cache_alt')
$traceFile = Join-Path $script:LocalDir 'hook_trace.log'
$traceStart = if (Test-Path -LiteralPath $traceFile) { (Get-Item -LiteralPath $traceFile).Length } else { 0 }
if ($Trace) {
  $traceSrc = Join-Path $ProjectDir 'dist\bin\test\furler-hooktrace.exe'
  if (-not (Test-Path -LiteralPath $traceSrc)) { throw "furler-hooktrace.exe がない: $traceSrc（build_run.ps1 -Step TestTools を先に実行する）" }
  # プロセス名が furler になるよう、別のフォルダーに furler.exe として複製して使う（共通の処理が、furler のプロセスを探すため）。
  $traceDir = Join-Path (Join-Path $env:TEMP 'furler-v2') 'trace'
  [void](New-Item -ItemType Directory -Path $traceDir -Force)
  Copy-Item -LiteralPath $traceSrc -Destination (Join-Path $traceDir 'furler.exe') -Force
  $script:Exe = Join-Path $traceDir 'furler.exe'
}
try {
  Invoke-Scenario 'A' {
    Save-Step 'A'
    New-M4Root @('m4_before.txt')
    Set-Case 'config_review_m4_watch.toml'
    $off = Get-LogLength
    Start-Furler -StartupMs $StartupMs
    if (-not (Find-ModifierMethod)) {
      Add-Check 'RM4-WATCH-start' 'watcher-scanner/WATCH-13' '起動時のファイルが検索で見つかる' '見つかる' '修飾キーの送信が効かない' 'MANUAL'
      Add-Check 'RM4-WATCH18-name' 'watcher-scanner/WATCH-18' '警告 watch.root_gone に、インデックスの名前が付く' '[name: M4Watch]' '修飾キーの送信が効かない' 'MANUAL'
      Add-Check 'RM4-WATCH13-diff' 'watcher-scanner/WATCH-13' '監視が止まっていた間に作ったファイルが、再読み込みの後に見つかる' '見つかる' '修飾キーの送信が効かない' 'MANUAL'
      return
    }
    $found = Test-Found 'm4_before'
    Test-Check 'RM4-WATCH-start' 'watcher-scanner/WATCH-13' '起動時のファイルが検索で見つかる（試験の前提）' '見つかる' $(if ($found) { '見つかる' } else { '見つからない' }) $found

    # 監視の対象を消す。 監視は「対象がない」状態になり、警告を出す。 次の存在の確認は、10 秒後。
    Remove-Item -LiteralPath $root -Recurse -Force
    $warned = Wait-Until { (Get-LogText $off) -match 'watch\.root_gone' } 10000
    $text = Get-LogText $off
    $named = $text -match 'watch\.root_gone[^\r\n]*\[name: M4Watch\]'
    Test-Check 'RM4-WATCH18-name' 'watcher-scanner/WATCH-18' '対象のフォルダーが消えたとき、警告 watch.root_gone に、インデックスの名前が付く' 'watch.root_gone ... [name: M4Watch]' $(if ($warned) { if ($named) { '名前あり' } else { '名前なし' } } else { '警告なし' }) $named

    # 作り直して、次の存在の確認（10 秒後）より前に、再読み込みする。 新しい監視は、開けるため、再走査を要求しない。
    New-M4Root @('m4_after.txt')
    Invoke-Reload
    Start-Sleep -Milliseconds 3000
    $after = Test-Found 'm4_after'
    Save-Shot 'A1' 'furler'
    Test-Check 'RM4-WATCH13-diff' 'watcher-scanner/WATCH-13' '監視が止まっていた間に作ったファイルが、再読み込みの後に見つかる（引き継いだインデックスを差分走査する）' '見つかる' $(if ($after) { '見つかる' } else { '見つからない' }) $after
    Hide-Furler
  }

  Invoke-Scenario 'B' {
    Save-Step 'B'
    Remove-AllSnapshots
    Set-Case 'config_review_m4_scan.toml'
    Start-Furler
    Start-Sleep -Milliseconds $ScanQuitMs
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $exited = $true
    try { Stop-FurlerGracefully } catch { $exited = $false }
    $sw.Stop()
    $sec = [Math]::Round($sw.Elapsed.TotalSeconds, 1)
    $script:Notes += "scan_quit_seconds: $sec"
    Test-Check 'RM4-WATCH09-exit' 'watcher-scanner/WATCH-09' '走査の途中で終了を要求すると、5 秒以内にプロセスが終わる' '5 秒未満' "$sec 秒（終了: $exited）" ($exited -and $sec -lt 5)
  }

  Invoke-Scenario 'C' {
    Save-Step 'C'
    Remove-AllSnapshots
    New-M4Root @('m4_before.txt')
    Set-Case 'config_review_m4_watch.toml'
    Start-Furler -StartupMs $StartupMs
    Stop-FurlerGracefully
    $snaps = @(Get-ChildItem -LiteralPath $script:LocalDir -Filter 'idx_*.snap' -File)
    Save-FileList 'C1' 'idx_*.snap'
    if ($snaps.Count -ne 1) {
      Add-Check 'RM4-WIN17-log' 'ui/WIN-17' '終了の保存の失敗が、ログに残る' 'store.write_failed' "前提が成立しない（スナップショット $($snaps.Count) 個）" 'FAIL'
      return
    }
    Start-Furler -StartupMs $StartupMs
    # スナップショットを、共有なしで開いておく。 終了の保存は、置き換えに失敗する。
    $lock = [System.IO.File]::Open($snaps[0].FullName, [System.IO.FileMode]::Open, [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None)
    try {
      # 変更を起こして、保存の対象にする。
      Set-Content -LiteralPath (Join-Path $root 'm4_dirty.txt') -Value 'x'
      Start-Sleep -Milliseconds 3000
      $off = Get-LogLength
      Stop-FurlerGracefully
    } finally {
      $lock.Dispose()
    }
    $text = Get-LogText $off
    $logged = $text -match 'store\.write_failed'
    Test-Check 'RM4-WIN17-log' 'ui/WIN-17' '終了の保存に失敗したとき、store.write_failed がログに残る' 'store.write_failed がある' $(if ($logged) { 'ある' } else { 'ない' }) $logged
  }

  Invoke-Scenario 'D' {
    Save-Step 'D'
    Set-Case 'config_review_m4_look_a.toml'
    Start-Furler -StartupMs $StartupMs
    Send-Text 'a'
    $alive = $true
    foreach ($i in 1..4) {
      Set-Case 'config_review_m4_look_b.toml'
      Invoke-Reload
      Set-Case 'config_review_m4_look_a.toml'
      Invoke-Reload
      if (-not (Get-Process -Name 'furler' -ErrorAction SilentlyContinue)) { $alive = $false; break }
    }
    $typed = if ($alive) { Get-Query } else { '' }
    if ($alive) { Save-Shot 'D1' 'furler' }
    Test-Check 'RM4-WIN08-alive' 'ui/WIN-08' 'Mica、タイトル バー、入力欄の背景色を、再読み込みで切り替えることを 4 回繰り返しても、プロセスが終了しない' '生きている' $(if ($alive) { '生きている' } else { '終了した' }) $alive
    Test-Check 'RM4-WIN08-input' 'ui/WIN-08' '切り替えの後も、入力欄に入力した文字が残る' 'a' (Format-Text $typed) ($typed -eq 'a')
  }

  Invoke-Scenario 'E' {
    Save-Step 'E'
    Set-Case 'config_review_m4_keys.toml'
    Start-Furler -StartupMs $StartupMs
    if (-not (Find-ModifierMethod)) {
      foreach ($id in 'RM4-KEY06-ctrl-backspace', 'RM4-KEY06-ctrl-space', 'RM4-KEY08-dialog-shown', 'RM4-KEY08-window', 'RM4-KEY08-dialog') {
        Add-Check $id 'keybindings-modes/KEY-06,KEY-08' '修飾キーの送信が効かないため、自動で確かめられない' '-' '修飾キーの送信が効かない' 'MANUAL'
      }
      return
    }
    # KEY-06: Ctrl+Backspace（0x7F）と Ctrl+Space の文字が、入力欄に入らない（設定で、どちらも none を割り当てている）。
    Reset-Query 'abc'
    Send-Chord $VK.Back @($VK.Ctrl)
    $q1 = Get-Query
    Test-Check 'RM4-KEY06-ctrl-backspace' 'keybindings-modes/KEY-06' 'Ctrl+Backspace で、入力欄の文字が変わらない（DEL の文字が入らない）' 'abc' (Format-Text $q1) ($q1 -eq 'abc')
    Reset-Query 'abc'
    $imeOpen = [FurlerImm]::IsOpen((Get-EditWindow))
    $script:Notes += "ime_open_at_key06: $imeOpen"
    # Space を離した後で、キーを送り直す常駐プログラム（AutoHotkey の Space and Shift など）に備えて、Ctrl を 60 ms 余分に押し続ける
    # （方法 0 は、Space を離した直後に Ctrl を離し、再送された Space が、Ctrl なしで届く。 2026-12-16 の実行）。
    $savedMethod = $script:ModMethod
    if ($script:ModMethod -eq 0) { $script:ModMethod = 1 }
    Send-Chord 0x20 @($VK.Ctrl)
    $script:ModMethod = $savedMethod
    $q2 = Get-Query
    # IME がオンのとき、Ctrl+Space は IME が処理する（VK_PROCESSKEY）。 Furler のキーの割り当てを通らず、空白が入る。 判定できない。
    if (($q2 -ne 'abc') -and $imeOpen) {
      Add-Check 'RM4-KEY06-ctrl-space' 'keybindings-modes/KEY-06' 'Ctrl+Space で、入力欄の文字が変わらない（空白が入らない）' 'abc' "$(Format-Text $q2)（IME がオンのため、判定できない。 IME をオフにして、もう一度実行する）" 'MANUAL'
    } else {
      Test-Check 'RM4-KEY06-ctrl-space' 'keybindings-modes/KEY-06' 'Ctrl+Space で、入力欄の文字が変わらない（空白が入らない）' 'abc' (Format-Text $q2) ($q2 -eq 'abc')
    }

    # KEY-08: 履歴の消去の確認（Ctrl+Shift+Delete）の表示中に、ホットキー（Ctrl+Alt+F9）を押しても、何も起きない。
    Reset-Query ''
    Send-Chord $VK.Delete @($VK.Ctrl, $VK.Shift)
    $shown = Wait-Until { [FurlerUi]::FindByClass('#32770') -ne [IntPtr]::Zero } 5000
    Test-Check 'RM4-KEY08-dialog-shown' 'keybindings-modes/KEY-08' '履歴の消去の確認のダイアログが表示される（試験の前提）' '表示される' $(if ($shown) { '表示された' } else { '表示されない' }) $shown
    if (-not $shown) { return }
    Send-Chord 0x78 @($VK.Ctrl, $VK.Alt)
    Start-Sleep -Milliseconds $SettleMs
    $visible = Test-FurlerVisible
    $stillDialog = ([FurlerUi]::FindByClass('#32770') -ne [IntPtr]::Zero)
    Save-Shot 'E1' 'furler'
    Test-Check 'RM4-KEY08-window' 'keybindings-modes/KEY-08' 'ダイアログの表示中にホットキーを押しても、Furler のウィンドウが隠れない' '表示のまま' $(if ($visible) { '表示のまま' } else { '隠れた' }) $visible
    Test-Check 'RM4-KEY08-dialog' 'keybindings-modes/KEY-08' 'ダイアログの表示中にホットキーを押しても、ダイアログが残る' '残る' $(if ($stillDialog) { '残る' } else { '消えた' }) $stillDialog
    # ダイアログを「いいえ」（IDNO = 7）で閉じる。 履歴は消えない。
    $dlg = [FurlerUi]::FindByClass('#32770')
    if ($dlg -ne [IntPtr]::Zero) { [void][FurlerUi]::PostMessageW($dlg, 0x0111, [IntPtr]7, [IntPtr]::Zero) }
    [void](Wait-Until { [FurlerUi]::FindByClass('#32770') -eq [IntPtr]::Zero } 3000)
  }

  Invoke-Scenario 'F' {
    Save-Step 'F'
    Remove-LocalItem 'icon_cache'
    Remove-LocalItem 'icon_cache_alt'
    # 前回の保存の取り残し（icons.bin.tmp）。 起動で消える（WIN-12）。
    $cacheDir = Join-Path $script:LocalDir 'icon_cache'
    [void](New-Item -ItemType Directory -Path $cacheDir -Force)
    Set-Content -LiteralPath (Join-Path $cacheDir 'icons.bin.tmp') -Value 'stale'
    Set-Case 'config_scale_c.toml'
    Start-Furler
    Start-Sleep -Milliseconds $IconMs
    $staleAtRun = Test-Path -LiteralPath (Join-Path $cacheDir 'icons.bin.tmp')
    Stop-FurlerGracefully
    Save-FileList 'F1' '*' 'icon_cache'
    $bin = Test-Path -LiteralPath (Join-Path $cacheDir 'icons.bin')
    $tmp = Test-Path -LiteralPath (Join-Path $cacheDir 'icons.bin.tmp')
    Test-Check 'RM4-WIN12-stale-tmp' 'ui/WIN-12' '前回の取り残しの icons.bin.tmp が、起動の後に消える' '消える' $(if ($staleAtRun) { '残っている' } else { '消えた' }) (-not $staleAtRun)
    Test-Check 'RM4-WIN12-icons' 'ui/WIN-12' '終了の保存の後、icons.bin があり、icons.bin.tmp がない' 'icons.bin のみ' "icons.bin: $bin、icons.bin.tmp: $tmp" ($bin -and -not $tmp)
  }

  # 自動では確かめられない項目。 手順は docs/verification/review_20261212_runbook.md。
  Add-Check 'RM4-MANUAL-WATCH08' 'watcher-scanner/WATCH-08' '監視を始められないとき、警告 watch.disabled が出る' '出る' '手作業（docs/verification/）' 'MANUAL'
  Add-Check 'RM4-MANUAL-WATCH12' 'watcher-scanner/WATCH-12' '媒体の取り外しで、読み取りが中断されても、CPU を使い続けない' '使い続けない' '手作業（docs/verification/）' 'MANUAL'
  Add-Check 'RM4-MANUAL-KEY11' 'keybindings-modes/KEY-11' '呼び出しキーのフックを解除する操作（再読み込み、終了）で、固まらない' '固まらない' '手作業（docs/verification/）' 'MANUAL'
  Add-Check 'RM4-MANUAL-WIN13' 'ui/WIN-13' 'モニターの構成が変わった後も、ウィンドウが画面内に出る' '出る' '手作業（docs/verification/）' 'MANUAL'
  Add-Check 'RM4-MANUAL-WIN17-tray' 'ui/WIN-17' 'トレイ メニューの表示中に、ホットキーを押しても、ウィンドウが隠れない' '隠れない' '手作業（docs/verification/）' 'MANUAL'
  Add-Check 'RM4-MANUAL-WIN18' 'ui/WIN-18' 'title_bar = true と remember_position = true で、位置が右へずれない' 'ずれない' '手作業（docs/verification/）' 'MANUAL'
  Add-Check 'RM4-MANUAL-ACT06' 'actions/ACT-06' 'External Launcher と引数入力モードを行き来しても、対象と検索語が保たれる' '保たれる' '手作業（docs/verification/）' 'MANUAL'
} catch {
  Save-Abort $_
  throw
} finally {
  if ($Trace -and (Test-Path -LiteralPath $traceFile)) {
    $traceBytes = [System.IO.File]::ReadAllBytes($traceFile)
    if ($traceBytes.Length -gt $traceStart) {
      [System.IO.File]::WriteAllText((Join-Path $script:Out 'hook_trace.txt'), [System.Text.Encoding]::UTF8.GetString($traceBytes, [int]$traceStart, $traceBytes.Length - [int]$traceStart))
    }
  }
  Complete-UiVerify -Summary $script:Notes
}
Write-Info '次に、python3 scripts\check_gui_evidence.py で、判定を集計する（出力先は、上の「記録:」の行）。'
