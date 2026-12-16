<#
.SYNOPSIS
  引数入力のモード（Tab）に入れる拡張子と、引数つきの起動の方法（actions の要件 6.1、6.4、6.9、6.11、6.14、6.16）の実機の確認。
  Furler の操作と撮影を自動で行い、判定は scripts\check_gui_evidence.py が行う。

.DESCRIPTION
  Windows の設定は変えない。 このスクリプトが行うのは、Furler の設定ファイルの差し替え、起動と表示、キー入力、撮影、後始末だけである。
  Enter（実行）は、ケース c、d、e で送る。 起動されるのは、echoargs.exe（の複製）だけである。 open（OS の関連付け）の方法は、実行しない（.log は 2 番目の EchoArgs を選び、.md は Ctrl+Tab で External Launcher モードに入るだけである）。
  共通の処理は tests\gui\verify_ui_lib.ps1 にある。

  事前: build\build_run.ps1 -Step Release,TestTools で、dist\bin\furler.exe と dist\bin\test\echoargs.exe を作る。
  試験データ: 実行の開始で、スクリプトが作る（tests\gui\gui_testdata.ps1。 揃っていれば、作らない）。 手で作る必要はない。
  設定: tests\gui\configs\config_args_<記号>.toml（試験データ %TEMP%\furler-v2\ui\args）
    a  内蔵の既定だけ（exe、com、lnk、bat、cmd が入る。 txt、md は入らない）
    b  既定の上書き（exe と lnk は入らない。 md は open で入る。 txt は外部アプリケーション EchoArgs で入る）
    c  txt だけの索引と、EchoArgs（args = ["{1}", "{path}", "{2:quote}"]）。 受け取った引数を ECHOARGS_OUT に書く
    e  d に、予約名 open の外部アプリケーションを足す（警告 external.name_reserved が 1 件。 方法は d と同じ）。 さらに、.exe を external_name = ["EchoArgs", "open"] にする（既定の方法の確認）
    d  c に、2 つ目の方法 EchoArgsTwo（args = ["second", "{path}", "{1}"]）を足す。 external_name = ["EchoArgs", "EchoArgsTwo"]

  撮影（<名前>.png）と判定（Tab の前 0、後 1。 入るなら入力欄にラベル Args: が出て、入力欄が変わる）:
    A_exe、A_bat、A_cmd、A_lnk  変わる（入る）                  AR-A-exe、AR-A-bat、AR-A-cmd、AR-A-lnk
    A_txt、A_md                 変わらない（入らない）           AR-A-txt、AR-A-md
    B_exe、B_lnk                変わらない（args_input = false）  AR-B-exe、AR-B-lnk
    B_txt、B_md、B_bat          変わる（入る）                  AR-B-txt、AR-B-md、AR-B-bat
  名前が長い対象（A_long）の Tab の後も、入力欄は、ウィンドウの内側に残る（AR-LONG-LABEL）
  入れない対象（A_txt、A_md、B_exe、B_lnk）では、Tab の後に、引数を渡せない理由の行が出て、ウィンドウが高くなる（AR-REASON-A-txt、AR-REASON-A-md、AR-REASON-B-exe、AR-REASON-B-lnk。 actions 6.4、6.14）
  引数つきの実行（echoargs が書いた引数）:
    AR-RUN-1  入力 -R "a b"  → -R、<パス>、a b（{1} は引用符なし、{2:quote} は 1 つの引数）
    AR-RUN-2  入力 "x y"     → x、y、<パス>（{1} は引用符なしで差し込まれ、プログラムが分ける。 {2:quote} は省かれる）

  方法の選択（ケース d。 Ctrl+Tab は、Find-ModifierMethod が効く方法を決めてから送る。 効かない環境では、MANUAL）:
    AR-METHOD-PICK   Tab、Ctrl+Tab、↓、Enter（確定。 実行しない）、入力 q、Enter  → second、<パス>、q（2 つ目の方法で実行）
    AR-METHOD-ESC    Tab、Ctrl+Tab、↓、Esc（取り消し。 ウィンドウは閉じない）、入力 r、Enter  → r、<パス>（先頭の方法で実行）
    AR-METHOD-NORUN  確定、取り消し、クリック、方法が 1 つの対象での Ctrl+Tab では起動せず、起動は、実行した 11 回だけ
    AR-METHOD-LIST   Ctrl+Tab で、候補の一覧が方法の一覧に替わる（撮影の差分）
    AR-METHOD-LABEL  Ctrl+Tab で、入力ボックスのラベルが Args[...] から External Launcher: に替わる（入力欄の撮影の差分。 文字は読まない）
    AR-METHOD-KEEP   2 つ目を確定した後、別の対象へ Tab で移っても、2 つ目の方法のまま（要件 6.20）
    AR-METHOD-RELOAD 2 つ目を確定した後、F5 で設定を再読み込みすると、先頭の方法に戻る（要件 6.22）
    AR-METHOD-CLICK  External Launcher モードで、一覧の行をクリックしても、選択は変わらない（ui 3.16）
    AR-METHOD-ONE    方法が 1 つの対象（.md）でも、Ctrl+Tab で External Launcher モードに入る（一覧が変わる。 要件 6.17）
    AR-METHOD-NRUN   通常の一覧から Ctrl+Tab（引数入力モードに入らない）、↓、Enter  → second、<パス>（2 つ目の方法で、引数なしで、すぐ実行。 要件 6.18）
    AR-METHOD-NESC   通常の一覧から Ctrl+Tab、Esc（通常の一覧に戻る）、Tab（引数入力モード）、入力 e、Enter  → e、<パス>（先頭の方法。 要件 6.19）
    AR-METHOD-NTAB   通常の一覧から Ctrl+Tab、Tab（方法の一覧を表示したまま引数入力モード）、↓（強調が 2 つ目へ）、入力 w、Enter  → second、<パス>、w（要件 6.23）
    AR-METHOD-NTESC  上の状態（方法の一覧 + 引数入力）で Esc（一番最初の通常の一覧に戻る）、Tab、入力 v、Enter  → v、<パス>（先頭の方法。 要件 6.24）
    AR-MIX-ORDER     内蔵の open と外部アプリケーションを混ぜた拡張子（.log。 external_name = ["open", "EchoArgs"]）で、Ctrl+Tab、↓、Enter  → <パス>（2 番目の EchoArgs が、引数なしで実行される。 先頭は open で、実行しない。 要件 6.25）
    AR-RESERVED-WARN [[external]] の name が open（予約名）の定義は、再読み込みで、警告 external.name_reserved が 1 件出る（要件 3.15）
    AR-RESERVED-KEEP 上の再読み込みの後も、混在した一覧（.log の open、EchoArgs）が変わらない（要件 6.25）
    AR-METHOD-NTOG   通常の一覧から Ctrl+Tab、↓、Ctrl+Tab（一番最初の通常の一覧に戻る）、Tab、入力 u、Enter  → u、<パス>（先頭の方法。 要件 6.19）
    AR-DEFAULT-BUILTIN 外部アプリケーションが先頭で、open が 2 番目の一覧（.exe の furler_arg_ea.exe。 echoargs の複製）で、Tab、入力 dflt、Enter  → dflt（既定は内蔵の open。 対象が、入力した引数だけで起動する。 先頭の EchoArgs なら、dflt、<パス> の 2 つ。 要件 6.12）

  実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 1 分）は、マウスとキーボードに触れない。
  結果は dist\verify\actions_args\<日時>[_<Label>]\ に出る。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 初回の実行で不具合があれば、
     画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  キー入力と再読み込みの後、撮影までに待つ時間（ミリ秒）。 既定 1000。
.PARAMETER ScanMs
  起動の後、走査を待つ時間（ミリ秒）。 既定 8000。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(100, 10000)][int]$SettleMs = 1000,
  [ValidateRange(1000, 120000)][int]$ScanMs = 8000
)

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')

# 引数入力のモードに入っていても、入っていなくても、通常のモードの新しい表示に戻す。
# Esc は、引数入力のモードでは、モードを抜け、通常のモードでは、ウィンドウを閉じる。 2 回送れば、どちらでも、閉じた状態になる。
function Reset-Window {
  Hide-Furler
  Hide-Furler
  Show-Furler
}

# 検索語を入れて撮り（Tab の前）、Tab を押して撮る（Tab の後）。 ウィンドウの高さの前後を、`$script:TabHeights` に残す
# （引数を渡せない対象では、理由の行が出て、高くなる。 `actions/6.4`）。
$script:TabHeights = @{}
function Save-TabShots([string]$Prefix, [string]$Query) {
  Reset-Window
  Clear-Query
  Send-Text $Query
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot "${Prefix}0" 'furler'
  $r0 = Get-FurlerRect
  Send-Key $VK.Tab
  Start-Sleep -Milliseconds $SettleMs
  $r1 = Get-FurlerRect
  $script:TabHeights[$Prefix] = @(($r0.Bottom - $r0.Top), ($r1.Bottom - $r1.Top))
  Save-Shot "${Prefix}1" 'furler'
}

# 入力欄（EDIT）の左右の端と、ウィンドウの左右の端（長いラベルが、入力欄を、ウィンドウの外へ押し出さないことの確認用）。
function Get-EditSpan {
  $hwnd = Get-FurlerWindow
  $edit = [FurlerUi]::FindChild($hwnd, 'EDIT')
  if ($edit -eq [IntPtr]::Zero) { throw '入力欄（EDIT）が見つからない' }
  $re = New-Object FurlerUi+RECT
  [void][FurlerUi]::GetWindowRect($edit, [ref]$re)
  $rw = Get-FurlerRect
  return @($re.Left, $re.Right, $rw.Left, $rw.Right)
}

# Tab で入れない対象で、理由の行が出て、ウィンドウが高くなったことの判定を残す。
function Add-ReasonCheck([string]$Id, [string]$Req, [string]$What, [string]$Shot) {
  $h = $script:TabHeights[$Shot]
  $actual = if ($h) { "$($h[0]) -> $($h[1])" } else { '測っていない' }
  Test-Check $Id $Req $What '高さが増える' $actual ($h -and ($h[1] -gt $h[0]))
}

# Tab の後に、入力欄が変わる（引数入力のモードに入る）ことの判定を残す。 撮影の名前は、<Shot>0（前）と <Shot>1（後）。
function Add-EnterCheck([string]$Id, [string]$Req, [string]$What, [string]$Shot) {
  Add-ImageCheck $Id $Req $What 'diff_input' "${Shot}0" "${Shot}1" 'diff'
}

# Tab の後に、入力欄が変わらない（引数入力のモードに入らない）ことの判定を残す。
function Add-StayCheck([string]$Id, [string]$Req, [string]$What, [string]$Shot) {
  Add-ImageCheck $Id $Req $What 'same_input' "${Shot}0" "${Shot}1" 'same'
}

# echoargs が書いた出力を、起動ごとの引数の配列にする。 出力は、起動ごとに `--- argc=N` で始まる。
function Get-EchoRuns([string]$Path) {
  if (-not (Test-Path -LiteralPath $Path)) { return @() }
  $text = [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8)
  $chunks = @([regex]::Split($text, '(?m)^--- argc=\d+\r?\n') | Where-Object { $_ -ne '' })
  return @($chunks | ForEach-Object { , @($_ -split '\r?\n' | Where-Object { $_ -ne '' }) })
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'actions_args' -Label $Label -SettleMs $SettleMs
try {
  $echoOut = Join-Path $script:Out 'echoargs.txt'
  $echoExe = Join-Path $env:FURLER_TEST_BIN 'echoargs.exe'
  if (-not (Test-Path -LiteralPath $echoExe)) { throw "echoargs.exe がない: $echoExe（build\build_run.ps1 -Step TestTools で作る）" }
  # Furler の子の起動が、この環境変数を引き継ぐ（Furler の起動の前に設定する）。
  $env:ECHOARGS_OUT = $echoOut

  Write-Info '[A] 内蔵の既定だけ'
  Set-Case 'config_args_a.toml'
  Start-Furler -StartupMs $ScanMs
  foreach ($t in 'exe', 'bat', 'cmd', 'lnk', 'txt', 'md') { Save-TabShots "A_$t" "furler_arg_$t" }
  # 名前が長い対象で、Tab の後（引数入力のモード）の入力欄の位置を測る（ラベルが長い）。
  Save-TabShots 'A_long' 'furler_arg_long'
  $longSpan = Get-EditSpan

  Write-Info '[B] 既定の上書き'
  Set-Case 'config_args_b.toml'
  Invoke-Reload -WaitMs $SettleMs
  Start-Sleep -Milliseconds ($SettleMs * 2)
  foreach ($t in 'exe', 'lnk', 'txt', 'md', 'bat') { Save-TabShots "B_$t" "furler_arg_$t" }

  Write-Info '[C] 引数つきの実行（echoargs）'
  Set-Case 'config_args_c.toml'
  Invoke-Reload -WaitMs $SettleMs
  Start-Sleep -Milliseconds ($ScanMs / 2)
  $argPath = Join-Path (Join-Path (Get-GuiUiRoot) 'args') 'furler_arg_txt.txt'
  if (Test-Path -LiteralPath $echoOut) { Remove-Item -LiteralPath $echoOut }
  $inputs = @('-R "a b"', '"x y"')
  for ($i = 0; $i -lt $inputs.Count; $i++) {
    Reset-Window
    Clear-Query
    Send-Text 'furler_arg_txt'
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Tab
    Start-Sleep -Milliseconds $SettleMs
    Send-Text $inputs[$i]
    Save-Shot "C_run$($i + 1)" 'furler'
    # Enter（実行）。 ケース c の索引は txt だけで、起動されるのは echoargs.exe だけ。 $VK に Enter はない（意図しない起動を避けるため）。
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    $n = $i + 1
    [void](Wait-Until { @(Get-EchoRuns $echoOut).Count -ge $n } 8000)
    Start-Sleep -Milliseconds $SettleMs
  }
  $runs = @(Get-EchoRuns $echoOut)

  Write-Info '[D] 方法の選択（Ctrl+Tab）'
  Set-Case 'config_args_d.toml'
  Invoke-Reload -WaitMs $SettleMs
  Start-Sleep -Milliseconds ($ScanMs / 2)
  $modOk = Find-ModifierMethod
  $runsD = @()
  if ($modOk) {
    if (Test-Path -LiteralPath $echoOut) { Remove-Item -LiteralPath $echoOut }
    # 確定: 2 つ目の方法で実行する。 確定の Enter では起動せず、入力の後の Enter で起動する。
    Reset-Window
    Clear-Query
    Send-Text 'furler_arg_txt'
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Tab
    Start-Sleep -Milliseconds $SettleMs
    Save-Shot 'D_list0' 'furler'
    Send-Chord $VK.Tab @($VK.Ctrl)
    Start-Sleep -Milliseconds $SettleMs
    Save-Shot 'D_list1' 'furler'
    Send-Key $VK.Down
    Start-Sleep -Milliseconds $SettleMs
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    Start-Sleep -Milliseconds $SettleMs
    Send-Text 'q'
    Save-Shot 'D_pick' 'furler'
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    [void](Wait-Until { @(Get-EchoRuns $echoOut).Count -ge 1 } 8000)
    Start-Sleep -Milliseconds $SettleMs
    # 取り消し: 方法を変えない（先頭）。 Esc の後も、引数入力のモードのまま（ウィンドウは閉じない）。
    Reset-Window
    Clear-Query
    Send-Text 'furler_arg_txt'
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Tab
    Start-Sleep -Milliseconds $SettleMs
    Send-Chord $VK.Tab @($VK.Ctrl)
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Down
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Escape
    Start-Sleep -Milliseconds $SettleMs
    Send-Text 'r'
    Save-Shot 'D_esc' 'furler'
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    [void](Wait-Until { @(Get-EchoRuns $echoOut).Count -ge 2 } 8000)
    Start-Sleep -Milliseconds $SettleMs

    # 別の対象へ移る: 2 つ目を確定した後、候補を 1 つ下へ動かして Tab を押す（対象を替える）。 方法は、2 つ目のまま（先頭に戻らない）。
    Reset-Window
    Clear-Query
    Send-Text 'furler_arg_t'
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Tab
    Start-Sleep -Milliseconds $SettleMs
    Send-Chord $VK.Tab @($VK.Ctrl)
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Down
    Start-Sleep -Milliseconds $SettleMs
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Down
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Tab
    Start-Sleep -Milliseconds $SettleMs
    Send-Text 'k'
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    [void](Wait-Until { @(Get-EchoRuns $echoOut).Count -ge 3 } 8000)
    Start-Sleep -Milliseconds $SettleMs

    # 再読み込み: 2 つ目を確定した後、F5 で設定を読み直す。 通常のモードに戻り、方法は先頭に戻る。
    Reset-Window
    Clear-Query
    Send-Text 'furler_arg_txt'
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Tab
    Start-Sleep -Milliseconds $SettleMs
    Send-Chord $VK.Tab @($VK.Ctrl)
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Down
    Start-Sleep -Milliseconds $SettleMs
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    Start-Sleep -Milliseconds $SettleMs
    Invoke-Reload -WaitMs $SettleMs
    Start-Sleep -Milliseconds ($ScanMs / 2)
    Clear-Query
    Send-Text 'furler_arg_txt'
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Tab
    Start-Sleep -Milliseconds $SettleMs
    Send-Text 'z'
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    [void](Wait-Until { @(Get-EchoRuns $echoOut).Count -ge 4 } 8000)
    Start-Sleep -Milliseconds $SettleMs

    # クリック: 一覧（2 行）の上を、入力欄の下の数行にわたってクリックする。 効くなら、2 行目が現在の行になり、確定で 2 つ目になる。
    # 効かない（無視する）なら、現在の行は 1 行目のままで、確定しても先頭の方法。
    Reset-Window
    Clear-Query
    Send-Text 'furler_arg_txt'
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Tab
    Start-Sleep -Milliseconds $SettleMs
    Send-Chord $VK.Tab @($VK.Ctrl)
    Start-Sleep -Milliseconds $SettleMs
    $er = New-Object FurlerUi+RECT
    [void][FurlerUi]::GetWindowRect((Get-EditWindow), [ref]$er)
    $step = [Math]::Max(2, [int](4 * [FurlerUi]::GetDpiForWindow((Get-FurlerWindow)) / 96))
    $cx = [int](($er.Left + $er.Right) / 2)
    # 探す範囲は、入力欄の下の数行に限る（下まで続けると、状態の行の警告をクリックして、ログを開き得るため）。
    for ($y = $er.Bottom + 3 * $step; $y -lt ($er.Bottom + 14 * $step); $y += $step) {
      [FurlerUi]::Click($cx, $y)
      Start-Sleep -Milliseconds 150
    }
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    Start-Sleep -Milliseconds $SettleMs
    Send-Text 'c'
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    [void](Wait-Until { @(Get-EchoRuns $echoOut).Count -ge 5 } 8000)
    Start-Sleep -Milliseconds $SettleMs

    # 通常の一覧から入る: 引数入力モードに入らず、Ctrl+Tab で External Launcher モードに入る。 確定の Enter で、2 つ目の方法を、引数なしで、すぐ実行する。
    Reset-Window
    Clear-Query
    Send-Text 'furler_arg_txt'
    Start-Sleep -Milliseconds $SettleMs
    Send-Chord $VK.Tab @($VK.Ctrl)
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Down
    Start-Sleep -Milliseconds $SettleMs
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    [void](Wait-Until { @(Get-EchoRuns $echoOut).Count -ge 6 } 8000)
    Start-Sleep -Milliseconds $SettleMs

    # Esc で通常の一覧に戻る。 その後の Tab で、引数入力モードに入れる（先頭の方法で実行する）。
    Reset-Window
    Clear-Query
    Send-Text 'furler_arg_txt'
    Start-Sleep -Milliseconds $SettleMs
    Send-Chord $VK.Tab @($VK.Ctrl)
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Down
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Escape
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Tab
    Start-Sleep -Milliseconds $SettleMs
    Send-Text 'e'
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    [void](Wait-Until { @(Get-EchoRuns $echoOut).Count -ge 7 } 8000)
    Start-Sleep -Milliseconds $SettleMs

    # External Launcher モードで Tab: 方法の一覧を表示したまま、引数入力モードに入る。 その後の ↓ は、方法の一覧の強調を動かす
    # （一覧が検索結果に戻っていれば、2 つ目の方法にならない）。 入力 w が引数になり、2 つ目の方法で実行する。
    Reset-Window
    Clear-Query
    Send-Text 'furler_arg_txt'
    Start-Sleep -Milliseconds $SettleMs
    Send-Chord $VK.Tab @($VK.Ctrl)
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Tab
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Down
    Start-Sleep -Milliseconds $SettleMs
    Send-Text 'w'
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    [void](Wait-Until { @(Get-EchoRuns $echoOut).Count -ge 8 } 8000)
    Start-Sleep -Milliseconds $SettleMs

    # その状態（方法の一覧 + 引数入力）で Esc: 一番最初の状態（通常の一覧）に戻る。 その後の Tab で、引数入力モードに入り、先頭の方法で実行する。
    Reset-Window
    Clear-Query
    Send-Text 'furler_arg_txt'
    Start-Sleep -Milliseconds $SettleMs
    Send-Chord $VK.Tab @($VK.Ctrl)
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Tab
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Down
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Escape
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Tab
    Start-Sleep -Milliseconds $SettleMs
    Send-Text 'v'
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    [void](Wait-Until { @(Get-EchoRuns $echoOut).Count -ge 9 } 8000)
    Start-Sleep -Milliseconds $SettleMs

    # External Launcher モードで、もう一度 Ctrl+Tab: 一番最初の状態（通常の一覧）に戻る。 その後の Tab で、引数入力モードに入り、先頭の方法で実行する。
    Reset-Window
    Clear-Query
    Send-Text 'furler_arg_txt'
    Start-Sleep -Milliseconds $SettleMs
    Send-Chord $VK.Tab @($VK.Ctrl)
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Down
    Start-Sleep -Milliseconds $SettleMs
    Send-Chord $VK.Tab @($VK.Ctrl)
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Tab
    Start-Sleep -Milliseconds $SettleMs
    Send-Text 'u'
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    [void](Wait-Until { @(Get-EchoRuns $echoOut).Count -ge 10 } 8000)
    Start-Sleep -Milliseconds $SettleMs

    # 内蔵の方法と外部アプリケーションの混在: 一覧は [open, EchoArgs]。 ↓ で 2 番目（EchoArgs）を選んで Enter。 先頭の open は、実行しない（.log の関連付けのアプリが起動するため）。
    Reset-Window
    Clear-Query
    Send-Text 'furler_arg_mix'
    Start-Sleep -Milliseconds $SettleMs
    Send-Chord $VK.Tab @($VK.Ctrl)
    Start-Sleep -Milliseconds $SettleMs
    Save-Shot 'D_mix' 'furler'
    Send-Key $VK.Down
    Start-Sleep -Milliseconds $SettleMs
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    [void](Wait-Until { @(Get-EchoRuns $echoOut).Count -ge 11 } 8000)
    Start-Sleep -Milliseconds $SettleMs
    $runsD = @(Get-EchoRuns $echoOut)

    # 方法が 1 つの対象（.md）: Ctrl+Tab で、External Launcher モードに入る（一覧が変わる。 起動はしない）。
    Reset-Window
    Clear-Query
    Send-Text 'furler_arg_md'
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Tab
    Start-Sleep -Milliseconds $SettleMs
    Save-Shot 'D_noop0' 'furler'
    Send-Chord $VK.Tab @($VK.Ctrl)
    Start-Sleep -Milliseconds $SettleMs
    Save-Shot 'D_noop1' 'furler'
    Hide-Furler
    Hide-Furler
  }

  # ---- 予約名の外部アプリケーション（ケース e）。 再読み込みで、警告がログに 1 件出て、混在した一覧は変わらない ----
  $reservedWarn = -1
  $reservedKeep = $false
  $defaultRuns = @()
  if ($modOk) {
    Write-Info '[E] 予約名の外部アプリケーション'
    if (Test-Path -LiteralPath $echoOut) { Remove-Item -LiteralPath $echoOut }
    $logPos = Get-LogLength
    Set-Case 'config_args_e.toml'
    Invoke-Reload -WaitMs $SettleMs
    Start-Sleep -Milliseconds ($ScanMs / 2)
    $reservedWarn = Get-IdCount $logPos 'external.name_reserved'
    # 混在した一覧は、変わらない: .log で Ctrl+Tab、↓、Enter（2 番目の EchoArgs が、引数なしで実行される）。
    Reset-Window
    Clear-Query
    Send-Text 'furler_arg_mix'
    Start-Sleep -Milliseconds $SettleMs
    Send-Chord $VK.Tab @($VK.Ctrl)
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Down
    Start-Sleep -Milliseconds $SettleMs
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    $reservedKeep = Wait-Until { @(Get-EchoRuns $echoOut).Count -ge 1 } 8000
    Start-Sleep -Milliseconds $SettleMs

    # 既定の方法: .exe の一覧は [EchoArgs, open]（外部アプリケーションが先頭）。 Tab で引数入力モードに入り、入力 dflt、Enter。
    # 既定が内蔵の open なら、対象（echoargs の複製）が、入力した引数だけで起動する（出力は dflt の 1 行）。 先頭の EchoArgs なら、dflt とパスの 2 行になる。
    # どちらも echoargs だけが起動するため、Enter を送ってよい。 起動しなければ、出力の件数が増えず、失敗になる。
    Reset-Window
    Clear-Query
    Send-Text 'furler_arg_ea'
    Start-Sleep -Milliseconds $SettleMs
    Send-Key $VK.Tab
    Start-Sleep -Milliseconds $SettleMs
    Send-Text 'dflt'
    [FurlerUi]::Press([uint16]0x0D, [uint16]0)
    [void](Wait-Until { @(Get-EchoRuns $echoOut).Count -ge 2 } 8000)
    Start-Sleep -Milliseconds $SettleMs
    $defaultRuns = @(Get-EchoRuns $echoOut)
  }

  # ---- 項目の判定 ----
  $req = 'actions'
  Add-EnterCheck 'AR-A-exe' "$req/6.4" '既定: .exe は、Tab で引数入力のモードに入る（入力欄が変わる）' 'A_exe'
  Add-EnterCheck 'AR-A-bat' "$req/6.4" '既定: .bat は、Tab で引数入力のモードに入る（cmd）' 'A_bat'
  Add-EnterCheck 'AR-A-cmd' "$req/6.4" '既定: .cmd は、Tab で引数入力のモードに入る（cmd）' 'A_cmd'
  Add-EnterCheck 'AR-A-lnk' "$req/6.4" '既定: .lnk は、Tab で引数入力のモードに入る（open）' 'A_lnk'
  Add-StayCheck 'AR-A-txt' "$req/6.4" '既定: .txt は、Tab で引数入力のモードに入らない（入力欄が同じ）' 'A_txt'
  Add-StayCheck 'AR-A-md' "$req/6.4" '既定: .md は、Tab で引数入力のモードに入らない' 'A_md'
  Add-StayCheck 'AR-B-exe' "$req/6.14" 'args_input = false: .exe は、Tab で引数入力のモードに入らない' 'B_exe'
  Add-StayCheck 'AR-B-lnk' "$req/6.14" 'args_input = false: .lnk は、Tab で引数入力のモードに入らない' 'B_lnk'
  # 入力欄は、ウィンドウの内側にあり、入力できる幅（100 画素以上）が残る（全体レビュー UIR-03）。
  $inside = ($longSpan[0] -ge $longSpan[2]) -and ($longSpan[1] -le $longSpan[3]) -and (($longSpan[1] - $longSpan[0]) -ge 100)
  Test-Check 'AR-LONG-LABEL' "$req/6.1" '名前が 100 文字を超える対象で Tab を押しても、入力欄は、ウィンドウの内側に、100 画素以上の幅で残る' '入力欄の左右がウィンドウの内側で、幅 100 以上' ($longSpan -join ',') $inside
  Add-ReasonCheck 'AR-REASON-A-txt' "$req/6.4" '既定: .txt に Tab を押すと、引数を渡せない理由の行が出る（ウィンドウが高くなる）' 'A_txt'
  Add-ReasonCheck 'AR-REASON-A-md' "$req/6.4" '既定: .md に Tab を押すと、理由の行が出る' 'A_md'
  Add-ReasonCheck 'AR-REASON-B-exe' "$req/6.14" 'args_input = false: .exe に Tab を押すと、理由の行が出る' 'B_exe'
  Add-ReasonCheck 'AR-REASON-B-lnk' "$req/6.14" 'args_input = false: .lnk に Tab を押すと、理由の行が出る' 'B_lnk'
  Add-EnterCheck 'AR-B-txt' "$req/6.9" '設定: .txt は、外部アプリケーションで、引数入力のモードに入る' 'B_txt'
  Add-EnterCheck 'AR-B-md' "$req/6.9" '設定: .md は、open で、引数入力のモードに入る' 'B_md'
  Add-EnterCheck 'AR-B-bat' "$req/6.9" '既定のまま: .bat は、設定の上書きの後も、引数入力のモードに入る' 'B_bat'

  $want1 = @('-R', $argPath, 'a b')
  $want2 = @('x', 'y', $argPath)
  $got1 = @(if ($runs.Count -ge 1) { @($runs[0]) } else { @() })
  $got2 = @(if ($runs.Count -ge 2) { @($runs[1]) } else { @() })
  Test-Check 'AR-RUN-1' "$req/6.11" '入力 -R "a b" で、{1} は引用符なし、{2:quote} は 1 つの引数として、echoargs に渡る' ($want1 -join ' | ') ($got1 -join ' | ') (($got1 -join "`n") -ceq ($want1 -join "`n"))
  Test-Check 'AR-RUN-2' "$req/6.16" '入力 "x y" で、{1} は引用符なしで差し込まれ、プログラムが x と y に分け、{2:quote} は省かれる' ($want2 -join ' | ') ($got2 -join ' | ') (($got2 -join "`n") -ceq ($want2 -join "`n"))
  if ($modOk) {
    $wantPick = @('second', $argPath, 'q')
    $wantEsc = @('r', $argPath)
    $gotPick = @(if ($runsD.Count -ge 1) { @($runsD[0]) } else { @() })
    $gotEsc = @(if ($runsD.Count -ge 2) { @($runsD[1]) } else { @() })
    $wantKeep = @('second', 'k')
    $gotKeep = @(if ($runsD.Count -ge 3) { @($runsD[2]) } else { @() })
    $keepActual = @(if ($gotKeep.Count -ge 3) { @($gotKeep[0], $gotKeep[2]) } else { @($gotKeep) })
    Test-Check 'AR-METHOD-KEEP' "$req/6.20" '2 つ目の方法を選んだ後、別の対象へ Tab で移っても、2 つ目の方法で実行する（第 1 引数が second、第 3 引数が入力 k）' ($wantKeep -join ' | ') ($keepActual -join ' | ') (($keepActual -join "`n") -ceq ($wantKeep -join "`n"))
    $gotReload = @(if ($runsD.Count -ge 4) { @($runsD[3]) } else { @() })
    Test-Check 'AR-METHOD-RELOAD' "$req/6.22" '2 つ目の方法を選んだ後、設定を再読み込みすると、先頭の方法に戻る' ('z | ...\furler_arg_txt.txt') ($gotReload -join ' | ') (($gotReload.Count -eq 2) -and ($gotReload[0] -ceq 'z') -and ($gotReload[1] -ceq $argPath))
    $gotClick = @(if ($runsD.Count -ge 5) { @($runsD[4]) } else { @() })
    Test-Check 'AR-METHOD-CLICK' 'ui/3.16' 'External Launcher モードで一覧をクリックしても、選択は変わらず、確定した方法は先頭のまま' ('c | ...\furler_arg_txt.txt') ($gotClick -join ' | ') (($gotClick.Count -eq 2) -and ($gotClick[0] -ceq 'c') -and ($gotClick[1] -ceq $argPath))
    Add-ImageCheck 'AR-METHOD-LABEL' 'ui/3.17' 'Ctrl+Tab で、入力ボックスのラベルが、Args[...] から External Launcher: に替わる' 'diff_input' 'D_list0' 'D_list1' 'diff'
    Add-ImageCheck 'AR-METHOD-ONE' "$req/6.17" '方法が 1 つの対象でも、Ctrl+Tab で External Launcher モードに入る（候補の一覧が、方法の一覧に替わる）' 'diff_list' 'D_noop0' 'D_noop1' 'diff'
    Add-ImageCheck 'AR-METHOD-LIST' "$req/6.17" 'Ctrl+Tab で、候補の一覧が、方法の一覧に替わる' 'diff_list' 'D_list0' 'D_list1' 'diff'
    Test-Check 'AR-METHOD-PICK' "$req/6.18 $req/6.20" '方法の一覧で 2 つ目を確定すると、確定では実行せず、その後の実行が 2 つ目の方法になる' ($wantPick -join ' | ') ($gotPick -join ' | ') (($gotPick -join "`n") -ceq ($wantPick -join "`n"))
    Test-Check 'AR-METHOD-ESC' "$req/6.19 $req/6.20" '方法の一覧を Esc で取り消すと、方法は変わらず、引数入力のモードのまま、先頭の方法で実行する' ($wantEsc -join ' | ') ($gotEsc -join ' | ') (($gotEsc -join "`n") -ceq ($wantEsc -join "`n"))
    $argPath2 = $argPath
    $gotNRun = @(if ($runsD.Count -ge 6) { @($runsD[5]) } else { @() })
    Test-Check 'AR-METHOD-NRUN' "$req/6.18" '通常の一覧から Ctrl+Tab、2 つ目を選んで Enter で、2 つ目の方法が、引数なしで、すぐ実行される' ('second | ...\furler_arg_txt.txt') ($gotNRun -join ' | ') (($gotNRun.Count -eq 2) -and ($gotNRun[0] -ceq 'second') -and ($gotNRun[1] -ceq $argPath2))
    $gotNEsc = @(if ($runsD.Count -ge 7) { @($runsD[6]) } else { @() })
    Test-Check 'AR-METHOD-NESC' "$req/6.19" '通常の一覧から入った External Launcher モードを Esc で出ると、通常の一覧に戻り、Tab で引数入力モードに入って、先頭の方法で実行する' ('e | ...\furler_arg_txt.txt') ($gotNEsc -join ' | ') (($gotNEsc.Count -eq 2) -and ($gotNEsc[0] -ceq 'e') -and ($gotNEsc[1] -ceq $argPath2))
    $gotNTab = @(if ($runsD.Count -ge 8) { @($runsD[7]) } else { @() })
    Test-Check 'AR-METHOD-NTAB' "$req/6.23" 'External Launcher モードで Tab を押して、方法の一覧のまま引数入力モードに入り、↓ で 2 つ目を強調すると、2 つ目の方法で、入力 w が引数になる' ('second | ...\furler_arg_txt.txt | w') ($gotNTab -join ' | ') (($gotNTab.Count -eq 3) -and ($gotNTab[0] -ceq 'second') -and ($gotNTab[1] -ceq $argPath2) -and ($gotNTab[2] -ceq 'w'))
    $gotNTEsc = @(if ($runsD.Count -ge 9) { @($runsD[8]) } else { @() })
    Test-Check 'AR-METHOD-NTESC' "$req/6.24" '方法の一覧を表示したまま引数入力モードで Esc を押すと、一番最初の通常の一覧に戻り、Tab で引数入力モードに入って、先頭の方法で実行する' ('v | ...\furler_arg_txt.txt') ($gotNTEsc -join ' | ') (($gotNTEsc.Count -eq 2) -and ($gotNTEsc[0] -ceq 'v') -and ($gotNTEsc[1] -ceq $argPath2))
    $gotNTog = @(if ($runsD.Count -ge 10) { @($runsD[9]) } else { @() })
    Test-Check 'AR-METHOD-NTOG' "$req/6.19" 'External Launcher モードで、もう一度 Ctrl+Tab を押すと、一番最初の通常の一覧に戻り、Tab で引数入力モードに入って、先頭の方法で実行する' ('u | ...\furler_arg_txt.txt') ($gotNTog -join ' | ') (($gotNTog.Count -eq 2) -and ($gotNTog[0] -ceq 'u') -and ($gotNTog[1] -ceq $argPath2))
    $mixPath = Join-Path (Join-Path (Get-GuiUiRoot) 'args') 'furler_arg_mix.log'
    # 1 要素の配列は、if の出力で文字列に展開される（厳格モードで .Count が失敗する）。 @() で包む。
    $gotMix = @(if ($runsD.Count -ge 11) { @($runsD[10]) } else { @() })
    Test-Check 'AR-MIX-ORDER' "$req/6.25" 'open と EchoArgs を混ぜた一覧で、2 番目（EchoArgs）を選ぶと、引数なしで EchoArgs が実行される（一覧の順が external_name の順）' $mixPath ($gotMix -join ' | ') (($gotMix.Count -eq 1) -and ($gotMix[0] -ceq $mixPath))
    Test-Check 'AR-RESERVED-WARN' "$req/3.15" '予約名（open）の [[external]] は、再読み込みで、警告 external.name_reserved が 1 件出る' '1 件' "$reservedWarn 件" ($reservedWarn -eq 1)
    $keepRuns = @(Get-EchoRuns $echoOut)
    $keepGot = @(if ($keepRuns.Count -ge 1) { @($keepRuns[0]) } else { @() })
    Test-Check 'AR-RESERVED-KEEP' "$req/6.25" '予約名の定義を無視した後も、混在した一覧は変わらず、2 番目の EchoArgs が実行される' $mixPath ($keepGot -join ' | ') (($keepGot.Count -eq 1) -and ($keepGot[0] -ceq $mixPath))
    # 1 件目は、上の予約名の確認（AR-RESERVED-KEEP）の起動。 2 件目が、既定の方法の確認の起動。
    $gotDefault = @(if ($defaultRuns.Count -ge 2) { @($defaultRuns[1]) } else { @() })
    Test-Check 'AR-DEFAULT-BUILTIN' "$req/6.12" '外部アプリケーションが先頭で、open が 2 番目の一覧でも、Tab で入った引数入力モードの Enter は、既定の open で実行する（対象が、入力した引数 dflt だけで起動する。 EchoArgs なら、dflt とパスの 2 つ）' 'dflt' ($gotDefault -join ' | ') (($defaultRuns.Count -eq 2) -and ($gotDefault.Count -eq 1) -and ($gotDefault[0] -ceq 'dflt'))
    Test-Check 'AR-METHOD-NORUN' "$req/6.18 $req/6.19" '確定、取り消し、クリック、方法が 1 つの対象での Ctrl+Tab では、起動しない（起動は、実行した 11 回だけ）' '11' "$($runsD.Count)" ($runsD.Count -eq 11)
  } else {
    foreach ($id in 'AR-METHOD-LIST', 'AR-METHOD-LABEL', 'AR-METHOD-PICK', 'AR-METHOD-ESC', 'AR-METHOD-KEEP', 'AR-METHOD-RELOAD', 'AR-METHOD-CLICK', 'AR-METHOD-ONE', 'AR-METHOD-NRUN', 'AR-METHOD-NESC', 'AR-METHOD-NTAB', 'AR-METHOD-NTESC', 'AR-METHOD-NTOG', 'AR-MIX-ORDER', 'AR-RESERVED-WARN', 'AR-RESERVED-KEEP', 'AR-DEFAULT-BUILTIN', 'AR-METHOD-NORUN') {
      Add-Check $id "$req/6.17" '方法の選択（Ctrl+Tab）' 'Ctrl の送信が効く環境で確かめる' 'Ctrl の送信が効かず、確かめていない' 'MANUAL'
    }
  }
  Copy-Item -LiteralPath $echoOut -Destination (Join-Path $script:Out 'echoargs_out.txt') -ErrorAction SilentlyContinue
} finally {
  Complete-UiVerify -Summary @("scan_ms: $ScanMs")
}
