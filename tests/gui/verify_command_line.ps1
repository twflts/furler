<#
.SYNOPSIS
  起動のオプション（仕様 command-line）の実機の確認を、自動で行う。
  手順と期待は tests\gui\README.md の「起動のオプション」。 判定は scripts\check_gui_evidence.py が行う。

.DESCRIPTION
  %TEMP%\furler-v2\c の下のプロファイルとデータ フォルダーで furler.exe を起動し、保存先のファイル、ログ、プロセス、
  ウィンドウのクラス名、終了コード、ダイアログの文を調べる。 利用者の設定ファイルと保存先は、使わない（変わらないことも
  確かめる）。 終了させるのは、このスクリプトが起動したプロセスだけである。 --quit が終了を待ちきれない場合の確認では、
  このスクリプトが起動した Furler のスレッドを、約 15 秒だけ停止する。
  事前: build\build_run.ps1 -Step Release,TestTools で、furler.exe と診断ツールを作る。
  実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 1 分）は、マウスとキーボードに触れない。
  結果は dist\verify\command_line\<日時>[_<Label>]\ に出る。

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
if (-not ('FurlerTest.Cl' -as [type])) {
  Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace FurlerTest {
    public static class Cl {
        delegate bool EnumProc(IntPtr h, IntPtr l);
        [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
        [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, EnumProc p, IntPtr l);
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
        [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, uint id);
        [DllImport("kernel32.dll")] static extern uint SuspendThread(IntPtr h);
        [DllImport("kernel32.dll")] static extern uint ResumeThread(IntPtr h);
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);

        public static string ClassOf(IntPtr h) {
            StringBuilder sb = new StringBuilder(256);
            GetClassNameW(h, sb, sb.Capacity);
            return sb.ToString();
        }

        // プロセス pid の、クラス名が prefix で始まる最上位のウィンドウ。 なければ 0。
        public static IntPtr Find(int pid, string prefix) {
            IntPtr found = IntPtr.Zero;
            EnumWindows((h, l) => {
                uint owner;
                GetWindowThreadProcessId(h, out owner);
                if (owner == (uint)pid && ClassOf(h).StartsWith(prefix, StringComparison.Ordinal)) { found = h; return false; }
                return true;
            }, IntPtr.Zero);
            return found;
        }

        public static IntPtr[] Children(IntPtr parent) {
            List<IntPtr> list = new List<IntPtr>();
            EnumChildWindows(parent, (h, l) => { list.Add(h); return true; }, IntPtr.Zero);
            return list.ToArray();
        }

        // スレッドを停止（resume が false）、または再開する。 2 は THREAD_SUSPEND_RESUME。
        public static void Suspend(int[] threadIds, bool resume) {
            foreach (int id in threadIds) {
                IntPtr t = OpenThread(2, false, (uint)id);
                if (t == IntPtr.Zero) { continue; }
                if (resume) { ResumeThread(t); } else { SuspendThread(t); }
                CloseHandle(t);
            }
        }
    }
}
'@
}

$Base = Join-Path (Join-Path $env:TEMP 'furler-v2') 'c'
$Items = Join-Path $Base 'items'
$P1 = Join-Path $Base 'prof 1'
$P2 = Join-Path $Base 'p2'
$CfgDir = Join-Path $Base 'cfg'
$Cfg = Join-Path $CfgDir 'my.toml'
$Data = Join-Path $Base 'data3'
$script:Procs = New-Object System.Collections.Generic.List[object]

function Quote([string]$Value) { '"' + $Value + '"' }

# 記録に、利用者名を含むパスを残さない。
function Hide-UserPath([string]$Text) {
  $t = $Text -replace [regex]::Escape($env:TEMP), '%TEMP%'
  return $t -replace [regex]::Escape($env:USERPROFILE), '%USERPROFILE%'
}

function New-ConfigText([string]$Extra) {
  return @"
[indexes]
default = "Cl"

[[indexes.index]]
name = "Cl"
search_target = "name"

[[indexes.index.definition]]
dir = '$Items'

$Extra
"@
}

function Write-Config([string]$Path, [string]$Extra) {
  # BOM なしの UTF-8 で書く。
  [System.IO.File]::WriteAllText($Path, (New-ConfigText $Extra), (New-Object System.Text.UTF8Encoding($false)))
}

# 未知のキー nope は、ログの WARN（config.unknown_key）を 1 件出すためのもの。
$Unknown = "[ui]`r`nnope = 1"

function Start-Cl([string]$Arguments, [string]$Exe = $script:Exe) {
  $p = if ($Arguments) { Start-Process -FilePath $Exe -ArgumentList $Arguments -WorkingDirectory $Base -PassThru }
       else { Start-Process -FilePath $Exe -WorkingDirectory $Base -PassThru }
  # ハンドルを先に取らないと、終了後に ExitCode が得られない（Windows PowerShell 5.1）。
  $null = $p.Handle
  $script:Procs.Add($p)
  return $p
}

function Get-MainWindow($Proc) { [FurlerTest.Cl]::Find($Proc.Id, 'FurlerMainWindow') }

# 常駐する起動。 ウィンドウができるまで待ち、走査を待つ。
function Start-Resident([string]$Arguments, [string]$Exe = $script:Exe) {
  $p = Start-Cl $Arguments $Exe
  if (-not (Wait-Until { (Get-MainWindow $p) -ne [IntPtr]::Zero } 15000)) { throw "ウィンドウができない: $(Hide-UserPath $Arguments)" }
  Start-Sleep -Milliseconds $ScanMs
  return $p
}

# すぐに終了する起動。 終了コードを返す。 終了しなければ $null。
function Get-ExitCode($Proc, [int]$TimeoutMs = 5000) {
  if (-not $Proc.WaitForExit($TimeoutMs)) { return $null }
  return $Proc.ExitCode
}

# ダイアログを伴う起動。 ダイアログの文を読んで閉じ、終了コードを返す。
function Invoke-Dialog([string]$Arguments) {
  $p = Start-Cl $Arguments
  $found = Wait-Until { [FurlerTest.Cl]::Find($p.Id, '#32770') -ne [IntPtr]::Zero } 10000
  $text = ''
  if ($found) {
    $dialog = [FurlerTest.Cl]::Find($p.Id, '#32770')
    Start-Sleep -Milliseconds 200
    $text = (@([FurlerTest.Cl]::Children($dialog) | Where-Object { [FurlerTest.Cl]::ClassOf($_) -eq 'Static' } | ForEach-Object { [FurlerUi]::GetText($_) }) -join ' ')
    # 0x0010 は WM_CLOSE（OK だけのダイアログは、閉じられる）。
    [void][FurlerUi]::PostMessageW($dialog, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
  }
  $code = Get-ExitCode $p
  return @{ Found = $found; Text = $text; Code = $code }
}

function Get-LogCount([string]$Dir, [string]$Id = 'config.unknown_key') {
  $log = Join-Path $Dir 'furler.log'
  if (-not (Test-Path -LiteralPath $log)) { return 0 }
  return @(Get-Content -LiteralPath $log -Encoding UTF8 | Where-Object { $_ -match "\s$([regex]::Escape($Id))\s" }).Count
}

# 2 つ目の起動でウィンドウを表示させ、F5 で設定を再読み込みする。 前面にできなければ $false。
function Invoke-ReloadOf($Proc, [string]$Arguments) {
  $second = Start-Cl $Arguments
  [void](Get-ExitCode $second)
  $hwnd = Get-MainWindow $Proc
  if (-not (Wait-Until { [FurlerUi]::GetForegroundWindow() -eq $hwnd } 5000)) { return $false }
  [FurlerUi]::Press($VK.F5, 0)
  Start-Sleep -Milliseconds ([Math]::Max(1500, $SettleMs))
  return $true
}

function Stop-Cl($Proc, [string]$Arguments) {
  $quit = Start-Cl "--quit $Arguments"
  [void](Get-ExitCode $quit 20000)
  if (-not $Proc.WaitForExit(5000)) { $Proc.Kill(); [void]$Proc.WaitForExit(5000) }
}

# 既定の保存先のファイルの一覧（名前、大きさ、更新日時）。
function Get-DefaultState {
  return (@($script:ConfigDir, $script:LocalDir) | Where-Object { Test-Path -LiteralPath $_ } | ForEach-Object {
      Get-ChildItem -LiteralPath $_ -Recurse -File | ForEach-Object { "$($_.FullName)|$($_.Length)|$($_.LastWriteTimeUtc.Ticks)" }
    }) -join "`n"
}

function Test-Dialog([string]$Id, [string]$Req, [string]$What, [string]$Arguments, [int]$Code, [string]$Contains) {
  $r = Invoke-Dialog $Arguments
  $ok = $r.Found -and ($r.Code -eq $Code) -and ($r.Text.IndexOf($Contains, [System.StringComparison]::OrdinalIgnoreCase) -ge 0)
  $shown = Hide-UserPath ($r.Text -replace '\s+', ' ')
  if ($shown.Length -gt 160) { $shown = $shown.Substring(0, 160) }
  Test-Check $Id $Req $What "終了コード $Code、ダイアログに $Contains" "終了コード $($r.Code)、ダイアログ: $shown" $ok
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'command_line' -Label $Label -SettleMs $SettleMs
if (Test-Path -LiteralPath $Base) { Remove-Item -LiteralPath $Base -Recurse -Force }
New-Item -ItemType Directory -Force -Path $Items, $P1, $CfgDir | Out-Null
Set-Content -LiteralPath (Join-Path $Items 'furler_c_note.txt') -Value 'x'
Write-Config (Join-Path $P1 'config.toml') $Unknown
Write-Config $Cfg ''
$Report = Join-Path $ProjectDir 'dist\bin\tools\furler-report.exe'
$Inspect = Join-Path $ProjectDir 'dist\bin\tools\furler-inspect.exe'
$Hooktrace = Join-Path $ProjectDir 'dist\bin\test\furler-hooktrace.exe'
$version = (Select-String -LiteralPath (Join-Path $ProjectDir 'Cargo.toml') -Pattern '^version = "([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$P1Arg = "--profile-dir $(Quote $P1)"
$P2Arg = "--profile-dir $(Quote $P2)"
$P1Data = Join-Path $P1 'data'
$defaultBefore = Get-DefaultState

try {
  Save-Step 'dialogs'
  $none = Join-Path $Base 'nocreate'
  Test-Dialog 'CL-HELP' 'command-line/5.1' '--help は、一覧を表示して終了する' "--help --profile-dir $(Quote $none)" 0 '--profile-dir <dir>'
  Test-Dialog 'CL-VERSION' 'command-line/5.2' '--version は、版を表示して終了する' "--version --data-dir $(Quote $none)" 0 "Furler $version"
  Test-Dialog 'CL-ERR-UNKNOWN' 'command-line/4.1' '未知のオプションは、誤りにする' '--nope' 2 'Unknown option: --nope'
  Test-Dialog 'CL-ERR-CONFIG' 'command-line/4.2' '--config の指定先がなければ、誤りにする' "--config $(Quote (Join-Path $Base 'missing.toml')) --data-dir $(Quote $none)" 2 'was not found'
  Test-Dialog 'CL-ERR-QUOTE' 'command-line/4.1' '引用符の前の \ で値に引用符が入る指定は、誤りにする' ('--data-dir "' + $none + '\"') 2 'quotation mark'
  Test-Check 'CL-ERR-NOCREATE' 'command-line/4.3' 'ヘルプ、版、指定の誤りでは、フォルダーとファイルを作らない' 'nocreate と missing.toml がない' "nocreate: $(Test-Path -LiteralPath $none)、missing.toml: $(Test-Path -LiteralPath (Join-Path $Base 'missing.toml'))" (-not (Test-Path -LiteralPath $none) -and -not (Test-Path -LiteralPath (Join-Path $Base 'missing.toml')))

  Save-Step 'profile'
  $a = Start-Resident $P1Arg
  $n = Get-LogCount $P1Data
  Test-Check 'CL-PROFILE' 'command-line/1.2,1.7' '空白を含む --profile-dir の config.toml を読み、data にログを書く' 'config.unknown_key が 1 件以上' "$n 件" ($n -ge 1)
  $class = [FurlerTest.Cl]::ClassOf((Get-MainWindow $a))
  Test-Check 'CL-CLASS' 'command-line/3.2' '既定でないデータ フォルダーは、ウィンドウのクラス名が既定と違う' 'FurlerMainWindow.<16 桁>' $class ($class -match '^FurlerMainWindow\.[0-9a-f]{16}$')

  Save-Step 'second'
  $hwnd = Get-MainWindow $a
  if ([FurlerUi]::IsWindowVisible($hwnd) -and ([FurlerUi]::GetForegroundWindow() -eq $hwnd)) { [FurlerUi]::Press($VK.Escape, 0) }
  $hiddenBefore = Wait-Until { -not [FurlerUi]::IsWindowVisible($hwnd) } 3000
  # 同じフォルダーを、相対パスと大文字で指定する。
  $second = Start-Cl '--profile-dir ".\PROF 1" --log-level error'
  $code = Get-ExitCode $second
  Test-Check 'CL-SECOND' 'command-line/3.1,3.3' '同じフォルダーの 2 つ目の起動は、終了する' '終了コード 0' "終了コード $code" ($code -eq 0)
  if ($hiddenBefore) {
    $shown = Wait-Until { [FurlerUi]::IsWindowVisible($hwnd) } 5000
    Test-Check 'CL-SECOND-SHOW' 'command-line/3.1' '2 つ目の起動で、起動済みのウィンドウを表示する' '表示' "表示: $shown" $shown
  } else {
    Add-Check 'CL-SECOND-SHOW' 'command-line/3.1' 'ウィンドウを隠せず、確かめられない' '2 つ目の起動の前は非表示' '表示されたまま' 'MANUAL'
  }
  $before = Get-LogCount $P1Data
  if (Invoke-ReloadOf $a "$P1Arg --log-level error") {
    $after = Get-LogCount $P1Data
    Test-Check 'CL-SECOND-KEEP' 'command-line/3.1' '2 つ目の起動の指定は、起動済みのログの下限を変えない' "$before 件より多い" "$after 件" ($after -gt $before)
  } else {
    Add-Check 'CL-SECOND-KEEP' 'command-line/3.1' 'ウィンドウを前面にできず、確かめられない' '前面' '前面でない' 'MANUAL'
  }

  Save-Step 'create'
  $b = Start-Resident $P2Arg
  $made = (Test-Path -LiteralPath (Join-Path $P2 'config.toml')) -and (Test-Path -LiteralPath (Join-Path $P2 'data'))
  Test-Check 'CL-CREATE' 'command-line/1.8,1.9' 'ないプロファイルは、フォルダーと既定の設定ファイルを作る' 'config.toml と data がある' "$made" $made
  $both = (-not $a.HasExited) -and (-not $b.HasExited)
  Test-Check 'CL-OTHER' 'command-line/3.2' 'データ フォルダーが違えば、同時に起動する' '2 つとも実行中' "$both" $both
  Add-Check 'CL-TIP' 'command-line/3.4' '通知領域のツールチップに、プロファイルのフォルダー名が出る' 'Furler - p2 と Furler - prof 1' '手作業（tests\gui\README.md）' 'MANUAL'

  Save-Step 'quit'
  $quit = Start-Cl "--quit $P2Arg"
  $code = Get-ExitCode $quit 20000
  $ended = $b.WaitForExit(500)
  Test-Check 'CL-QUIT' 'command-line/5.3' '--quit は、対象だけを終了させ、終了を待って 0 を返す' '終了コード 0、対象は終了、別のものは実行中' "終了コード $code、対象の終了 $ended、別のもの $(-not $a.HasExited)" (($code -eq 0) -and $ended -and (-not $a.HasExited))

  Save-Step 'quit-timeout'
  $threads = [int[]]@((Get-Process -Id $a.Id).Threads | ForEach-Object { $_.Id })
  try {
    [FurlerTest.Cl]::Suspend($threads, $false)
    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    $quit = Start-Cl "--quit $P1Arg"
    $code = Get-ExitCode $quit 20000
    $seconds = [int]$watch.Elapsed.TotalSeconds
  } finally {
    [FurlerTest.Cl]::Suspend($threads, $true)
  }
  Test-Check 'CL-QUIT-TIMEOUT' 'command-line/5.5' '10 秒以内に終了しなければ、0 以外を返す' '終了コード 1、約 10 秒' "終了コード $code、$seconds 秒" (($code -eq 1) -and ($seconds -ge 9))
  # 停止中に投稿した終了の要求は、再開の後に処理される。
  if (-not $a.WaitForExit(5000)) { Stop-Cl $a $P1Arg }

  Save-Step 'log-level'
  $before = Get-LogCount $P1Data
  $a = Start-Resident "$P1Arg --log-level error"
  $n = Get-LogCount $P1Data
  Test-Check 'CL-LEVEL' 'command-line/2.1' '--log-level error の起動は、設定の info より優先する' "$before 件のまま" "$n 件" ($n -eq $before)
  if (Invoke-ReloadOf $a $P1Arg) {
    $n = Get-LogCount $P1Data
    Test-Check 'CL-LEVEL-RELOAD' 'command-line/2.1' '再読み込みの後も、指定の下限を使う' "$before 件のまま" "$n 件" ($n -eq $before)
  } else {
    Add-Check 'CL-LEVEL-RELOAD' 'command-line/2.1' 'ウィンドウを前面にできず、確かめられない' '前面' '前面でない' 'MANUAL'
  }

  Save-Step 'tools'
  if (-not (Test-Path -LiteralPath $Report) -or -not (Test-Path -LiteralPath $Inspect)) { throw '診断ツールがない（build\build_run.ps1 -Step Release）' }
  $toolOut = Join-Path $Base 'report.txt'
  & $Report --profile-dir $P1 --out $toolOut
  $code = $LASTEXITCODE
  $text = if (Test-Path -LiteralPath $toolOut) { Get-Content -LiteralPath $toolOut -Raw -Encoding UTF8 } else { '' }
  $hidden = $text.IndexOf($P1, [System.StringComparison]::OrdinalIgnoreCase) -lt 0
  $ok = ($code -eq 0) -and $text.Contains('<profile-dir>') -and $hidden -and $text.Contains('config.unknown_key')
  Test-Check 'CL-REPORT' 'command-line/6.1,6.3' 'furler-report は、指定の保存先を調べ、パスを置き換える' '<profile-dir> があり、実際のパスがない。 指定の設定の警告がある' "終了コード $code、置き換え $($text.Contains('<profile-dir>'))、実際のパスなし $hidden" $ok
  $toolOut = Join-Path $Base 'inspect.txt'
  & $Inspect --profile-dir $P1 --out $toolOut
  $code = $LASTEXITCODE
  $text = if (Test-Path -LiteralPath $toolOut) { Get-Content -LiteralPath $toolOut -Raw -Encoding UTF8 } else { '' }
  $ok = ($code -eq 0) -and $text.Contains('<profile-dir>\data') -and $text.Contains('idx_')
  Test-Check 'CL-INSPECT' 'command-line/6.2' 'furler-inspect は、指定のデータ フォルダーを一覧にする' '<profile-dir>\data と idx_' "終了コード $code、一致 $ok" $ok
  Stop-Cl $a $P1Arg

  Save-Step 'config-data'
  # 相対パスで指定する（作業フォルダーは $Base）。
  $args3 = '--config "cfg\my.toml" --data-dir data3'
  $c = Start-Resident $args3
  $before = Get-LogCount $Data
  Write-Config $Cfg $Unknown
  if (Invoke-ReloadOf $c $args3) {
    $n = Get-LogCount $Data
    Test-Check 'CL-CONFIG' 'command-line/1.1,1.6' '再読み込みは、--config のファイルを読む' "$before 件より多い" "$n 件" ($n -gt $before)
  } else {
    Add-Check 'CL-CONFIG' 'command-line/1.1,1.6' 'ウィンドウを前面にできず、確かめられない' '前面' '前面でない' 'MANUAL'
  }
  Add-Check 'CL-OPEN' 'command-line/1.1' '通知領域の「Open settings file」が、--config のファイルを開く' 'my.toml が開く' '手作業（tests\gui\README.md）' 'MANUAL'
  Stop-Cl $c $args3
  $snap = @(Get-ChildItem -LiteralPath $Data -Filter 'idx_*.snap' -ErrorAction SilentlyContinue).Count
  $log = Test-Path -LiteralPath (Join-Path $Data 'furler.log')
  Test-Check 'CL-DATA' 'command-line/1.3' '--data-dir に、ログとスナップショットを置く' 'furler.log と idx_*.snap' "furler.log $log、snap $snap 件" ($log -and ($snap -ge 1))
  $cfgNames = @(Get-ChildItem -LiteralPath $CfgDir -Force | ForEach-Object { $_.Name }) -join ' '
  Test-Check 'CL-CONFIG-DIR' 'command-line/4.3' '--config のフォルダーには、何も作らない' 'my.toml だけ' $cfgNames ($cfgNames -eq 'my.toml')

  Save-Step 'quit-none'
  $absent = Join-Path $Base 'absent'
  $quit = Start-Cl "--quit --profile-dir $(Quote $absent)"
  $code = Get-ExitCode $quit
  $madeAbsent = Test-Path -LiteralPath $absent
  Test-Check 'CL-QUIT-NONE' 'command-line/5.4' '対象がなければ、何もせず 0 を返す' '終了コード 0、フォルダーなし' "終了コード $code、フォルダー $madeAbsent" (($code -eq 0) -and -not $madeAbsent)

  Save-Step 'hooktrace'
  if (Test-Path -LiteralPath $Hooktrace) {
    $p4 = Join-Path $Base 'p4'
    $h = Start-Resident "--profile-dir $(Quote $p4)" $Hooktrace
    $second = Start-Cl "--profile-dir $(Quote $p4)" $Hooktrace
    [void](Get-ExitCode $second)
    Start-Sleep -Milliseconds 1000
    $trace = Test-Path -LiteralPath (Join-Path $p4 'data\hook_trace.log')
    Test-Check 'CL-HOOKTRACE' 'command-line/6.4' 'furler-hooktrace も、同じオプションを受け付ける' 'p4\data\hook_trace.log がある' "$trace" $trace
    Stop-Cl $h "--profile-dir $(Quote $p4)"
  } else {
    Add-Check 'CL-HOOKTRACE' 'command-line/6.4' 'furler-hooktrace.exe がない' 'dist\bin\test にある' 'ない' 'MANUAL'
  }

  Save-Step 'default'
  $same = (Get-DefaultState) -eq $defaultBefore
  Test-Check 'CL-DEFAULT' 'command-line/1.3' '指定の起動は、既定の保存先を変えない' '変化なし' "変化なし: $same" $same
} catch {
  Save-Abort $_
  throw
} finally {
  # このスクリプトが起動して、残っているプロセスだけを終了する。
  foreach ($p in $script:Procs) { if (-not $p.HasExited) { $p.Kill(); [void]$p.WaitForExit(5000) } }
  Complete-UiVerify -Summary @("scan_ms: $ScanMs", "version: $version")
  if (Test-Path -LiteralPath $Base) { Remove-Item -LiteralPath $Base -Recurse -Force -ErrorAction SilentlyContinue }
}
Write-Info '次に、python3 scripts\check_gui_evidence.py で、判定を集計する（出力先は、上の「記録:」の行）。'
