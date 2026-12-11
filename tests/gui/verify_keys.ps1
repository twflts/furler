<#
.SYNOPSIS
  呼び出しキー、既定のキー割り当て、再読み込み、終了、スナップショットの保存の実機の確認を、自動で行う
  （keybindings-modes の要件 1、2.7、2.10、2.13、3.1、4、5.1、index の要件 1.7、6.1、6.8、6.9、ui の要件 1.1、1.6、1.9、2.1、2.4、
  nfr の要件 1.1、1.2、4.1、4.2、4.3）。
  手順と期待は tests\gui\README.md の「呼び出しと既定のキー」。

.DESCRIPTION
  試験データ（%TEMP%\furler-v2\t、ui\kinds）と設定（tests\gui\configs\config_kb_{a,b,c}.toml）で Furler を操作し、
  ウィンドウの表示、候補のパス（copy_path）、入力欄、ログ、スナップショットのファイルで判定する。 Enter は送らない。
  確認の中で、Win+Ctrl+I と Win+Ctrl+Shift+J を送る。 呼び出しキーの登録の失敗は、このスクリプトが同じキーを先に登録して起こす。
  既定の設定ファイルの作成は、設定ファイルを退避してから消して確かめる。 保存先のフォルダー（%APPDATA%\Furler、%LOCALAPPDATA%\Furler）の
  作成は、最後に、フォルダーごと別の名前に変えて確かめ、終わりに元へ戻す（戻せなかったときは、退避した場所を表示する）。

  Windows の設定は変えない。 Furler の設定、インデックスの保存、履歴は、退避して、終わりに戻す。 クリップボードは上書きされる。
  実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 3 分）は、マウスとキーボードに触れない。
  結果は dist\verify\keys\<日時>[_<Label>]\ に出る。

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
Add-Type -Namespace FurlerTest -Name HotKey -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool RegisterHotKey(IntPtr h, int id, uint mods, uint vk);
[DllImport("user32.dll")] public static extern bool UnregisterHotKey(IntPtr h, int id);
'@

$VkLWin = 0x5B
$VkI = 0x49
$VkJ = 0x4A
$Kb = 'keybindings-modes'

# 呼び出しキー（全体のホットキー）を送る。
function Send-HotKey([int]$Key, [int[]]$Mods) {
  [FurlerUi]::PressChord([uint16]$Key, [uint16[]]$Mods, 0, 60)
  Start-Sleep -Milliseconds 700
}

function Test-State([string]$Id, [string]$Req, [string]$What, [bool]$Want) {
  [void](Wait-Until { (Test-FurlerVisible) -eq $Want } 3000)
  $got = Test-FurlerVisible
  Test-Check $Id $Req $What $(if ($Want) { '表示' } else { '非表示' }) $(if ($got) { '表示' } else { '非表示' }) ($got -eq $Want)
}

function Get-CurrentPath { return Get-SelectedPathViaClipboard }

# 他のウィンドウ（このスクリプトの小さいウィンドウ）を、マウスのクリックでアクティブにする。 SetForegroundWindow は、拒否される
# ことがある。 前面になったかを返す。
function Switch-ToOtherWindow {
  Show-Decoy
  $r = New-Object FurlerUi+RECT
  [void][FurlerUi]::GetWindowRect($script:Decoy.Handle, [ref]$r)
  [FurlerUi]::Click([int](($r.Left + $r.Right) / 2), [int](($r.Top + $r.Bottom) / 2))
  return Wait-Until {
    [System.Windows.Forms.Application]::DoEvents()
    [FurlerUi]::GetForegroundWindow() -eq $script:Decoy.Handle
  } 3000
}

# 他のウィンドウに切り替えた後の表示を判定する。 切り替えられなかったときは、判定しない（閉じない項目が、無条件に合格にならないため）。
function Test-AfterSwitch([string]$Id, [string]$What, [bool]$Switched, [bool]$Want) {
  if (-not $Switched) {
    Add-Check $Id 'ui/1.6' $What $(if ($Want) { '表示' } else { '非表示' }) '他のウィンドウを前面にできず、判定していない' 'MANUAL'
    return
  }
  Test-State $Id 'ui/1.6' $What $Want
}

# 操作の後の現在の候補のパスを、Want と比べる。 Same が真なら同じ、偽なら異なること。
function Test-Move([string]$Id, [string]$What, [scriptblock]$Operation, [string]$Base, [bool]$Same) {
  & $Operation
  Start-Sleep -Milliseconds 300
  $path = Get-CurrentPath
  $ok = ($path -ne '') -and (($path -eq $Base) -eq $Same)
  $expect = if ($Same) { "現在の候補が $(Split-Path -Leaf $Base)" } else { "現在の候補が $(Split-Path -Leaf $Base) 以外" }
  Test-Check $Id "$Kb/2.7 $Kb/2.10" $What $expect "現在の候補: '$path'" $ok
  return $path
}

function Test-Caret([string]$Id, [string]$What, [scriptblock]$Operation, [int]$Want) {
  & $Operation
  Start-Sleep -Milliseconds 200
  $s = Get-Selection
  Test-Check $Id "$Kb/2.7" $What "カーソル $Want" "選択 $($s[0]),$($s[1])" (($s[0] -eq $Want) -and ($s[1] -eq $Want))
}

function Get-SnapshotNames {
  return @(Get-ChildItem -LiteralPath $script:LocalDir -Filter 'idx_*.snap' -ErrorAction SilentlyContinue | ForEach-Object { $_.Name })
}

function Remove-Snapshots {
  foreach ($n in @(Get-SnapshotNames)) { Remove-LocalItem $n }
}

function Test-Snapshots([string]$Id, [string]$Req, [string]$What) {
  [void](Wait-Until { @(Get-SnapshotNames).Count -ge 2 } 8000)
  $names = @(Get-SnapshotNames)
  Test-Check $Id $Req $What '2 件（インデックスごと）' "$($names.Count) 件" ($names.Count -eq 2)
}

# 実行ファイル（PE）の機種の値（x86_64 は 0x8664）。 読めなければ 0。
function Get-PeMachine([string]$Path) {
  $fs = [System.IO.File]::OpenRead($Path)
  try {
    $b = New-Object byte[] 4096
    [void]$fs.Read($b, 0, $b.Length)
  } finally {
    $fs.Dispose()
  }
  $pe = [BitConverter]::ToInt32($b, 0x3C)
  if (($pe -lt 0) -or (($pe + 6) -gt $b.Length)) { return 0 }
  return [int][BitConverter]::ToUInt16($b, $pe + 4)
}

function Stop-AllFurler {
  Get-Process -Name 'furler' -ErrorAction SilentlyContinue | Stop-Process
  [void](Wait-Until { -not (Get-Process -Name 'furler' -ErrorAction SilentlyContinue) } 5000)
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'keys' -Label $Label -SettleMs $SettleMs -LocalPatterns @('idx_*.snap', 'history.bin')
try {
  [void](New-Item -ItemType Directory -Force -Path $script:LocalDir)
  $orphan = Join-Path $script:LocalDir 'idx_0000000000000000.snap'
  Set-Content -LiteralPath $orphan -Value 'orphan'
  Restart-Furler 'config_kb_a.toml' $ScanMs
  Test-Check 'KY-ORPHAN' 'index/6.8' '設定にないインデックスのスナップショットは、起動時に削除する' '削除' $(if (Test-Path -LiteralPath $orphan) { '残っている' } else { '削除' }) (-not (Test-Path -LiteralPath $orphan))
  $modOk = Find-ModifierMethod
  Test-Check 'KY-P0' "$Kb/2.3" '前提: 修飾キーの送信が効く（Ctrl+A でカーソルが先頭へ動く）' '選択 0,0' "方法 $script:ModMethod" $modOk
  if (-not $modOk) { throw 'Ctrl の送信が効かない' }

  Save-Step 'env'
  $build = [int](Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').CurrentBuildNumber
  $is64 = [Environment]::Is64BitOperatingSystem
  $machine = Get-PeMachine $script:Exe
  Test-Check 'KY-ENV-OS' 'nfr/1.1' 'Windows 11 以降の 64bit で、x86_64 の実行ファイルが動く（ウィンドウができている）' 'ビルド 22000 以上、64bit、機種 0x8664' ('ビルド {0}、64bit {1}、機種 0x{2:X}' -f $build, $is64, $machine) (($build -ge 22000) -and $is64 -and ($machine -eq 0x8664) -and ((Get-FurlerWindow) -ne [IntPtr]::Zero))
  $elevated = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
  if ($elevated) {
    Add-Check 'KY-ENV-UAC' 'nfr/1.2' '昇格していない状態で起動して、昇格の確認なしにウィンドウができる' '昇格していない PowerShell で、ウィンドウができる' 'この PowerShell は管理者として実行されている。 通常の PowerShell で実行し直す' 'MANUAL'
  } else {
    Test-Check 'KY-ENV-UAC' 'nfr/1.2' '昇格していない状態で起動して、昇格の確認なしにウィンドウができる' '昇格していない PowerShell で、ウィンドウができる' '昇格なし。 ウィンドウができた' ((Get-FurlerWindow) -ne [IntPtr]::Zero)
  }

  Save-Step 'hotkey'
  Hide-Furler
  Hide-Furler
  Send-HotKey $VkI @($VK.Ctrl, $VkLWin)
  Test-State 'KY-HOTKEY-SHOW' "$Kb/1.2 $Kb/1.3 ui/1.1" '既定の呼び出しキー Win+Ctrl+I で、ウィンドウが表示される' $true
  Send-Text 'abc'
  $q = Get-Query
  Test-Check 'KY-HOTKEY-INPUT' 'ui/1.1' '呼び出した直後に、入力欄へ入力できる' 'abc' "'$q'" ($q -ceq 'abc')
  Send-HotKey $VkI @($VK.Ctrl, $VkLWin)
  Test-State 'KY-HOTKEY-HIDE' "$Kb/1.3" '表示中に呼び出しキーを押すと、ウィンドウが閉じる' $false

  Save-Step 'move'
  Start-Query 'furler_v2_item'
  $p0 = Get-CurrentPath
  $p1 = Test-Move 'KY-DOWN' '↓ で次の候補へ' { Send-Key $VK.Down } $p0 $false
  [void](Test-Move 'KY-UP' '↑ で前の候補へ' { Send-Key $VK.Up } $p0 $true)
  [void](Test-Move 'KY-CN' 'Ctrl+N で次の候補へ' { Send-Chord 0x4E @($VK.Ctrl) } $p1 $true)
  [void](Test-Move 'KY-CP' 'Ctrl+P で前の候補へ' { Send-Chord 0x50 @($VK.Ctrl) } $p0 $true)
  [void](Test-Move 'KY-PGDN' 'PageDown で、離れた候補へ' { Send-Key $VK.PageDown } $p1 $false)
  [void](Test-Move 'KY-PGUP' 'PageUp で、先頭の候補へ戻る' { Send-Key $VK.PageUp } $p0 $true)
  Send-Key $VK.Down
  Send-Text '0'
  $q = Get-Query
  Test-Check 'KY-FOCUS' "$Kb/2.13" '候補を移動した後も、続けて入力欄に入力できる' 'furler_v2_item0' "'$q'" ($q -ceq 'furler_v2_item0')

  Save-Step 'caret'
  Start-Query 'abc'
  Test-Caret 'KY-LEFT' '← でカーソルが左へ' { Send-Key $VK.Left } 2
  Test-Caret 'KY-RIGHT' '→ でカーソルが右へ' { Send-Key $VK.Right } 3
  Test-Caret 'KY-CB' 'Ctrl+B でカーソルが左へ' { Send-Chord 0x42 @($VK.Ctrl) } 2
  Test-Caret 'KY-CF' 'Ctrl+F でカーソルが右へ' { Send-Chord 0x46 @($VK.Ctrl) } 3
  Test-Caret 'KY-CA' 'Ctrl+A でカーソルが先頭へ' { Send-Chord 0x41 @($VK.Ctrl) } 0
  Test-Caret 'KY-CE' 'Ctrl+E でカーソルが末尾へ' { Send-Chord 0x45 @($VK.Ctrl) } 3

  Save-Step 'index'
  Start-Query ''
  Send-Chord 0x32 @($VK.Alt)
  Start-Sleep -Milliseconds $SettleMs
  $path = Get-CurrentPath
  Test-Check 'KY-ALT2' "$Kb/2.7" 'Alt+2 で、2 番目のインデックスに切り替わる' '...\ui\kinds\ の候補' "'$path'" ($path -like '*\furler-v2\ui\kinds\*')
  Send-Chord 0x31 @($VK.Alt)
  Start-Sleep -Milliseconds $SettleMs
  $path = Get-CurrentPath
  Test-Check 'KY-ALT1' "$Kb/2.7" 'Alt+1 で、1 番目のインデックスに戻る' '...\t\items\ の候補' "'$path'" ($path -like '*\furler-v2\t\items\*')
  Send-Key $VK.Escape
  Test-State 'KY-ESC' "$Kb/2.7" 'Esc でウィンドウが閉じる' $false

  Save-Step 'second-start'
  Start-Process -FilePath $script:Exe | Out-Null
  Test-State 'KY-SECOND' 'ui/1.9' '起動中に、もう一度起動すると、起動済みのウィンドウが表示される' $true
  Start-Sleep -Milliseconds 1500
  $procs = @(Get-Process -Name 'furler' -ErrorAction SilentlyContinue).Count
  Test-Check 'KY-SECOND-ONE' 'ui/1.9' '後から起動したプロセスは終了する' '1 プロセス' "$procs プロセス" ($procs -eq 1)

  Save-Step 'blur-default'
  Show-Furler
  $switched = Switch-ToOtherWindow
  Start-Sleep -Milliseconds 800
  Test-AfterSwitch 'KY-BLUR-DEFAULT' '他のウィンドウがアクティブになっても、既定では閉じない' $switched $true

  Save-Step 'save-snapshot'
  Remove-Snapshots
  Show-Furler
  Send-Chord 0x53 @($VK.Ctrl)
  Test-Snapshots 'KY-SAVE' 'index/6.9' 'スナップショットの保存の操作で、直ちに保存する'

  Save-Step 'reload'
  Show-Furler
  $r = Get-FurlerRect
  $h1 = $r.Bottom - $r.Top
  Set-Case 'config_kb_b.toml'
  Invoke-Reload -WaitMs $ScanMs
  $r = Get-FurlerRect
  $h2 = $r.Bottom - $r.Top
  Test-Check 'KY-RELOAD' "$Kb/4.1" '再読み込みで、行数の指定が反映される（ウィンドウが低くなる）' "$h1 画素より低い" "$h2 画素" ($h2 -lt $h1)
  Hide-Furler
  Hide-Furler
  Send-HotKey $VkI @($VK.Ctrl, $VkLWin)
  Start-Sleep -Milliseconds 800
  $old = Test-FurlerVisible
  Test-Check 'KY-OLDKEY' "$Kb/4.4" '再読み込みの後、古い呼び出しキーは働かない' '非表示' $(if ($old) { '表示' } else { '非表示' }) (-not $old)
  Hide-Furler
  Send-HotKey $VkJ @($VK.Ctrl, $VK.Shift, $VkLWin)
  Test-State 'KY-NEWKEY' "$Kb/4.4" '再読み込みの後、新しい呼び出しキー（Win+Ctrl+Shift+J）が働く' $true

  Save-Step 'blur-close'
  Set-Case 'config_kb_c.toml'
  Invoke-Reload -WaitMs $ScanMs
  Show-Furler
  $switched = Switch-ToOtherWindow
  Test-AfterSwitch 'KY-BLUR-CLOSE' '閉じる設定では、他のウィンドウがアクティブになると閉じる' $switched $false

  Save-Step 'edit'
  Start-Query 'furler_v2_item_003'
  $path = Get-CurrentPath
  Test-Check 'KY-TYPE-1' 'ui/2.1' '検索語を入力すると、検索が更新される（現在の候補が、その検索語の項目）' 'furler_v2_item_003.txt' "'$path'" ($path -like '*\furler_v2_item_003.txt')
  Reset-Query 'furler_v2_item_007'
  $path = Get-CurrentPath
  Test-Check 'KY-TYPE-2' 'ui/2.1' '検索語を変えると、検索が更新される（現在の候補が、新しい検索語の項目）' 'furler_v2_item_007.txt' "'$path'" ($path -like '*\furler_v2_item_007.txt')
  Invoke-WithRetry { Set-Clipboard -Value 'xyz' }
  Start-Query ''
  Send-Chord 0x56 @($VK.Ctrl)
  Start-Sleep -Milliseconds 300
  $q = Get-Query
  Test-Check 'KY-PASTE' 'ui/2.4' 'Ctrl+V で、クリップボードの文字列が入力欄に入る' 'xyz' "'$q'" ($q -ceq 'xyz')
  Start-Query 'abc'
  Send-Key $VK.Home 1
  $s = Get-Selection
  Test-Check 'KY-SELECT' 'ui/2.4' 'Shift+Home で、入力欄の文字が範囲選択される' '選択 0,3' "選択 $($s[0]),$($s[1])" (($s[0] -eq 0) -and ($s[1] -eq 3))
  Start-Query ''
  Send-Text 'abc'
  $canUndo = Test-EditCanUndo
  Send-Chord 0x5A @($VK.Ctrl)
  Start-Sleep -Milliseconds 300
  $q = Get-Query
  Test-Check 'KY-UNDO' 'ui/2.4' 'Ctrl+Z で、直前の入力が取り消される' "'abc' 以外（取り消せる状態: True）" "'$q'（取り消せる状態: $canUndo）" ($canUndo -and ($q -cne 'abc'))

  Save-Step 'start-state'
  Start-Query ''
  Save-Shot 'start_a' 'furler'
  # 検索モードとインデックスを変える（通常のモードのまま。 実行モードでは、一覧が空になり、変化が見えない）。
  Send-Key $VK.F2
  Send-Chord 0x32 @($VK.Alt)
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'start_b' 'furler'
  Hide-Furler
  Hide-Furler
  Show-Furler
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'start_c' 'furler'
  $path = Get-CurrentPath
  Test-Check 'KY-START-INDEX' "$Kb/3.1" '閉じて開くと、既定のインデックスで始まる（Alt+2 で切り替えた後）' '...\t\items\ の候補' "'$path'" ($path -like '*\furler-v2\t\items\*')
  # 実行モードにして、閉じて開く。
  Send-Key $VK.F4
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'start_d' 'furler'
  Hide-Furler
  Hide-Furler
  Show-Furler
  Start-Sleep -Milliseconds $SettleMs
  Save-Shot 'start_e' 'furler'
  Add-ImageCheck 'KY-START-DIFF' "$Kb/3.1" '前提: 次の検索モードと 2 番目のインデックスにすると、表示が変わる（A と B が違う）' 'diff' 'start_a' 'start_b' 'diff'
  Add-ImageCheck 'KY-START-SAME' "$Kb/3.1" '閉じて開くと、先頭の検索モードと既定のインデックスで始まる（A と C が同じ）' 'same' 'start_a' 'start_c' 'same'
  Add-ImageCheck 'KY-START-RUN-DIFF' "$Kb/3.1" '前提: 実行モードにすると、表示が変わる（A と D が違う）' 'diff' 'start_a' 'start_d' 'diff'
  Add-ImageCheck 'KY-START-RUN-SAME' "$Kb/3.1" '閉じて開くと、通常のモードで始まる（A と E が同じ）' 'same' 'start_a' 'start_e' 'same'

  Save-Step 'quit'
  Set-Case 'config_kb_a.toml'
  Show-Furler
  Invoke-Reload -WaitMs $ScanMs
  Remove-Snapshots
  Show-Furler
  $before = Get-LogLength
  Send-Chord 0x51 @($VK.Ctrl)
  $ended = Wait-Until { -not (Get-Process -Name 'furler' -ErrorAction SilentlyContinue) } 15000
  Test-Check 'KY-QUIT' "$Kb/5.1" '終了の操作で、Furler が終了する' '終了' $(if ($ended) { '終了' } else { '実行中' }) $ended
  Test-Snapshots 'KY-QUIT-SAVE' "index/6.1 nfr/4.2 $Kb/5.1" '終了のときに、スナップショットを %LOCALAPPDATA%\Furler に保存する'
  $panics = Get-IdCount $before 'internal.panic'
  Test-Check 'KY-QUIT-LOG' 'nfr' '終了の処理で、内部エラーが出ない' '0 件' "$panics 件" ($panics -eq 0)
  Test-Check 'KY-LOG-PLACE' 'nfr/4.2' 'ログが %LOCALAPPDATA%\Furler にある' '存在する' $(if (Test-Path -LiteralPath $script:LogFile) { '存在する' } else { 'ない' }) (Test-Path -LiteralPath $script:LogFile)

  Save-Step 'register-fail'
  Stop-AllFurler
  # 0x0002 は Ctrl、0x0008 は Win。 このスクリプトが先に登録して、Furler の登録を失敗させる。
  if ([FurlerTest.HotKey]::RegisterHotKey([IntPtr]::Zero, 0x4655, 0x000A, $VkI)) {
    try {
      Set-Case 'config_kb_a.toml'
      $before = Get-LogLength
      Start-Process -FilePath $script:Exe | Out-Null
      $script:Started = $true
      [void](Wait-Until { (Get-FurlerWindow) -ne [IntPtr]::Zero } 15000)
      Test-State 'KY-REGFAIL-SHOW' "$Kb/1.5" '呼び出しキーを登録できないとき、起動でウィンドウを表示する' $true
      Start-Sleep -Milliseconds 1000
      Save-Shot 'hotkey' 'furler'
      $rf = Get-FurlerRect
      $hFail = $rf.Bottom - $rf.Top
      Test-Check 'KY-REGFAIL-HINT' "$Kb/1.5" '登録できないとき、設定の変更の案内の行が増える（ウィンドウが、案内のない状態より高い）' "$h1 画素より高い" "$hFail 画素" ($hFail -gt $h1)
      $count = Get-IdCount $before 'hotkey.register_failed'
      Test-Check 'KY-REGFAIL-LOG' "$Kb/1.5" '登録の失敗を警告する（表示は hotkey.png）' '1 件' "$count 件" ($count -eq 1)
    } finally {
      [void][FurlerTest.HotKey]::UnregisterHotKey([IntPtr]::Zero, 0x4655)
    }
  } else {
    Add-Check 'KY-REGFAIL-SHOW' "$Kb/1.5" '呼び出しキーを登録できないとき、起動でウィンドウを表示する' '表示' 'Win+Ctrl+I を、ほかのプログラムが使用中のため、確かめられない' 'MANUAL'
    Add-Check 'KY-REGFAIL-LOG' "$Kb/1.5" '登録の失敗を警告する' '1 件' '同上' 'MANUAL'
    Add-Check 'KY-REGFAIL-HINT' "$Kb/1.5" '登録できないとき、設定の変更の案内の行が増える' '案内の行がある' '同上' 'MANUAL'
  }

  Save-Step 'first-config'
  Stop-AllFurler
  # 元の設定は、Initialize-UiVerify が退避していて、終わりに戻る。
  if (Test-Path -LiteralPath $script:ConfigFile) { Remove-Item -LiteralPath $script:ConfigFile }
  Start-Process -FilePath $script:Exe | Out-Null
  $script:Started = $true
  [void](Wait-Until { Test-Path -LiteralPath $script:ConfigFile } 15000)
  Start-Sleep -Milliseconds 1000
  $text = if (Test-Path -LiteralPath $script:ConfigFile) { [System.IO.File]::ReadAllText($script:ConfigFile) } else { '' }
  Test-Check 'KY-FIRST-CONFIG' 'index/1.7 nfr/4.1 nfr/5.3' '設定ファイルがないとき、%APPDATA%\Furler に、スタート メニューを対象にした、説明つきの既定の設定を作る' 'Start Menu の定義と、# の説明がある' "長さ $($text.Length)" (($text -match 'Start Menu') -and ($text -match '(?m)^#'))

  Save-Step 'missing-dirs'
  Stop-AllFurler
  Start-Sleep -Milliseconds 500
  $stamp = Get-Date -Format 'yyyyMMddHHmmss'
  $moved = @()
  try {
    foreach ($dir in @($script:ConfigDir, $script:LocalDir)) {
      if (Test-Path -LiteralPath $dir) {
        $away = "$dir.away_$stamp"
        Invoke-WithRetry { Move-Item -LiteralPath $dir -Destination $away }
        $moved += ,@($dir, $away)
      }
    }
    Start-Process -FilePath $script:Exe | Out-Null
    $script:Started = $true
    [void](Wait-Until { (Test-Path -LiteralPath $script:ConfigFile) -and (Get-FurlerWindow) -ne [IntPtr]::Zero } 15000)
    Start-Sleep -Milliseconds 1000
    Stop-FurlerGracefully
    Start-Sleep -Milliseconds 500
    $cfgMade = Test-Path -LiteralPath $script:ConfigFile
    $localMade = (Test-Path -LiteralPath $script:LocalDir) -and (@(Get-ChildItem -LiteralPath $script:LocalDir -ErrorAction SilentlyContinue).Count -gt 0)
    Test-Check 'KY-MISSING-CFG' 'nfr/4.3' '設定のフォルダー（%APPDATA%\Furler）がないとき、作成する' '設定ファイルができる' $(if ($cfgMade) { 'できた' } else { 'できない' }) $cfgMade
    Test-Check 'KY-MISSING-LOCAL' 'nfr/4.3' '保存先のフォルダー（%LOCALAPPDATA%\Furler）がないとき、作成する' 'フォルダーができ、ファイルがある' $(if ($localMade) { 'できた' } else { 'できない' }) $localMade
  } finally {
    Stop-AllFurler
    Start-Sleep -Milliseconds 500
    try {
      foreach ($pair in $moved) {
        if (Test-Path -LiteralPath $pair[0]) { Invoke-WithRetry { Remove-Item -LiteralPath $pair[0] -Recurse -Force } }
        Invoke-WithRetry { Move-Item -LiteralPath $pair[1] -Destination $pair[0] }
      }
    } catch {
      Write-Warning "元の場所に戻せなかった。 退避したフォルダー: $(($moved | ForEach-Object { $_[1] }) -join ' / ')"
      throw
    }
  }
} catch {
  Save-Abort $_
  throw
} finally {
  Complete-UiVerify -Summary @("scan_ms: $ScanMs")
}
Write-Info '次に、python3 scripts\check_gui_evidence.py で、判定を集計する（出力先は、上の「記録:」の行）。'
