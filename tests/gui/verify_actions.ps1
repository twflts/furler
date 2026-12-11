<#
.SYNOPSIS
  実行（actions の要件 1、2、3.7、3.10、4、5.2、6）、候補のクリック（ui 3.11、3.13）、引数入力の対象の切り替え
  （keybindings-modes 3.8）、履歴の消去の確認（history-ranking 4.1、4.2、ui 5.5）の実機の確認を、自動で行う。
  手順と期待は tests\gui\README.md の「実行」。 判定は scripts\check_gui_evidence.py が行う。

.DESCRIPTION
  試験データ（%TEMP%\furler-v2\x）に、echoargs.exe の複製とショートカットを作り、Furler で実行して、echoargs が書いた
  引数、作業ディレクトリ、実行ファイル名で判定する。 起動するのは、echoargs.exe の複製だけである。
  Enter を送る前に、対象（複数選択を含む）が試験用のフォルダーの中にあることを、クリップボード（copy_path）で確かめる。
  確かめられないときは、Enter を送らずに中止する。 試験データは、終わりに消す。
  事前: build\build_run.ps1 -Step Release,TestTools で、furler.exe と echoargs.exe を作る。

  実行中、クリップボードの内容が上書きされる。 Windows の設定は変えない。 Furler の設定、インデックスの保存、履歴は、
  退避して、終わりに戻す。 実行の前に、通知領域のアイコンから Furler を終了する。
  実行中（約 3 分）は、マウスとキーボードに触れない。 コンソールのウィンドウが、短く表示される。
  結果は dist\verify\actions\<日時>[_<Label>]\ に出る。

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
Add-Type -Namespace FurlerTest -Name Dialog -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
'@

$Base = Join-Path (Join-Path $env:TEMP 'furler-v2') 'x'
$Items = Join-Path $Base 'items'
$Tool = Join-Path $Base 'tool'
# Furler が返すパスは、短い名前（8.3）を展開した形になることがあるため、試験用のフォルダーは、末尾の部分で比べる。
$ItemsTail = '\furler-v2\x\items'
$Echo = Join-Path $ProjectDir 'dist\bin\test\echoargs.exe'
$VkEnter = 0x0D
$VkTab = 0x09
$VkF4 = 0x73
$VkInsert = 0x2D
# 外部アプリケーションに、そのまま渡ることを確かめるファイル名（引用符と、cmd.exe の特殊文字を含む）。
$SpecialNames = @(
  'furler_s & amp.txt', 'furler_s ^ caret.txt', 'furler_s %PATH% pct.txt', 'furler_s !bang.txt',
  'furler_s  two  spaces.txt', "furler_s (paren) 'q'.txt"
)

# 履歴の消去の確認（MessageBoxW。 クラス #32770、タイトル Furler）。
function Get-ConfirmDialog { return [FurlerTest.Dialog]::FindWindowW('#32770', 'Furler') }

# 保存した履歴の内容（Base64）。 ファイルがなければ空文字列。
function Read-History {
  $path = Join-Path $script:LocalDir 'history.bin'
  if (-not (Test-Path -LiteralPath $path)) { return '' }
  return Invoke-WithRetry { [Convert]::ToBase64String([System.IO.File]::ReadAllBytes($path)) }
}

# 消去の操作（Ctrl+Shift+Delete）で確認を開き、Answer（6 は「はい」、7 は「いいえ」）を選ぶ。 確認が出たら $true。
# キーを送らず、WM_COMMAND（0x0111）でボタンを指定する（確認が出ていないときに Enter を送ると、候補を実行するため）。
function Invoke-ClearHistory([int]$Answer) {
  Send-Chord 0x2E @($VK.Ctrl, $VK.Shift)
  if (-not (Wait-Until { (Get-ConfirmDialog) -ne [IntPtr]::Zero } 5000)) { return $false }
  Start-Sleep -Milliseconds 300
  [void][FurlerUi]::PostMessageW((Get-ConfirmDialog), 0x0111, [IntPtr]$Answer, [IntPtr]::Zero)
  [void](Wait-Until { (Get-ConfirmDialog) -eq [IntPtr]::Zero } 5000)
  Start-Sleep -Milliseconds 1500
  return $true
}

function New-RunData {
  if (Test-Path -LiteralPath $Base) { Remove-Item -LiteralPath $Base -Recurse -Force }
  New-Item -ItemType Directory -Force -Path $Items, $Tool | Out-Null
  foreach ($n in 'one', 'm1', 'm2', 'gone', 'p_gone', 'p_ok') {
    Copy-Item -LiteralPath $Echo -Destination (Join-Path $Items "furler_x_$n.exe")
  }
  foreach ($n in 'tool', 'linked') { Copy-Item -LiteralPath $Echo -Destination (Join-Path $Tool "furler_x_$n.exe") }
  foreach ($n in 'data1', 'data2') { Set-Content -LiteralPath (Join-Path $Items "furler_x_$n.txt") -Value 'x' }
  foreach ($n in $SpecialNames) { Set-Content -LiteralPath (Join-Path $Items $n) -Value 'x' }
  $lnk = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $Items 'furler_x_link.lnk'))
  $lnk.TargetPath = Join-Path $Tool 'furler_x_linked.exe'
  $lnk.Save()
}

# echoargs の起動の記録（実行ファイル名と作業ディレクトリ）。 起動の順。
function Get-Runs {
  $path = "$($env:ECHOARGS_OUT).cwd"
  if (-not (Test-Path -LiteralPath $path)) { return @() }
  $lines = [System.IO.File]::ReadAllText($path, [System.Text.Encoding]::UTF8) -split '\r?\n'
  return @($lines | Where-Object { $_ -ne '' } | ForEach-Object { $p = $_ -split "`t", 2; New-Object PSObject -Property @{ Exe = $p[0]; Cwd = $p[1] } })
}

# echoargs が受け取った引数（起動ごとの配列）。
function Get-ArgRuns {
  if (-not (Test-Path -LiteralPath $env:ECHOARGS_OUT)) { return @() }
  $text = [System.IO.File]::ReadAllText($env:ECHOARGS_OUT, [System.Text.Encoding]::UTF8)
  $out = New-Object System.Collections.ArrayList
  foreach ($line in ($text -split '\r?\n')) {
    if ($line -match '^--- argc=\d+$') { [void]$out.Add((New-Object System.Collections.Generic.List[string])) }
    elseif (($line -ne '') -and ($out.Count -gt 0)) { $out[$out.Count - 1].Add($line) }
  }
  return $out.ToArray()
}

function Get-LastArgs {
  $all = @(Get-ArgRuns)
  if ($all.Count -eq 0) { return '(なし)' }
  return ($all[$all.Count - 1].ToArray() -join ' | ')
}

# 起動の記録が、操作の前（Before 件）より Count 件増えるまで待ち、増えた分を返す。
function Wait-NewRuns([int]$Before, [int]$Count) {
  if ($Count -gt 0) { [void](Wait-Until { @(Get-Runs).Count -ge ($Before + $Count) } 8000) }
  Start-Sleep -Milliseconds ($SettleMs + 500)
  return @(@(Get-Runs) | Select-Object -Skip $Before)
}

function Get-ExeNames($Runs) { return (@($Runs | ForEach-Object { $_.Exe } | Sort-Object) -join ' ') }
# 現在の候補と、その次の候補を、選択状態にする。
function Select-TwoItems {
  Send-Key $VkInsert
  Send-Key $VK.Down
  Send-Key $VkInsert
  Start-Sleep -Milliseconds $SettleMs
}

# 対象のパス（copy_path の結果。 複数選択は、1 行に 1 件）。
function Get-TargetPaths { return @((Get-SelectedPathViaClipboard) -split '\r?\n' | Where-Object { $_ -ne '' }) }

# 実行の前の安全の確認。 Furler が前面にあり、対象が Count 件で、すべて試験用のフォルダーの中にあること。
function Assert-SafeTargets([int]$Count) {
  $paths = @(Get-TargetPaths)
  $inside = @($paths | Where-Object { (Split-Path -Parent $_).EndsWith($ItemsTail, [System.StringComparison]::OrdinalIgnoreCase) })
  if (-not (Test-FurlerFront) -or ($paths.Count -ne $Count) -or ($inside.Count -ne $Count)) {
    throw "実行の前の確認に失敗した（Enter を送らない）。 期待 $Count 件。 対象 $($paths.Count) 件: $($paths -join ' / ')。 前面: $(Test-FurlerFront)。 入力欄: $(Get-Query)"
  }
}

# 入力欄の文字が、送ろうとした内容と同じで、Furler が前面にあるときだけ、Enter を送る（実行モードと引数入力モード）。
function Send-EnterForText([string]$Expected) {
  $actual = Get-Query
  if (-not (Test-FurlerFront) -or ($actual -cne $Expected)) {
    throw "入力欄が想定と違うため、Enter を送らない。 入力欄: $actual"
  }
  [FurlerUi]::Press([uint16]$VkEnter, [uint16]0)
}

function Send-Enter { [FurlerUi]::Press([uint16]$VkEnter, [uint16]0) }

function Test-Names([string]$Id, [string]$Req, [string]$What, $Runs, [string]$Want) {
  $got = Get-ExeNames $Runs
  Test-Check $Id $Req $What $Want "起動: '$got'" ($got -ceq $Want)
}

function Test-Cwd([string]$Id, [string]$Req, [string]$What, $Runs, [string]$Tail) {
  $cwds = @($Runs | ForEach-Object { $_.Cwd })
  $bad = @($cwds | Where-Object { -not ([string]$_).TrimEnd('\').EndsWith($Tail, [System.StringComparison]::OrdinalIgnoreCase) })
  Test-Check $Id $Req $What "作業ディレクトリが $Tail" "作業ディレクトリ: $($cwds -join ' / ')" (($cwds.Count -gt 0) -and ($bad.Count -eq 0))
}

function Get-WindowHeight {
  $r = Get-FurlerRect
  return $r.Bottom - $r.Top
}

# 入力欄の下に表示の行が増えると、ウィンドウが高くなる（画像の大きさが変わるため、画像の比較では判定できない）。
function Test-Taller([string]$Id, [string]$Req, [string]$What, [int]$Before) {
  $after = Get-WindowHeight
  Test-Check $Id $Req $What "ウィンドウが $Before 画素より高い" "$after 画素" ($after -gt $Before)
}

function Test-Visible([string]$Id, [string]$Req, [string]$What, [bool]$Want) {
  $got = Test-FurlerVisible
  Test-Check $Id $Req $What $(if ($Want) { '表示' } else { '非表示' }) $(if ($got) { '表示' } else { '非表示' }) ($got -eq $Want)
}

if (-not (Test-Path -LiteralPath $Echo)) { throw "echoargs.exe がない: $Echo（build\build_run.ps1 -Step TestTools で作る）" }
Initialize-UiVerify -ProjectDir $ProjectDir -Area 'actions' -Label $Label -SettleMs $SettleMs -LocalPatterns @('idx_*.snap', 'history.bin')
New-RunData
$env:ECHOARGS_OUT = Join-Path $script:Out 'echoargs.txt'
try {
  Save-Step 'start'
  Restart-Furler 'config_run.toml' $ScanMs
  $modOk = Find-ModifierMethod
  Test-Check 'AX-P0' 'actions' '前提: 修飾キーの送信が効く（Ctrl+A でカーソルが先頭へ動く）' '選択 0,0' "方法 $script:ModMethod" $modOk
  if (-not $modOk) { throw 'Ctrl の送信が効かないため、対象を確かめられない' }
  $missing = Get-IdCount $script:CaseLogStart 'external.exe_not_found'
  Test-Check 'AX-EXT-WARN' 'actions/3.10' '実行ファイルがない外部アプリケーションは、起動時に警告する' '1 件' "$missing 件" ($missing -eq 1)

  Save-Step 'empty'
  Start-Query 'zz'
  Hide-Furler
  Hide-Furler
  Show-Furler
  $q = Get-Query
  Test-Check 'AX-EMPTY' 'ui/1.2' 'ウィンドウを表示するとき、入力欄を空にする' '空' "'$q'" ($q -eq '')

  Save-Step 'one'
  Start-Query 'furler_x_one'
  Assert-SafeTargets 1
  $paths = @(Get-TargetPaths)
  Test-Check 'AX-COPY-ONE' 'actions/6.7' 'パスの取得で、対象のフルパスがクリップボードに入る' '...\items\furler_x_one.exe' "$($paths -join ' / ')" (($paths.Count -eq 1) -and $paths[0].EndsWith("$ItemsTail\furler_x_one.exe", [System.StringComparison]::OrdinalIgnoreCase))
  $n = @(Get-Runs).Count
  Send-Enter
  $runs = @(Wait-NewRuns $n 1)
  if (-not (Test-Path -LiteralPath "$($env:ECHOARGS_OUT).cwd")) {
    throw 'echoargs が作業ディレクトリを記録していない。 build\build_run.ps1 -Step TestTools で、作り直す'
  }
  Test-Names 'AX-ONE' 'actions/1.1 actions/2.2' '1 件を実行すると、その実行ファイルだけが起動する' $runs 'furler_x_one.exe'
  Test-Cwd 'AX-ONE-CWD' 'actions/2.4' '作業ディレクトリは、対象の親ディレクトリ' $runs $ItemsTail
  Test-Visible 'AX-ONE-CLOSE' 'ui/1.7' '実行に成功したら、ウィンドウを閉じる' $false

  Save-Step 'click'
  # 候補のクリックと、ダブルクリック（ui/3.11、3.13）。 行の位置は、入力欄の下から少しずつ下げてクリックし、2 番目の候補が
  # 現在の候補になる位置を探して決める。 ダブルクリックで起動するのは、試験用のフォルダーの echoargs の複製だけ（実行の前に確かめる）。
  Start-Query 'furler_x_m'
  $er = New-Object FurlerUi+RECT
  [void][FurlerUi]::GetWindowRect((Get-EditWindow), [ref]$er)
  $step = [Math]::Max(2, [int](4 * [FurlerUi]::GetDpiForWindow((Get-FurlerWindow)) / 96))
  $cx = [int](($er.Left + $er.Right) / 2)
  $second = ''
  $clickY = 0
  # クリックの前の現在の候補。 すでに 2 番目の候補なら、クリックの効果を確かめられない。
  $first = Get-SelectedPathViaClipboard
  # 探す範囲は、入力欄の下の数行に限る（下まで続けると、状態の行の警告をクリックして、ログを開き得るため）。
  for ($y = $er.Bottom + 3 * $step; ($y -lt ($er.Bottom + 24 * $step)) -and ($second -eq ''); $y += $step) {
    [FurlerUi]::Click($cx, $y)
    Start-Sleep -Milliseconds 150
    $p = Get-SelectedPathViaClipboard
    if ($p -like '*\furler_x_m2.exe') { $second = $p; $clickY = $y }
  }
  Test-Check 'AX-CLICK' 'ui/3.11' '2 番目の候補をクリックすると、その候補が現在の候補になる' '...\items\furler_x_m2.exe（クリックの前は別の候補）' "クリックの前 '$first'、後 '$second'" (($second -ne '') -and ($first -notlike '*\furler_x_m2.exe'))
  if ($second -ne '') {
    Send-Text 'q'
    $q = Get-Query
    Test-Check 'AX-CLICK-FOCUS' 'ui/3.13' 'クリックした後も、続けて入力欄に入力できる' 'furler_x_mq' "'$q'" ($q -ceq 'furler_x_mq')
    Send-Key $VK.Back
    Start-Sleep -Milliseconds $SettleMs
    [FurlerUi]::Click($cx, $clickY)
    Start-Sleep -Milliseconds 300
    Assert-SafeTargets 1
    # 直前の 1 回のクリックと、ダブルクリックとして結び付かないように、待つ。
    Start-Sleep -Milliseconds 1200
    $n = @(Get-Runs).Count
    [FurlerUi]::Click($cx, $clickY)
    [FurlerUi]::Click($cx, $clickY)
    $runs = @(Wait-NewRuns $n 1)
    Test-Names 'AX-DBLCLICK' 'ui/3.11' '候補をダブルクリックすると、その候補を実行する' $runs 'furler_x_m2.exe'
  } else {
    Add-Check 'AX-CLICK-FOCUS' 'ui/3.13' 'クリックした後も、続けて入力欄に入力できる' 'furler_x_mq' 'クリックで候補を選べず、確かめていない' 'MANUAL'
    Add-Check 'AX-DBLCLICK' 'ui/3.11' '候補をダブルクリックすると、その候補を実行する' 'furler_x_m2.exe を起動' '同上' 'MANUAL'
  }

  Save-Step 'lnk'
  Start-Query 'furler_x_link'
  Assert-SafeTargets 1
  $n = @(Get-Runs).Count
  Send-Enter
  $runs = @(Wait-NewRuns $n 1)
  Test-Names 'AX-LNK' 'actions/2.1' 'ショートカットは、関連付けで開き、リンク先が起動する' $runs 'furler_x_linked.exe'

  Save-Step 'multi'
  Start-Query 'furler_x_m'
  Select-TwoItems
  Assert-SafeTargets 2
  $paths = @(Get-TargetPaths)
  $names = (@($paths | ForEach-Object { Split-Path -Leaf $_ } | Sort-Object) -join ' ')
  Test-Check 'AX-COPY-MULTI' 'actions/6.7' '複数選択のパスの取得は、1 件ごとに改行で区切る' 'furler_x_m1.exe furler_x_m2.exe（2 行）' "$names（$($paths.Count) 行）" (($paths.Count -eq 2) -and ($names -ceq 'furler_x_m1.exe furler_x_m2.exe'))
  $n = @(Get-Runs).Count
  Send-Enter
  $runs = @(Wait-NewRuns $n 2)
  Test-Names 'AX-MULTI' 'actions/1.2 actions/2.5' '複数選択の実行で、選択した対象がそれぞれ起動する' $runs 'furler_x_m1.exe furler_x_m2.exe'
  Test-Cwd 'AX-MULTI-CWD' 'actions/2.4' '複数の対象でも、作業ディレクトリは親ディレクトリ' $runs $ItemsTail

  Save-Step 'gone'
  Start-Query 'furler_x_gone'
  Assert-SafeTargets 1
  $height = Get-WindowHeight
  $n = @(Get-Runs).Count
  $before = Get-LogLength
  Remove-Item -LiteralPath (Join-Path $Items 'furler_x_gone.exe') -Force
  Send-Enter
  $runs = @(Wait-NewRuns $n 0)
  Save-Shot 'gone1' 'furler'
  $count = Get-IdCount $before 'launch.not_found'
  Test-Check 'AX-GONE' 'actions/5.2' '存在しない対象は、実行せず、記録する' '起動 0 件、launch.not_found 1 件' "起動 $($runs.Count) 件、launch.not_found $count 件" (($runs.Count -eq 0) -and ($count -eq 1))
  Test-Taller 'AX-GONE-MSG' 'actions/5.2' '存在しないことの表示の行が出る（文言は gone1.png）' $height
  Test-Visible 'AX-GONE-OPEN' 'ui/1.8' '実行に失敗したら、ウィンドウを閉じない' $true

  Save-Step 'partial'
  Start-Query 'furler_x_p_'
  Select-TwoItems
  Assert-SafeTargets 2
  $n = @(Get-Runs).Count
  $before = Get-LogLength
  Remove-Item -LiteralPath (Join-Path $Items 'furler_x_p_gone.exe') -Force
  Send-Enter
  $runs = @(Wait-NewRuns $n 1)
  Save-Shot 'partial' 'furler'
  $count = Get-IdCount $before 'launch.not_found'
  Test-Names 'AX-PART-RUN' 'actions/2.7' '一部が失敗しても、残りの対象を実行する' $runs 'furler_x_p_ok.exe'
  Test-Check 'AX-PART-LOG' 'actions/2.7' '失敗を記録する' 'launch.not_found 1 件' "$count 件" ($count -eq 1)
  Test-Visible 'AX-PART-OPEN' 'ui/1.8' '一部が失敗したら、ウィンドウを閉じない' $true

  Save-Step 'external'
  Start-Query 'furler_x_data'
  Select-TwoItems
  Assert-SafeTargets 2
  $n = @(Get-Runs).Count
  Send-Chord 0x31 @($VK.Ctrl)
  $runs = @(Wait-NewRuns $n 1)
  Test-Names 'AX-EXT-RUN' 'actions/1.2' '外部アプリケーションに、選択した対象を渡して起動する' $runs 'furler_x_tool.exe'
  $all = @(Get-ArgRuns)
  $got = if ($all.Count -gt 0) { (@($all[$all.Count - 1].ToArray() | ForEach-Object { Split-Path -Leaf $_ } | Sort-Object) -join ' ') } else { '' }
  Test-Check 'AX-EXT-ARGS' 'actions/1.2' '外部アプリケーションが、2 件のパスを受け取る' 'furler_x_data1.txt furler_x_data2.txt' $got ($got -ceq 'furler_x_data1.txt furler_x_data2.txt')
  Test-Cwd 'AX-EXT-CWD' 'actions/3.7' '作業ディレクトリが未指定なら、最初の対象の親ディレクトリ' $runs $ItemsTail

  Save-Step 'external-special'
  Start-Query 'furler_s'
  foreach ($i in 1..$SpecialNames.Count) {
    Send-Key $VkInsert
    Send-Key $VK.Down
  }
  Start-Sleep -Milliseconds $SettleMs
  Assert-SafeTargets $SpecialNames.Count
  $n = @(Get-Runs).Count
  Send-Chord 0x31 @($VK.Ctrl)
  $runs = @(Wait-NewRuns $n 1)
  $all = @(Get-ArgRuns)
  $got = if (($runs.Count -eq 1) -and ($all.Count -gt 0)) { (@($all[$all.Count - 1].ToArray() | ForEach-Object { Split-Path -Leaf $_ } | Sort-Object) -join ' | ') } else { '' }
  $want = (@($SpecialNames | Sort-Object) -join ' | ')
  Test-Check 'AX-SPECIAL' 'actions/3.2 actions/3.5' '特殊な文字を含むファイル名が、1 件ずつ 1 つの引数で渡る' $want $got ($got -ceq $want)

  Save-Step 'external-missing'
  Start-Query 'furler_x_data1'
  $height = Get-WindowHeight
  $n = @(Get-Runs).Count
  Send-Chord 0x32 @($VK.Ctrl)
  $runs = @(Wait-NewRuns $n 0)
  Save-Shot 'miss1' 'furler'
  Test-Check 'AX-EXT-MISSING' 'actions/3.10' '実行ファイルがない外部アプリケーションは、実行しない' '起動 0 件' "起動 $($runs.Count) 件" ($runs.Count -eq 0)
  Test-Taller 'AX-EXT-MISSING-MSG' 'actions/3.10' '理由の表示の行が出る（文言は miss1.png）' $height

  Save-Step 'runmode'
  Start-Query ''
  Send-Key $VkF4
  Start-Sleep -Milliseconds $SettleMs
  $command = '"' + (Join-Path $Tool 'furler_x_linked.exe') + '" alpha beta'
  Send-Text $command
  $n = @(Get-Runs).Count
  Send-EnterForText $command
  $runs = @(Wait-NewRuns $n 1)
  Test-Names 'AX-RUN' 'actions/4.1' '実行モードで、入力した文字列を実行する' $runs 'furler_x_linked.exe'
  $got = Get-LastArgs
  Test-Check 'AX-RUN-ARGS' 'actions/4.1' '実行モードの引数が渡る' 'alpha | beta' $got ($got -ceq 'alpha | beta')
  Test-Cwd 'AX-RUN-CWD' 'actions/4.5' '実行モードの作業ディレクトリは、ユーザのプロファイル フォルダー' $runs $env:USERPROFILE

  Save-Step 'args'
  Start-Query 'furler_x_one'
  Assert-SafeTargets 1
  Save-Shot 'args0' 'furler'
  Send-Key $VkTab
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'args1' 'furler'
  Add-ImageCheck 'AX-ARGS-ENTER' 'actions/6.1' '引数入力モードに入り、入力欄の表示が変わる' 'diff_input' 'args0' 'args1' 'diff'
  Send-Text 'a1 a2'
  $n = @(Get-Runs).Count
  Send-EnterForText 'a1 a2'
  $runs = @(Wait-NewRuns $n 1)
  Test-Names 'AX-ARGS-RUN' 'actions/6.2' '引数入力モードの Enter で、対象を実行する' $runs 'furler_x_one.exe'
  $got = Get-LastArgs
  Test-Check 'AX-ARGS-VALUE' 'actions/6.2' '入力した文字列が引数になる' 'a1 | a2' $got ($got -ceq 'a1 | a2')
  Test-Cwd 'AX-ARGS-CWD' 'actions/6.2' '作業ディレクトリは、対象の親ディレクトリ' $runs $ItemsTail

  Save-Step 'args-esc'
  Start-Query 'furler_x_one'
  Send-Key $VkTab
  Start-Sleep -Milliseconds $SettleMs
  Send-Text 'zz'
  $n = @(Get-Runs).Count
  Send-Key $VK.Escape
  $runs = @(Wait-NewRuns $n 0)
  $q = Get-Query
  Test-Check 'AX-ARGS-ESC' 'actions/6.5' '引数入力モードの Esc は、実行せず、候補の選択に戻る' '起動 0 件、入力欄 furler_x_one' "起動 $($runs.Count) 件、入力欄 '$q'" (($runs.Count -eq 0) -and ($q -ceq 'furler_x_one') -and (Test-FurlerVisible))
  Hide-Furler

  Save-Step 'args-switch'
  # 引数入力のモードで、同じ候補と、別の候補で、Tab を押す（keybindings-modes/3.8）。 実行はしない。
  Start-Query 'furler_x_m'
  Send-Key $VkTab
  Start-Sleep -Milliseconds $SettleMs
  Send-Text 'aa'
  Send-Key $VkTab
  Start-Sleep -Milliseconds $SettleMs
  $q = Get-Query
  Test-Check 'AX-SWITCH-SAME' 'keybindings-modes/3.8' '引数入力のモードで、同じ候補のまま Tab を押すと、入力を保つ' 'aa' "'$q'" ($q -ceq 'aa')
  Send-Key $VK.Down
  Start-Sleep -Milliseconds $SettleMs
  Send-Key $VkTab
  Start-Sleep -Milliseconds $SettleMs
  $q = Get-Query
  Test-Check 'AX-SWITCH-OTHER' 'keybindings-modes/3.8' '引数入力のモードで、別の候補へ移って Tab を押すと、入力が空になる' '空' "'$q'" ($q -eq '')
  Hide-Furler
  Hide-Furler

  Save-Step 'history-clear'
  # ここまでの実行で、履歴がある。 履歴の保存のファイルは、終わりに、退避した版に戻る。
  Start-Query 'furler_x_one'
  $h0 = Read-History
  $shown = ($h0 -ne '') -and (Invoke-ClearHistory 7)
  if ($shown) {
    $h1 = Read-History
    Test-Check 'AX-HIST-DIALOG' 'history-ranking/4.1 ui/5.5' '履歴の消去の操作で、確認を表示する' '表示' '表示' $true
    Test-Check 'AX-HIST-NO' 'history-ranking/4.2 ui/5.5' '確認で「いいえ」を選ぶと、履歴を変えない' '同じ内容' $(if ($h1 -ceq $h0) { '同じ内容' } else { '違う内容' }) ($h1 -ceq $h0)
    Start-Query 'furler_x_one'
    $again = Invoke-ClearHistory 6
    $h2 = Read-History
    Test-Check 'AX-HIST-YES' 'history-ranking/4.1 ui/5.5' '確認で「はい」を選ぶと、履歴を消去し、保存先にも反映する' "$($h0.Length) 文字より短い" "$($h2.Length) 文字（確認の表示: $again）" ($again -and ($h2.Length -lt $h0.Length))
  } elseif ($h0 -eq '') {
    foreach ($id in 'AX-HIST-DIALOG', 'AX-HIST-NO', 'AX-HIST-YES') {
      Add-Check $id 'history-ranking/4.1' '履歴の消去の確認' '履歴がある状態で確かめる' '履歴の保存のファイルがなく、確かめていない' 'MANUAL'
    }
  } else {
    Test-Check 'AX-HIST-DIALOG' 'history-ranking/4.1 ui/5.5' '履歴の消去の操作で、確認を表示する' '表示' '出ない' $false
    Add-Check 'AX-HIST-NO' 'history-ranking/4.2' '確認で「いいえ」を選ぶと、履歴を変えない' '同じ内容' '確認が出ず、確かめていない' 'MANUAL'
    Add-Check 'AX-HIST-YES' 'history-ranking/4.1' '確認で「はい」を選ぶと、履歴を消去する' '短くなる' '同上' 'MANUAL'
  }
  Hide-Furler
} catch {
  Save-Abort $_
  throw
} finally {
  Complete-UiVerify -Summary @("scan_ms: $ScanMs")
  Remove-Item Env:\ECHOARGS_OUT -ErrorAction SilentlyContinue
  if (Test-Path -LiteralPath $Base) { Remove-Item -LiteralPath $Base -Recurse -Force -ErrorAction SilentlyContinue }
}
Write-Info '次に、python3 scripts\check_gui_evidence.py で、判定を集計する（出力先は、上の「記録:」の行）。'
