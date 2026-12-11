<#
.SYNOPSIS
  実機の確認のスクリプト（tests\gui\verify_*.ps1、manual_actions.ps1）が共通に使う処理。 各スクリプトが、ドット ソース（. で読み込む）で使う。

.DESCRIPTION
  使い方（各スクリプトの本体）:
    . (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')
    Initialize-UiVerify -ProjectDir $ProjectDir -Area 'ui_reload' -Label $Label -SettleMs $SettleMs -LocalPatterns @('idx_*.snap')
    try {
      Set-Case 'config_reload_a.toml'; Start-Furler
      Send-Text 'a'; Save-Shot 'R1' 'furler'
    } finally {
      Complete-UiVerify -Summary @('cases: a b')
    }

  分担: Windows の設定（テーマ、表示倍率、ハイ コントラスト、透明効果、レジストリ）は、利用者が変える。 この処理は変えない。
  Furler の設定ファイル（%APPDATA%\Furler\config.toml）と、-LocalPatterns に当たるローカルのファイル（%LOCALAPPDATA%\Furler）
  を、出力先に退避し、Complete-UiVerify で元に戻す（試験中にできたファイルは消す）。

  キーの送信: Ctrl と Alt の組み合わせは、効かない環境があるため、Find-ModifierMethod が効く方法を決めてから、
  Send-Chord で送る。 Enter（実行）は、この処理では定義しない（送ってよい条件は README.md の「規則」）。 IME の操作はしない。

  ※ 作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 不具合があれば、画面の出力を知らせてほしい。
#>

. (Join-Path $PSScriptRoot 'gui_testdata.ps1')
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Threading;

public static class FurlerUi {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] struct MOUSEINPUT { public int dx, dy; public uint mouseData, dwFlags, time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Sequential)] struct KEYBDINPUT { public ushort wVk, wScan; public uint dwFlags, time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Explicit)] struct INPUTUNION { [FieldOffset(0)] public MOUSEINPUT mi; [FieldOffset(0)] public KEYBDINPUT ki; }
    [StructLayout(LayoutKind.Sequential)] struct INPUT { public uint type; public INPUTUNION u; }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string cls, string title);

    // クラス名だけで探す。 PowerShell から $null を渡すと、空の文字列に変わり、タイトルが "" のウィンドウを探してしまうため、
    // タイトルの null は C# の側で渡す。
    public static IntPtr FindByClass(string cls) { return FindWindowW(cls, null); }
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);

    // 子ウィンドウをクラス名で探す（入力欄は EDIT）。 タイトルの null は C# の側で渡す（FindByClass と同じ理由）。
    public static IntPtr FindChild(IntPtr parent, string cls) { return FindWindowExW(parent, IntPtr.Zero, cls, null); }

    [DllImport("user32.dll", EntryPoint = "SendMessageW", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageStr(IntPtr h, uint msg, IntPtr w, System.Text.StringBuilder l);
    [DllImport("user32.dll")] static extern uint MapVirtualKeyW(uint code, uint mapType);

    // 入力欄の文字（WM_GETTEXTLENGTH、WM_GETTEXT）。 EDIT へのこの 2 つは、プロセスをまたいで使える。
    public static string GetText(IntPtr h) {
        int n = (int)SendMessageW(h, 0x000E, IntPtr.Zero, IntPtr.Zero);
        System.Text.StringBuilder sb = new System.Text.StringBuilder(n + 1);
        SendMessageStr(h, 0x000D, (IntPtr)(n + 1), sb);
        return sb.ToString();
    }

    // 入力欄が、元に戻す操作を受け付ける状態か（EM_CANUNDO）。
    public static bool CanUndo(IntPtr h) { return SendMessageW(h, 0x00C6, IntPtr.Zero, IntPtr.Zero) != IntPtr.Zero; }

    // 入力欄の選択の範囲 {開始, 終了}（EM_GETSEL）。 開始と終了が同じなら、カーソルの位置。
    public static int[] GetSelection(IntPtr h) {
        long r = SendMessageW(h, 0x00B0, IntPtr.Zero, IntPtr.Zero).ToInt64();
        return new int[] { (int)(r & 0xFFFF), (int)((r >> 16) & 0xFFFF) };
    }

    // 入力欄の選択の範囲（EM_GETSEL。 ポインターを渡さない形。 戻り値の下位が開始、上位が終了）。 開始と終了が違えば、選択がある。
    public static bool HasSelection(IntPtr edit) {
        long r = SendMessageW(edit, 0x00B0, IntPtr.Zero, IntPtr.Zero).ToInt64();
        return (r & 0xFFFF) != ((r >> 16) & 0xFFFF);
    }
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr ctx);
    [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int attr, out RECT r, int size);
    [DllImport("user32.dll", SetLastError = true)] static extern uint SendInput(uint n, INPUT[] inputs, int size);

    const uint INPUT_KEYBOARD = 1, KEYEVENTF_KEYUP = 2, KEYEVENTF_UNICODE = 4;
    const uint INPUT_MOUSE = 0, MOUSEEVENTF_LEFTDOWN = 2, MOUSEEVENTF_LEFTUP = 4;
    const uint MOUSEEVENTF_MOVE = 1, MOUSEEVENTF_WHEEL = 0x0800, MOUSEEVENTF_VIRTUALDESK = 0x4000, MOUSEEVENTF_ABSOLUTE = 0x8000;

    // 画面の座標 (x, y) へ、マウスを動かす（入力として送る。 ウィンドウの移動の間も、移動として届くように）。
    public static void MoveTo(int x, int y) {
        // 76..79: SM_XVIRTUALSCREEN、SM_YVIRTUALSCREEN、SM_CXVIRTUALSCREEN、SM_CYVIRTUALSCREEN（すべてのモニター）。
        int vx = GetSystemMetrics(76), vy = GetSystemMetrics(77), vw = GetSystemMetrics(78), vh = GetSystemMetrics(79);
        INPUT i = Mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK);
        i.u.mi.dx = (int)(((long)(x - vx) * 65535) / Math.Max(1, vw - 1));
        i.u.mi.dy = (int)(((long)(y - vy) * 65535) / Math.Max(1, vh - 1));
        Send(new[] { i });
    }

    // マウスのホイールを回す（120 が 1 目盛り。 負は手前）。
    public static void Wheel(int delta) {
        INPUT i = Mouse(MOUSEEVENTF_WHEEL);
        i.u.mi.mouseData = unchecked((uint)delta);
        Send(new[] { i });
    }

    static INPUT Mouse(uint flags) {
        INPUT i = new INPUT();
        i.type = INPUT_MOUSE;
        i.u.mi.dwFlags = flags;
        return i;
    }

    // 画面の座標 (x, y) に、マウスのカーソルを移して、左ボタンを押して離す。
    public static void Click(int x, int y) {
        SetCursorPos(x, y);
        Send(new[] { Mouse(MOUSEEVENTF_LEFTDOWN), Mouse(MOUSEEVENTF_LEFTUP) });
    }

    // 画面の座標 (x, y) で、左ボタンを押す（離すのは MouseUp）。
    public static void MouseDown(int x, int y) {
        SetCursorPos(x, y);
        Send(new[] { Mouse(MOUSEEVENTF_LEFTDOWN) });
    }

    public static void MouseUp() { Send(new[] { Mouse(MOUSEEVENTF_LEFTUP) }); }

    static void Send(INPUT[] inputs) {
        if (SendInput((uint)inputs.Length, inputs, Marshal.SizeOf(typeof(INPUT))) != inputs.Length) {
            throw new InvalidOperationException("SendInput failed: " + Marshal.GetLastWin32Error());
        }
    }

    static INPUT Key(ushort vk, ushort scan, uint flags) {
        INPUT i = new INPUT();
        i.type = INPUT_KEYBOARD;
        i.u.ki.wVk = vk;
        i.u.ki.wScan = scan;
        i.u.ki.dwFlags = flags;
        return i;
    }

    // 仮想キーを、修飾キー（0 は、なし）と組み合わせて押して離す。
    public static void Press(ushort vk, ushort modifier) {
        if (modifier != 0) { Send(new[] { Key(modifier, 0, 0) }); }
        Send(new[] { Key(vk, 0, 0), Key(vk, 0, KEYEVENTF_KEYUP) });
        if (modifier != 0) { Send(new[] { Key(modifier, 0, KEYEVENTF_KEYUP) }); }
    }

    const uint KEYEVENTF_EXTENDEDKEY = 1, KEYEVENTF_SCANCODE = 8;

    static bool IsExtended(ushort vk) { return (vk >= 0x21 && vk <= 0x28) || vk == 0x2D || vk == 0x2E; }

    // スキャン コードで送るキー（MapVirtualKey）。 矢印、Home、End、PageUp、PageDown、Insert、Delete は、拡張キーの印を付ける。
    static INPUT KeyScan(ushort vk, uint flags) {
        INPUT i = new INPUT();
        i.type = INPUT_KEYBOARD;
        i.u.ki.wVk = 0;
        i.u.ki.wScan = (ushort)MapVirtualKeyW(vk, 0);
        i.u.ki.dwFlags = flags | KEYEVENTF_SCANCODE | (IsExtended(vk) ? KEYEVENTF_EXTENDEDKEY : 0u);
        return i;
    }

    // 修飾キー（複数可）を押したまま、キーを押して離す。
    //   method 0: 仮想キーで、待ちなし（Press と同じ）。 method 1: 仮想キーで、各段の間に waitMs の待ちを入れる。
    //   method 2: スキャン コードで、各段の間に waitMs の待ちを入れる。
    public static void PressChord(ushort vk, ushort[] mods, int method, int waitMs) {
        int wait = method == 0 ? 0 : waitMs;
        foreach (ushort m in mods) {
            Send(new[] { method == 2 ? KeyScan(m, 0) : Key(m, 0, 0) });
            if (wait > 0) { Thread.Sleep(wait); }
        }
        Send(new[] { method == 2 ? KeyScan(vk, 0) : Key(vk, 0, 0), method == 2 ? KeyScan(vk, KEYEVENTF_KEYUP) : Key(vk, 0, KEYEVENTF_KEYUP) });
        if (wait > 0) { Thread.Sleep(wait); }
        for (int i = mods.Length - 1; i >= 0; i--) {
            Send(new[] { method == 2 ? KeyScan(mods[i], KEYEVENTF_KEYUP) : Key(mods[i], 0, KEYEVENTF_KEYUP) });
        }
    }

    // 文字を、IME を通さずに入力する（KEYEVENTF_UNICODE）。
    public static void TypeText(string s) {
        foreach (char c in s) { Send(new[] { Key(0, c, KEYEVENTF_UNICODE), Key(0, c, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP) }); }
    }
}
'@

# Enter（実行）は、意図せずアプリケーションを起動するため、定義しない。 Escape は、Furler のウィンドウを閉じる。
$VK = @{
  Back = 0x08; Tab = 0x09; Shift = 0x10; Ctrl = 0x11; Alt = 0x12; Escape = 0x1B; PageUp = 0x21; PageDown = 0x22; Left = 0x25; Right = 0x27; Delete = 0x2E; Minus = 0xBD; Oem102 = 0xE2; End = 0x23; Home = 0x24; Up = 0x26; Down = 0x28
  F2 = 0x71; F3 = 0x72; F4 = 0x73; F5 = 0x74; F6 = 0x75
}
$ClassName = 'FurlerMainWindow'

# 撮影の座標を、物理的な画素にする（表示倍率で拡大された座標を扱うため）。 -4 は DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2。
[void][FurlerUi]::SetThreadDpiAwarenessContext([IntPtr]::new(-4))

function Write-Info([string]$Message) { Write-Host $Message }

function Get-FurlerWindow { [FurlerUi]::FindByClass($ClassName) }

# 条件が真になるまで、最大 $TimeoutMs 待つ。 真になったら $true。
function Wait-Until([scriptblock]$Condition, [int]$TimeoutMs = 10000) {
  $limit = (Get-Date).AddMilliseconds($TimeoutMs)
  while ((Get-Date) -lt $limit) {
    if (& $Condition) { return $true }
    Start-Sleep -Milliseconds 50
  }
  return $false
}

# 確認の準備: 出力先を作り、Furler の設定とローカルのファイルを退避する。 Furler が起動していれば止まる。
#   Area: 出力先のフォルダー名（dist\verify\<Area>\<日時>[_<Label>]）。
#   LocalPatterns: 退避して、終わりに戻す %LOCALAPPDATA%\Furler のファイルの名前の型（例: idx_*.snap）。
function Initialize-UiVerify([string]$ProjectDir, [string]$Area, [string]$Label, [int]$SettleMs, [string[]]$LocalPatterns = @()) {
  $script:Exe = Join-Path $ProjectDir 'dist\bin\furler.exe'
  # 設定の fixture（コミットする。 個人のパスを含まない）。 パスは、環境変数で渡す: FURLER_TEST_BIN（echoargs.exe などの場所）。
  # 試験の対象のフォルダーは %TEMP%\furler-v2\t（Setup で作る）。
  $script:CaseDir = Join-Path $ProjectDir 'tests\gui\configs'
  $env:FURLER_TEST_BIN = Join-Path $ProjectDir 'dist\bin\test'
  # 試験の対象のフォルダー（%TEMP%\furler-v2\t）がなければ作る（fixture が指す）。
  Initialize-GuiTestData $ProjectDir
  Initialize-GuiUiData
  $script:SettleMs = $SettleMs
  $script:ConfigDir = Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'Furler'
  $script:ConfigFile = Join-Path $script:ConfigDir 'config.toml'
  $script:LocalDir = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Furler'
  $script:LogFile = Join-Path $script:LocalDir 'furler.log'
  $stamp = Get-Date -Format 'yyyyMMdd_HHmmss'
  $name = if ($Label) { "${stamp}_$Label" } else { $stamp }
  $script:Out = Join-Path $ProjectDir "dist\verify\$Area\$name"
  $script:Shots = New-Object System.Collections.Generic.List[string]
  $script:Files = New-Object System.Collections.Generic.List[string]
  $script:Steps = New-Object System.Collections.Generic.List[string]
  $script:Checks = New-Object System.Collections.Generic.List[string]
  $script:ImageChecks = New-Object System.Collections.Generic.List[string]
  $script:ModMethod = -1
  $script:Decoy = $null
  $script:Started = $false
  $script:LocalPatterns = $LocalPatterns

  if (-not (Test-Path -LiteralPath $script:Exe)) { throw "furler.exe がない: $($script:Exe)（先にビルドする）" }
  if (Get-Process -Name 'furler', 'furler-trace', 'furler-hooktrace' -ErrorAction SilentlyContinue) {
    throw 'Furler が起動している。 通知領域のアイコンから「終了」を選んでから、もう一度実行する。'
  }
  [void](New-Item -ItemType Directory -Path $script:Out -Force)
  [void](New-Item -ItemType Directory -Path $script:ConfigDir -Force)
  $script:HadConfig = Test-Path -LiteralPath $script:ConfigFile
  $script:SavedConfig = Join-Path $script:Out 'config.toml.orig'
  if ($script:HadConfig) { Copy-Item -LiteralPath $script:ConfigFile -Destination $script:SavedConfig }
  # ローカルのファイルを退避する。 終わりに、退避した版に戻し、試験中にできたファイルを消す。
  $script:LocalBackup = Join-Path $script:Out 'local.orig'
  $script:LocalBefore = @()
  if ($LocalPatterns.Count -gt 0) {
    [void](New-Item -ItemType Directory -Path $script:LocalBackup -Force)
    foreach ($p in $LocalPatterns) {
      foreach ($f in @(Get-ChildItem -LiteralPath $script:LocalDir -Filter $p -ErrorAction SilentlyContinue)) {
        Copy-Item -LiteralPath $f.FullName -Destination $script:LocalBackup -Recurse
        $script:LocalBefore += $f.Name
      }
    }
  }
  $script:LogStart = if (Test-Path -LiteralPath $script:LogFile) { (Get-Item -LiteralPath $script:LogFile).Length } else { 0 }
  Write-Info "出力先: $($script:Out)"
  Write-Info '実行中は、マウスとキーボードに触れない。'
}

# tests\gui\configs\<File> を、Furler の設定ファイルに複製する。
function Set-Case([string]$File) {
  $src = Join-Path $script:CaseDir $File
  if (-not (Test-Path -LiteralPath $src)) { throw "ケースの設定がない: $src" }
  Copy-Item -LiteralPath $src -Destination $script:ConfigFile -Force
}

# マウスのカーソルを、画面の右下の隅（非アクティブの撮影で前面にするウィンドウの位置）へ移す。 カーソルが
# 閉じるボタンの上にあると、ボタンが強調表示の色で写るため（2026-11-30 の実行）。
function Move-CursorAway {
  $wa = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
  [void][FurlerUi]::SetCursorPos($wa.Right - 70, $wa.Bottom - 40)
}

# 2 つ目の起動で、表示を求める（Furler は、既存のウィンドウを表示して終了する）。 表示と前面化を待つ。
function Show-Furler {
  Move-CursorAway
  $second = Start-Process -FilePath $script:Exe -PassThru
  # 2 つ目の起動は、表示の要求を投稿（PostMessage）して終了する。 表示中のときは、下の待ちがすぐに成立し、後から届く要求で、
  # 閉じた直後のウィンドウが開き直される（2026-12-08 の実行）。 終了を待てば、投稿は済んでいて、この後の入力より先に処理される。
  if (-not $second.WaitForExit(5000)) { Write-Warning '2 つ目の起動が終了しない' }
  $hwnd = Get-FurlerWindow
  $shown = Wait-Until { [FurlerUi]::IsWindowVisible($hwnd) -and ([FurlerUi]::GetForegroundWindow() -eq $hwnd) } 5000
  if (-not $shown) { Write-Warning 'Furler のウィンドウが前面にならなかった。 撮影は続ける（shots.csv の foreground を見る）。' }
}

# Furler を起動し、ウィンドウを表示する。 StartupMs は、起動の後、インデックスの読み込みを待つ時間。
function Start-Furler([int]$StartupMs = 0) {
  Start-Process -FilePath $script:Exe | Out-Null
  $script:Started = $true
  if (-not (Wait-Until { (Get-FurlerWindow) -ne [IntPtr]::Zero } 15000)) { throw 'Furler のウィンドウができない' }
  if ($StartupMs -gt 0) { Start-Sleep -Milliseconds $StartupMs }
  Show-Furler
  Start-Sleep -Milliseconds $script:SettleMs
}

function Hide-Furler {
  $hwnd = Get-FurlerWindow
  if ([FurlerUi]::IsWindowVisible($hwnd) -and ([FurlerUi]::GetForegroundWindow() -eq $hwnd)) {
    [FurlerUi]::Press($VK.Escape, 0)
    [void](Wait-Until { -not [FurlerUi]::IsWindowVisible($hwnd) } 3000)
  }
}

# 表示中に F5 で設定を読み直す（再起動なしの反映の経路を通す）。 前面でなければ、先に表示する。
function Invoke-Reload([int]$WaitMs = 0) {
  $hwnd = Get-FurlerWindow
  if (-not ([FurlerUi]::IsWindowVisible($hwnd) -and ([FurlerUi]::GetForegroundWindow() -eq $hwnd))) { Show-Furler }
  [FurlerUi]::Press($VK.F5, 0)
  Start-Sleep -Milliseconds ([Math]::Max($WaitMs, $script:SettleMs))
}

# キーを 1 つ送る（指定できる修飾キーは Shift だけ。 Ctrl と Alt を伴うキーは、Send-Chord を使う）。
# 引数の名前を $Vk にしない。 PowerShell の変数名は大文字と小文字を区別せず、キーの表 $VK を隠すため
# （Shift の指定が消え、Shift+Home が Home になった。 2026-11-30 の実行）。
function Send-Key([int]$KeyCode, [int]$WithShift = 0) {
  $mod = if ($WithShift) { $VK.Shift } else { 0 }
  [FurlerUi]::Press([uint16]$KeyCode, [uint16]$mod)
  Start-Sleep -Milliseconds 100
}

function Send-Text([string]$Text) {
  [FurlerUi]::TypeText($Text)
  Start-Sleep -Milliseconds $script:SettleMs
}

# 検索語を消す（End、Shift+Home、BackSpace。 Furler は、これらのキーを割り当てず、入力欄に渡す）。
function Clear-Query {
  Send-Key $VK.End
  Send-Key $VK.Home 1
  Send-Key $VK.Back
}

# ウィンドウの見た目の範囲（DWM の枠。 得られなければウィンドウの矩形）の周り 16 画素（96 DPI）を含めて撮る。
# Expect は、想定する前面のウィンドウ（furler か decoy）。 違う場合は警告し、shots.csv に残す。
#   KeepCursor: マウスのカーソルを動かさずに撮る（ボタンを押したまま撮るドラッグの途中。 動かすと、選択が変わるため）。
function Save-Shot([string]$Name, [string]$Expect = 'furler', [switch]$KeepCursor) {
  if (-not $KeepCursor) { Move-CursorAway }
  Start-Sleep -Milliseconds 100
  $hwnd = Get-FurlerWindow
  $r = Get-FurlerRect
  $dpi = [FurlerUi]::GetDpiForWindow($hwnd)
  $m = [int](16 * $dpi / 96)
  $x = $r.Left - $m; $y = $r.Top - $m; $w = $r.Right - $r.Left + 2 * $m; $h = $r.Bottom - $r.Top + 2 * $m
  $fg = [FurlerUi]::GetForegroundWindow()
  # カーソルの位置を残す（閉じるボタンが赤く写る原因が、カーソルの重なりかを、撮影の後に判別するため）。
  $cur = New-Object FurlerUi+POINT
  [void][FurlerUi]::GetCursorPos([ref]$cur)
  $foreground = if ($fg -eq $hwnd) { 'furler' } elseif ($script:Decoy -and $fg -eq $script:Decoy.Handle) { 'decoy' } else { 'other' }
  $bmp = New-Object System.Drawing.Bitmap($w, $h)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  try {
    $g.CopyFromScreen($x, $y, 0, 0, (New-Object System.Drawing.Size($w, $h)))
    $bmp.Save((Join-Path $script:Out "$Name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
  } finally {
    $g.Dispose(); $bmp.Dispose()
  }
  $script:Shots.Add("$Name,$Expect,$foreground,$dpi,$x,$y,$w,$h,$($cur.X),$($cur.Y)")
  if ($foreground -ne $Expect) { Write-Warning "${Name}: 前面のウィンドウが想定（$Expect）と違う（$foreground）" }
}

# Furler の入力欄を、マウスでクリックする（非アクティブから、入力欄のクリックで戻す操作。 2026-12-02 に、この操作の後に
# カーソルが薄く見える不具合があった）。 位置は、クライアント領域の左上から (ClientX, ClientY)（96 DPI の画素）。
# 既定は、入力ボックスの中の、短い検索語の後ろの空いた位置（タイトルバーのない設定を前提にする）。
function Invoke-InputClick([int]$ClientX = 240, [int]$ClientY = 27) {
  $hwnd = Get-FurlerWindow
  $dpi = [FurlerUi]::GetDpiForWindow($hwnd)
  $p = New-Object FurlerUi+POINT
  $p.X = [int]($ClientX * $dpi / 96); $p.Y = [int]($ClientY * $dpi / 96)
  [void][FurlerUi]::ClientToScreen($hwnd, [ref]$p)
  [FurlerUi]::Click($p.X, $p.Y)
  [void](Wait-Until { [FurlerUi]::GetForegroundWindow() -eq $hwnd } 3000)
}

# 入力欄（EDIT）の中を、マウスの左ボタンを押したまま、右端の近くから左端の近くへ動かす（ドラッグでの選択。 右から左へ動かすのは、
# 入力欄の文字が短くても、全体を選ぶため）。 位置は、入力欄の実際の矩形から決める（余白は、ウィンドウを動かす領域のため）。
# 離すのは Stop-InputDrag。 選択できたかを、EM_GETSEL で確かめ、できなければ警告する（操作が効かないまま撮らないため）。
function Start-InputDrag {
  $hwnd = Get-FurlerWindow
  $edit = [FurlerUi]::FindChild($hwnd, 'EDIT')
  if ($edit -eq [IntPtr]::Zero) { throw '入力欄（EDIT）が見つからない' }
  $r = New-Object FurlerUi+RECT
  [void][FurlerUi]::GetWindowRect($edit, [ref]$r)
  $dpi = [FurlerUi]::GetDpiForWindow($hwnd)
  $inset = [int](6 * $dpi / 96)
  $y = [int](($r.Top + $r.Bottom) / 2)
  # 始点は、文字の右（末尾）。 終点は、入力欄の左の外（先頭）。 入力欄の左端から文字が並ぶため、内側を終点にすると、最も近い文字の
  # 境界が末尾になり、選択が空になる（2026-12-02 の実行。 終点が、検索語 `a` の右半分だった）。 ボタンを押している間は、入力欄が
  # マウスを捕まえるため、外へ出ても、選択は先頭まで伸びる。
  $fromX = $r.Right - $inset; $toX = $r.Left - $inset
  # 移動は、入力（SendInput）として送る。 SetCursorPos だけの移動では、ボタンを押したままの選択が起きなかった（2026-12-02 の実行）。
  [FurlerUi]::MoveTo($fromX, $y)
  Start-Sleep -Milliseconds 100
  [FurlerUi]::MouseDown($fromX, $y)
  Start-Sleep -Milliseconds 150
  # 数回に分けて動かし、ボタンを押した間の移動（WM_MOUSEMOVE）を、入力欄に届ける。
  foreach ($i in 1..8) {
    [FurlerUi]::MoveTo([int]($fromX + ($toX - $fromX) * $i / 8), $y)
    Start-Sleep -Milliseconds 50
  }
  $script:DragSelected = [FurlerUi]::HasSelection($edit)
  if (-not $script:DragSelected) { Write-Warning 'ドラッグで、入力欄の文字が選択されなかった（操作が効いていない）' }
}

function Stop-InputDrag {
  [FurlerUi]::MouseUp()
  Start-Sleep -Milliseconds 100
}

# 非アクティブの撮影で前面にする、このスクリプトの小さいウィンドウ（Furler と別のプロセス。 画面の右下の隅）。
function Show-Decoy {
  if (-not $script:Decoy) {
    $f = New-Object System.Windows.Forms.Form
    $f.FormBorderStyle = 'FixedToolWindow'; $f.ShowInTaskbar = $false; $f.StartPosition = 'Manual'
    $f.Size = New-Object System.Drawing.Size(120, 60); $f.Text = 'decoy'
    $wa = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    $f.Location = New-Object System.Drawing.Point(($wa.Right - 130), ($wa.Bottom - 70))
    $f.Show()
    $script:Decoy = $f
  }
  [void][FurlerUi]::SetForegroundWindow($script:Decoy.Handle)
  [System.Windows.Forms.Application]::DoEvents()
  [void](Wait-Until { [FurlerUi]::GetForegroundWindow() -eq $script:Decoy.Handle } 3000)
}

# %LOCALAPPDATA%\Furler の、名前の型に当たるファイルの一覧（名前、大きさ、更新日時）を、files.csv に残す。
#   SubDir: %LOCALAPPDATA%\Furler の下のフォルダー（例: icon_cache）。 省略時は、%LOCALAPPDATA%\Furler の直下。
function Save-FileList([string]$Step, [string]$Pattern, [string]$SubDir = '') {
  $dir = if ($SubDir) { Join-Path $script:LocalDir $SubDir } else { $script:LocalDir }
  $items = @(Get-ChildItem -LiteralPath $dir -Filter $Pattern -File -ErrorAction SilentlyContinue)
  if ($items.Count -eq 0) { $script:Files.Add("$Step,(none),,") }
  foreach ($f in $items) {
    $script:Files.Add("$Step,$($f.Name),$($f.Length),$($f.LastWriteTime.ToString('yyyy-MM-ddTHH:mm:ss.fff'))")
  }
}

# ---- 表示の状態と、中止の記録（verify_actions、verify_keys、verify_window、manual_actions が使う） ----

function Test-FurlerVisible { return [FurlerUi]::IsWindowVisible((Get-FurlerWindow)) }

function Test-FurlerFront {
  $hwnd = Get-FurlerWindow
  return [FurlerUi]::IsWindowVisible($hwnd) -and ([FurlerUi]::GetForegroundWindow() -eq $hwnd)
}

# 位置より後に増えたログの行のうち、ID が Id の行の数。
function Get-IdCount([long]$Offset, [string]$Id) {
  return @(Get-LogIds $Offset @($Id) | Where-Object { $_ -eq $Id }).Count
}

# ウィンドウを閉じてから開き直し、選択を解除して、検索語を入れる。 表示中のまま表示すると、前の入力と選択が残るため、閉じたことを
# 確かめる。 閉じる操作（Esc）は、Furler が前面にあるときだけ送れるため、先に前面にする。 引数入力と実行のモードは、1 回目の Esc で
# 抜ける。 解除の Ctrl+D は、Find-ModifierMethod の後に使える。
function Start-Query([string]$Query) {
  Show-Furler
  Hide-Furler
  Hide-Furler
  if (Test-FurlerVisible) { throw "ウィンドウを閉じられない（検索語 '$Query' の前）" }
  Show-Furler
  Send-Chord 0x44 @($VK.Ctrl)
  Clear-Query
  Send-Text $Query
  Start-Sleep -Milliseconds $script:SettleMs
}

# 中止の理由は、画面の出力だけでは残らないため、記録にも書き、画面を撮る。 catch の中で呼び、呼び出し側が再送出する。
function Save-Abort($ErrorRecord) {
  Set-Content -LiteralPath (Join-Path $script:Out 'abort.txt') -Encoding UTF8 -Value @($ErrorRecord.Exception.Message, $ErrorRecord.ScriptStackTrace)
  try { Save-Shot 'abort' 'furler' } catch { Write-Warning "中止の画面を撮影できない: $($_.Exception.Message)" }
}

# ---- 項目ごとの判定（tests\gui\README.md の「チェックポイント」。 scripts\check_gui_evidence.py が、checks.csv と image_checks.csv を読む） ----

function ConvertTo-CsvField([string]$Value) { '"' + ($Value -replace '"', '""') + '"' }

# スクリプトが測れる項目の判定を残す。 Result は PASS、FAIL、MANUAL（自動で確かめられない。 手作業の手順書で確かめる）のいずれか。
function Add-Check([string]$Id, [string]$Req, [string]$What, [string]$Expect, [string]$Actual, [string]$Result) {
  $script:Checks.Add((@($Id, $Req, $What, $Expect, $Actual, $Result) | ForEach-Object { ConvertTo-CsvField $_ }) -join ',')
  Write-Info "[$Result] $Id $What（期待: $Expect。 実際: $Actual）"
}

# 条件が真なら PASS、偽なら FAIL。
function Test-Check([string]$Id, [string]$Req, [string]$What, [string]$Expect, [string]$Actual, [bool]$Ok) {
  Add-Check $Id $Req $What $Expect $Actual $(if ($Ok) { 'PASS' } else { 'FAIL' })
}

# 画像で確かめる項目を残す（判定は、check_gui_evidence.py が、決まった規則で行う）。
#   Kind: row_delta（一覧の選択行が、ShotA から ShotB で、Expect 行動く。 整数）、same（一覧と状態の領域が、同じ）、diff（異なる）、same_list、diff_list（状態の行を除く）、pitch（1 行の高さ。 Expect は eq:V、ge:V、gt:STEP）。
function Add-ImageCheck([string]$Id, [string]$Req, [string]$What, [string]$Kind, [string]$ShotA, [string]$ShotB, [string]$Expect) {
  $script:ImageChecks.Add((@($Id, $Req, $What, $Kind, $ShotA, $ShotB, $Expect) | ForEach-Object { ConvertTo-CsvField $_ }) -join ',')
}

# 入力欄（EDIT）の文字と、選択の範囲 {開始, 終了}。
function Get-EditWindow { [FurlerUi]::FindChild((Get-FurlerWindow), 'EDIT') }
function Get-Query { [FurlerUi]::GetText((Get-EditWindow)) }
function Test-EditCanUndo { [FurlerUi]::CanUndo((Get-EditWindow)) }
function Get-Selection { [FurlerUi]::GetSelection((Get-EditWindow)) }

# 検索語を消して、入力する。
function Reset-Query([string]$Text) {
  Clear-Query
  Send-Text $Text
}

# 修飾キー（$VK.Ctrl、$VK.Alt、$VK.Shift の配列）を押したまま、キーを送る。 方法は、Find-ModifierMethod が決めた値（$script:ModMethod）。
function Send-Chord([int]$KeyCode, [int[]]$Mods) {
  [FurlerUi]::PressChord([uint16]$KeyCode, [uint16[]]$Mods, [int]$script:ModMethod, 60)
  Start-Sleep -Milliseconds 150
}

# Ctrl の送信が効くかを確かめ、効く方法を決める（Ctrl+A でカーソルが先頭へ動くか。 3 つの方法を順に試す）。 効けば $true。
# 入力欄が、修飾キーなしの割り当てのない設定（既定のキー、Ctrl+A は caret_home）のときに呼ぶ。
function Find-ModifierMethod {
  foreach ($m in 0, 1, 2) {
    $script:ModMethod = $m
    Reset-Query 'abc'
    Send-Chord 0x41 @($VK.Ctrl)
    $s = Get-Selection
    Write-Info ("修飾キーの送信の方法 {0}: 選択 {1},{2}（先頭へ動けば 0,0）" -f $m, $s[0], $s[1])
    if ($s[0] -eq 0 -and $s[1] -eq 0) { return $true }
    Send-Key $VK.End
  }
  $script:ModMethod = -1
  return $false
}

function Test-ModifierWorks { $script:ModMethod -ge 0 }

# furler.log の長さ（位置）。 ある操作の後に増えた行だけを読むために、操作の前に取る。
function Get-LogLength {
  if (Test-Path -LiteralPath $script:LogFile) { return (Get-Item -LiteralPath $script:LogFile).Length }
  return 0
}

# 処理を、失敗したら待って、やり直す（他のアプリケーションが、クリップボードを開いている間は、Set-Clipboard が失敗する。 2026-12-02 の実行）。
# 最後の試行の失敗は、そのまま送出する。
function Invoke-WithRetry([scriptblock]$Action, [int]$Tries = 20) {
  for ($i = 1; $i -le $Tries; $i++) {
    try {
      return (& $Action)
    } catch {
      if ($i -eq $Tries) { throw }
      Start-Sleep -Milliseconds 250
    }
  }
}

# 選択している候補のパスを、クリップボード経由で読む（copy_path。 既定は Ctrl+Shift+C。 アプリケーションは起動しない）。
# 候補がなければ、クリップボードが変わらないため、空文字列。 クリップボードの内容は、上書きされる（元には戻さない）。
# 修飾キーの送信が効く（Find-ModifierMethod が真）ときだけ使う。
function Get-SelectedPathViaClipboard {
  $sentinel = 'furler-test-sentinel'
  Invoke-WithRetry { Set-Clipboard -Value $sentinel }
  Send-Chord 0x43 @($VK.Ctrl, $VK.Shift)
  Start-Sleep -Milliseconds 300
  $text = Invoke-WithRetry { Get-Clipboard -Raw }
  if (($null -eq $text) -or ($text.Trim() -eq $sentinel)) { return '' }
  return $text.Trim()
}

# 位置より後に増えた行の ID（`WARN keys.duplicate ...` の ID）の配列。 Prefix で始まるものだけ。
function Get-LogIds([long]$Offset, [string[]]$Prefix = @('keys.', 'hotkey.')) {
  if (-not (Test-Path -LiteralPath $script:LogFile)) { return @() }
  $bytes = [System.IO.File]::ReadAllBytes($script:LogFile)
  if ($bytes.Length -le $Offset) { return @() }
  $text = [System.Text.Encoding]::UTF8.GetString($bytes, [int]$Offset, $bytes.Length - [int]$Offset)
  $ids = @()
  foreach ($line in ($text -split "`n")) {
    if ($line -match '^\S+\s+(INFO|WARN|ERROR)\s+([a-z0-9_.]+)\s') {
      $id = $Matches[2]
      if (@($Prefix | Where-Object { $id.StartsWith($_) }).Count -gt 0) { $ids += $id }
    }
  }
  return $ids
}

# Furler を終了して、設定を置き、起動し直す（設定の切り替えを、再読み込みでなく、起動で行う。 既定のキーが外れる設定では、F5 で読み直せないため）。
# 起動の後に増えたログの位置を $script:CaseLogStart に残す。
function Restart-Furler([string]$CaseFile, [int]$IndexWaitMs = 2500) {
  Get-Process -Name 'furler' -ErrorAction SilentlyContinue | Stop-Process
  [void](Wait-Until { -not (Get-Process -Name 'furler' -ErrorAction SilentlyContinue) } 5000)
  Set-Case $CaseFile
  $script:CaseLogStart = Get-LogLength
  Start-Furler
  # 起動の直後は、インデックスの作成（走査）が終わっていないことがある。 一覧に項目が出るまで、固定の時間を待つ。
  Start-Sleep -Milliseconds $IndexWaitMs
}

# 手順の開始の時刻（UTC）を、steps.csv に残す。 Furler のログ（UTC の時刻）の行と、手順を対応付けるため。
function Save-Step([string]$Step) {
  $script:Steps.Add("$Step,$([DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ss.fffZ'))")
  Write-Info "[$Step]"
}

# %LOCALAPPDATA%\Furler の項目（ファイルかフォルダー）を消す。 Initialize-UiVerify の LocalPatterns で退避した型に
# 合う名前だけを受け付ける（終わりに、退避した版に戻る）。
function Remove-LocalItem([string]$Name) {
  $matched = @($script:LocalPatterns | Where-Object { $Name -like $_ })
  if ($matched.Count -eq 0) { throw "退避していない項目は消さない: $Name" }
  $path = Join-Path $script:LocalDir $Name
  if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Recurse -Force }
}

# Furler を、保存を伴う終了の経路で終える（ログオフの知らせ WM_ENDSESSION。 履歴、スナップショット、縮小した画像を保存
# して終わる）。 Stop-Process では、終了の時の保存が行われないため。 通知領域のメニューの「終了」と同じ処理（effects::quit）。
function Stop-FurlerGracefully {
  $hwnd = Get-FurlerWindow
  if ($hwnd -eq [IntPtr]::Zero) { throw 'Furler のウィンドウがない' }
  # 0x0016 は WM_ENDSESSION。 wParam 1 は、セッションが終わる（終了の取り消しでない）。
  [void][FurlerUi]::PostMessageW($hwnd, 0x0016, [IntPtr]1, [IntPtr]::Zero)
  if (-not (Wait-Until { -not (Get-Process -Name 'furler' -ErrorAction SilentlyContinue) } 15000)) {
    throw 'Furler が終了しない'
  }
  $script:Started = $false
}

# 画面の座標で、マウスの左ボタンを押したまま動かして離す（ウィンドウの移動など）。
function Invoke-ScreenDrag([int]$FromX, [int]$FromY, [int]$ToX, [int]$ToY) {
  [FurlerUi]::MoveTo($FromX, $FromY)
  Start-Sleep -Milliseconds 100
  [FurlerUi]::MouseDown($FromX, $FromY)
  Start-Sleep -Milliseconds 150
  foreach ($i in 1..8) {
    [FurlerUi]::MoveTo([int]($FromX + ($ToX - $FromX) * $i / 8), [int]($FromY + ($ToY - $FromY) * $i / 8))
    Start-Sleep -Milliseconds 40
  }
  [FurlerUi]::MouseUp()
  Start-Sleep -Milliseconds 300
}

# Furler のクライアント領域の座標（96 DPI の画素）を、画面の座標にする。 負の値は、右端、下端から数える。
function Get-ClientScreenPoint([int]$X, [int]$Y) {
  $hwnd = Get-FurlerWindow
  $dpi = [FurlerUi]::GetDpiForWindow($hwnd)
  $c = New-Object FurlerUi+RECT
  [void][FurlerUi]::GetClientRect($hwnd, [ref]$c)
  $p = New-Object FurlerUi+POINT
  $p.X = if ($X -ge 0) { [int]($X * $dpi / 96) } else { $c.Right + [int]($X * $dpi / 96) }
  $p.Y = if ($Y -ge 0) { [int]($Y * $dpi / 96) } else { $c.Bottom + [int]($Y * $dpi / 96) }
  [void][FurlerUi]::ClientToScreen($hwnd, [ref]$p)
  return $p
}

# Furler のウィンドウの見た目の矩形（DWM の枠。 得られなければウィンドウの矩形）。 9 は DWMWA_EXTENDED_FRAME_BOUNDS。
function Get-FurlerRect {
  $hwnd = Get-FurlerWindow
  $r = New-Object FurlerUi+RECT
  if ([FurlerUi]::DwmGetWindowAttribute($hwnd, 9, [ref]$r, 16) -ne 0) { [void][FurlerUi]::GetWindowRect($hwnd, [ref]$r) }
  return $r
}

# 後始末と記録。 try の finally から呼ぶ（中断しても、撮れた分と記録を残し、設定とファイルを戻す）。
#   Summary: summary.txt に足す行。
function Complete-UiVerify([string[]]$Summary = @()) {
  if ($script:Decoy) { $script:Decoy.Close(); $script:Decoy.Dispose() }
  if ($script:Started) {
    Get-Process -Name 'furler' -ErrorAction SilentlyContinue | Stop-Process
    [void](Wait-Until { -not (Get-Process -Name 'furler' -ErrorAction SilentlyContinue) } 5000)
  }
  if ($script:HadConfig) { Copy-Item -LiteralPath $script:SavedConfig -Destination $script:ConfigFile -Force }
  elseif (Test-Path -LiteralPath $script:ConfigFile) { Remove-Item -LiteralPath $script:ConfigFile }
  foreach ($p in $script:LocalPatterns) {
    foreach ($f in @(Get-ChildItem -LiteralPath $script:LocalDir -Filter $p -ErrorAction SilentlyContinue)) {
      if ($script:LocalBefore -notcontains $f.Name) { Remove-Item -LiteralPath $f.FullName -Recurse -Force }
    }
  }
  foreach ($n in $script:LocalBefore) {
    $dst = Join-Path $script:LocalDir $n
    if (Test-Path -LiteralPath $dst) { Remove-Item -LiteralPath $dst -Recurse -Force }
    Copy-Item -LiteralPath (Join-Path $script:LocalBackup $n) -Destination $script:LocalDir -Recurse
  }
  Set-Content -LiteralPath (Join-Path $script:Out 'shots.csv') -Encoding UTF8 -Value (@('file,expected,foreground,dpi,x,y,width,height,cursor_x,cursor_y') + $script:Shots)
  if ($script:Steps.Count -gt 0) {
    Set-Content -LiteralPath (Join-Path $script:Out 'steps.csv') -Encoding UTF8 -Value (@('step,utc') + $script:Steps)
  }
  if ($script:Checks.Count -gt 0) {
    Set-Content -LiteralPath (Join-Path $script:Out 'checks.csv') -Encoding UTF8 -Value (@('id,requirement,what,expect,actual,result') + $script:Checks)
  }
  if ($script:ImageChecks.Count -gt 0) {
    Set-Content -LiteralPath (Join-Path $script:Out 'image_checks.csv') -Encoding UTF8 -Value (@('id,requirement,what,kind,shot_a,shot_b,expect') + $script:ImageChecks)
  }
  if ($script:Files.Count -gt 0) {
    Set-Content -LiteralPath (Join-Path $script:Out 'files.csv') -Encoding UTF8 -Value (@('step,name,size,modified') + $script:Files)
  }
  $nt = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
  $pz = Get-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize' -ErrorAction SilentlyContinue
  $mismatch = @($script:Shots | Where-Object { $p = $_.Split(','); $p[1] -ne $p[2] }).Count
  # 試験のモニターの情報。 Furler は、表示の開始時に、前面のウィンドウ（スクリプトを実行したコンソール）のあるモニターに出る。
  # 撮影の DPI（Furler のウィンドウの DPI）は shots.csv の dpi 列。 判定（check_gui_evidence.py）は、これで寸法を換算する。
  $shotDpis = @($script:Shots | ForEach-Object { $_.Split(',')[3] } | Select-Object -Unique)
  $screens = [System.Windows.Forms.Screen]::AllScreens
  $monitorLines = @("shot_dpi: $($shotDpis -join ' ')", "monitors: $($screens.Length)") +
    @($screens | ForEach-Object { "monitor: $($_.Bounds.X),$($_.Bounds.Y) $($_.Bounds.Width)x$($_.Bounds.Height) primary=$($_.Primary)" })
  Set-Content -LiteralPath (Join-Path $script:Out 'summary.txt') -Encoding UTF8 -Value (@(
      "os_build: $($nt.CurrentBuildNumber).$($nt.UBR)",
      "display_version: $($nt.DisplayVersion)",
      "apps_use_light_theme: $($pz.AppsUseLightTheme)",
      "enable_transparency: $($pz.EnableTransparency)",
      "high_contrast: $([System.Windows.Forms.SystemInformation]::HighContrast)",
      "settle_ms: $($script:SettleMs)",
      "shots: $($script:Shots.Count)",
      "foreground_mismatch: $mismatch"
    ) + $monitorLines + $Summary)
  if (Test-Path -LiteralPath $script:LogFile) {
    $bytes = [System.IO.File]::ReadAllBytes($script:LogFile)
    if ($bytes.Length -gt $script:LogStart) {
      $text = [System.Text.Encoding]::UTF8.GetString($bytes, [int]$script:LogStart, $bytes.Length - [int]$script:LogStart)
      Set-Content -LiteralPath (Join-Path $script:Out 'furler_log.txt') -Encoding UTF8 -Value $text
    }
  }
  Write-Info "記録: $($script:Out)（撮影 $($script:Shots.Count) 枚、前面の不一致 $mismatch 件）"
}
