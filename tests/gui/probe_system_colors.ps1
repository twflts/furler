<#
  Windows の色の取得値を、読み取るだけで記録する（Furler の選択行の色を、Windows の色に追従させる設計の入力。
  調査: `docs/research/color_options_and_log_warn.md`）。

  目的: 次の 4 つの取得元が、設定アプリの「個人用設定 > 色」の変更に、どう追従するかを確かめる。
        1. GetSysColor（COLOR_HIGHLIGHT など。 文字の選択色の候補）
        2. DwmGetColorizationColor（アクセントカラーの取得の候補。 Furler は dwmapi を System32 から読み込み済み）
        3. レジストリ（HKCU の DWM、Explorer\Accent、Themes\Personalize。 値は、公式の文書で確認できていない）
        4. UISettings（WinRT。 Windows PowerShell 5.1 だけ。 アクセントの基準値として比べる）
        5. uxtheme（OpenThemeData、GetThemeColor、GetThemeSysColor。 ダーク用のテーマのクラスが、ダークの色を返すかを調べる）
        6. uxtheme の未公開の関数（序数 95、96、98、132、138。 Immersive 色。 ライトとダークの両方の名前の色が取れるかを調べる）
  使い方: powershell -ExecutionPolicy Bypass -File tests\gui\probe_system_colors.ps1 -Label <名前>
          3 回、実行する。 実行の間に、利用者が、設定アプリで手作業で変える（このスクリプトは、Windows の設定を変えない）。
            1 回目: -Label a_current        （いまの設定のまま）
            2 回目: -Label b_accent_changed （「アクセント カラー」を、別の色に変えた後）
            3 回目: -Label c_prevalence     （さらに、「スタート メニューとタスク バーにアクセント カラーを表示」と
                                             「タイトル バーとウィンドウの境界線にアクセント カラーを表示」の
                                             オンとオフを切り替えた後）
          変えた設定は、終わりに、元へ戻す。
          ダークとライトの比較（ダークの配色の取得元を調べる。 設計: docs/specs/ui/design.md「要件 15」の後続の検討）:
            4 回目: -Label light_apps  （「アプリのモード」がライトのとき）
            5 回目: -Label dark_apps   （設定アプリの「個人用設定 > 色 > モードを選ぶ」で、ダークに変えた後。 終わりに、元へ戻す）
  記録: dist\verify\colors\<日時>_<Label>\colors.csv（列: source,name,raw,rgb,note）。 ユーザー名、PC 名は、書かない。
  依存: Windows PowerShell 5.1 以降。 管理者の権限は要らない。 UISettings は、5.1 だけで取得する（7 では、「unsupported」と記録する）。
  ※ Claude の環境（Linux）に PowerShell がなく、動作は未確認。 不具合があれば、画面の出力を知らせてほしい。
#>
[CmdletBinding()]
param(
  [Parameter(Mandatory = $true)][ValidatePattern('^[A-Za-z0-9_-]+$')][string]$Label
)

$ErrorActionPreference = 'Stop'
$rows = New-Object System.Collections.Generic.List[object]

function Add-Row([string]$Source, [string]$Name, [string]$Raw, [string]$Rgb, [string]$Note) {
  $rows.Add([pscustomobject]@{ source = $Source; name = $Name; raw = $Raw; rgb = $Rgb; note = $Note })
}

# 符号つきの 32 ビット整数を、符号なしにする（レジストリの DWORD は、0x80000000 以上で負になる）。
function ConvertTo-UInt32([int]$Value) {
  return [BitConverter]::ToUInt32([BitConverter]::GetBytes($Value), 0)
}

# COLORREF（0x00BBGGRR）を #RRGGBB にする。
function Format-ColorRef([uint32]$V) {
  return ('#{0:X2}{1:X2}{2:X2}' -f ($V -band 0xFF), (($V -shr 8) -band 0xFF), (($V -shr 16) -band 0xFF))
}

# 0xAARRGGBB を #RRGGBB にする。
function Format-Argb([uint32]$V) {
  return ('#{0:X2}{1:X2}{2:X2}' -f (($V -shr 16) -band 0xFF), (($V -shr 8) -band 0xFF), ($V -band 0xFF))
}

# 0xAABBGGRR を #RRGGBB にする。
function Format-Abgr([uint32]$V) {
  return ('#{0:X2}{1:X2}{2:X2}' -f ($V -band 0xFF), (($V -shr 8) -band 0xFF), (($V -shr 16) -band 0xFF))
}

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class ColorProbeNative {
    [DllImport("user32.dll")] public static extern uint GetSysColor(int index);
    [DllImport("dwmapi.dll")] public static extern int DwmGetColorizationColor(out uint color, out bool opaqueBlend);
    [DllImport("uxtheme.dll", CharSet = CharSet.Unicode)] public static extern IntPtr OpenThemeData(IntPtr hwnd, string classList);
    [DllImport("uxtheme.dll")] public static extern int CloseThemeData(IntPtr theme);
    [DllImport("uxtheme.dll")] public static extern int GetThemeColor(IntPtr theme, int part, int state, int prop, out uint color);
    [DllImport("uxtheme.dll")] public static extern uint GetThemeSysColor(IntPtr theme, int colorId);
}
'@

# 0. 環境（個人を特定する情報は、書かない）
$ver = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
Add-Row 'env' 'windows_build' ([string]$ver.CurrentBuild) '' ('DisplayVersion=' + [string]$ver.DisplayVersion)
Add-Row 'env' 'powershell' ([string]$PSVersionTable.PSVersion) '' ''

# 1. GetSysColor
$sys = [ordered]@{
  COLOR_WINDOW = 5; COLOR_WINDOWTEXT = 8; COLOR_BTNFACE = 15; COLOR_HIGHLIGHT = 13
  COLOR_HIGHLIGHTTEXT = 14; COLOR_GRAYTEXT = 17; COLOR_HOTLIGHT = 26
  COLOR_MENU = 4; COLOR_WINDOWFRAME = 6; COLOR_BTNTEXT = 18; COLOR_BTNSHADOW = 16
  COLOR_3DDKSHADOW = 21; COLOR_INFOBK = 24; COLOR_MENUHILIGHT = 29
}
foreach ($k in $sys.Keys) {
  $v = [ColorProbeNative]::GetSysColor([int]$sys[$k])
  Add-Row 'GetSysColor' $k ('0x{0:X8}' -f $v) (Format-ColorRef $v) 'COLORREF 0x00BBGGRR'
}

# 2. DwmGetColorizationColor
try {
  $c = [uint32]0
  $opaque = $false
  $hr = [ColorProbeNative]::DwmGetColorizationColor([ref]$c, [ref]$opaque)
  if ($hr -eq 0) {
    Add-Row 'Dwm' 'DwmGetColorizationColor' ('0x{0:X8}' -f $c) (Format-Argb $c) ('0xAARRGGBB; opaque_blend=' + $opaque)
  } else {
    Add-Row 'Dwm' 'DwmGetColorizationColor' ('hresult=0x{0:X8}' -f $hr) '' 'failed'
  }
} catch {
  Add-Row 'Dwm' 'DwmGetColorizationColor' 'exception' '' $_.Exception.Message
}

# 3. レジストリ（読み取りだけ）
$regs = @(
  @{ Path = 'HKCU:\Software\Microsoft\Windows\DWM'; Names = @('AccentColor', 'ColorizationColor', 'ColorizationAfterglow'); Kind = 'abgr' }
  @{ Path = 'HKCU:\Software\Microsoft\Windows\DWM'; Names = @('ColorizationColorBalance', 'ColorPrevalence'); Kind = 'plain' }
  @{ Path = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent'; Names = @('AccentColorMenu', 'StartColorMenu'); Kind = 'abgr' }
  @{ Path = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'; Names = @('AppsUseLightTheme', 'SystemUsesLightTheme', 'ColorPrevalence', 'EnableTransparency'); Kind = 'plain' }
)
foreach ($r in $regs) {
  foreach ($n in $r.Names) {
    $key = ($r.Path -replace '^HKCU:\\', 'HKCU\') + '\' + $n
    try {
      $item = Get-ItemProperty -LiteralPath $r.Path -Name $n -ErrorAction Stop
      $raw = $item.$n
      if ($r.Kind -eq 'abgr') {
        $u = ConvertTo-UInt32 ([int]$raw)
        Add-Row 'registry' $key ('0x{0:X8}' -f $u) (Format-Abgr $u) 'as 0xAABBGGRR (ColorizationColor and Afterglow are probably 0xAARRGGBB; compare)'
        Add-Row 'registry' ($key + ' (as argb)') ('0x{0:X8}' -f $u) (Format-Argb $u) 'as 0xAARRGGBB'
      } else {
        Add-Row 'registry' $key ([string]$raw) '' ''
      }
    } catch {
      Add-Row 'registry' $key 'missing' '' ''
    }
  }
}
try {
  $pal = (Get-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent' -Name 'AccentPalette' -ErrorAction Stop).AccentPalette
  for ($i = 0; ($i + 3) -lt $pal.Length; $i += 4) {
    $rgb = '#{0:X2}{1:X2}{2:X2}' -f $pal[$i], $pal[$i + 1], $pal[$i + 2]
    Add-Row 'registry' ('Explorer\Accent\AccentPalette[' + ($i / 4) + ']') '' $rgb ('bytes R,G,B,A; A=' + $pal[$i + 3])
  }
} catch {
  Add-Row 'registry' 'Explorer\Accent\AccentPalette' 'missing' '' ''
}

# 4. UISettings（Windows PowerShell 5.1 の WinRT の投影）
try {
  $uiType = [Windows.UI.ViewManagement.UISettings, Windows.UI.ViewManagement, ContentType = WindowsRuntime]
  $colorType = [Windows.UI.ViewManagement.UIColorType, Windows.UI.ViewManagement, ContentType = WindowsRuntime]
  $ui = [Activator]::CreateInstance($uiType)
  foreach ($n in @('Accent', 'AccentDark1', 'AccentDark2', 'AccentDark3', 'AccentLight1', 'AccentLight2', 'AccentLight3', 'Background', 'Foreground')) {
    $col = $ui.GetColorValue([Enum]::Parse($colorType, $n))
    Add-Row 'UISettings' $n '' ('#{0:X2}{1:X2}{2:X2}' -f $col.R, $col.G, $col.B) ('A=' + $col.A)
  }
} catch {
  Add-Row 'UISettings' 'GetColorValue' 'unsupported' '' $_.Exception.Message
}

# 4b. uxtheme（テーマのクラスごとの色。 読み取りだけ。 クラスが開けないときは、open_failed と記録する）
#     定数: LVP_LISTITEM=1、LISS_NORMAL=1、LISS_HOT=2、LISS_SELECTED=3、LISS_SELECTEDNOTFOCUS=5、
#           TMT_BORDERCOLOR=3801、TMT_FILLCOLOR=3802、TMT_TEXTCOLOR=3803（windows-sys 0.61.2 の定義と一致）
$themeClasses = @(
  'Explorer::ListView', 'ItemsView::ListView', 'DarkMode_Explorer::ListView', 'DarkMode_ItemsView::ListView',
  'Edit', 'DarkMode_CFD::Edit', 'DarkMode_Explorer::Edit',
  'TaskDialog', 'DarkMode_Explorer::TaskDialog', 'Listbox', 'DarkMode_Explorer::Listbox'
)
$themeSysColors = [ordered]@{ COLOR_WINDOW = 5; COLOR_WINDOWTEXT = 8; COLOR_HIGHLIGHT = 13; COLOR_HIGHLIGHTTEXT = 14; COLOR_BTNFACE = 15; COLOR_GRAYTEXT = 17 }
$themeProps = [ordered]@{ TMT_BORDERCOLOR = 3801; TMT_FILLCOLOR = 3802; TMT_TEXTCOLOR = 3803 }
# TDLG_PRIMARYPANEL=1、TDLG_MAININSTRUCTIONPANE=2、TDLG_CONTENTPANE=4、TDLG_SECONDARYPANEL=8（TaskDialog）、LBCP_ITEM=5（Listbox）
$themeStates = @(@(0, 0), @(1, 0), @(1, 1), @(1, 2), @(1, 3), @(1, 5), @(2, 0), @(4, 0), @(8, 0), @(5, 1), @(5, 3))
foreach ($cls in $themeClasses) {
  try {
    $h = [ColorProbeNative]::OpenThemeData([IntPtr]::Zero, $cls)
    if ($h -eq [IntPtr]::Zero) {
      Add-Row 'uxtheme' $cls 'open_failed' '' 'OpenThemeData returned NULL'
      continue
    }
    foreach ($k in $themeSysColors.Keys) {
      $v = [ColorProbeNative]::GetThemeSysColor($h, [int]$themeSysColors[$k])
      Add-Row 'uxtheme' ($cls + ' ' + $k) ('0x{0:X8}' -f $v) (Format-ColorRef $v) 'GetThemeSysColor'
    }
    foreach ($ps in $themeStates) {
      foreach ($k in $themeProps.Keys) {
        $c = [uint32]0
        $hr = [ColorProbeNative]::GetThemeColor($h, $ps[0], $ps[1], [int]$themeProps[$k], [ref]$c)
        $name = $cls + ' part=' + $ps[0] + ' state=' + $ps[1] + ' ' + $k
        if ($hr -eq 0) {
          Add-Row 'uxtheme' $name ('0x{0:X8}' -f $c) (Format-ColorRef $c) 'GetThemeColor'
        } else {
          Add-Row 'uxtheme' $name ('hresult=0x{0:X8}' -f $hr) '' 'GetThemeColor failed (property not defined)'
        }
      }
    }
    [void][ColorProbeNative]::CloseThemeData($h)
  } catch {
    Add-Row 'uxtheme' $cls 'exception' '' $_.Exception.Message
  }
}

# 4c. uxtheme の未公開の関数（序数。 公式の文書がない。 読み取りだけ。 関数がない、または失敗したときは、記録する）
#     95 GetImmersiveColorFromColorSetEx、96 GetImmersiveColorTypeFromName、98 GetImmersiveUserColorSetPreference、
#     132 ShouldAppsUseDarkMode、138 ShouldSystemUseDarkMode。 名前に DarkTheme と LightTheme を付けた色は、現在のモードによらず、
#     両方の値を返すと考えている（未確認）。 色の値は 0xAABBGGRR と考えている（未確認。 raw も残す）。
try {
  Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class ImmersiveProbe {
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern IntPtr LoadLibraryW(string name);
    [DllImport("kernel32.dll")] static extern IntPtr GetProcAddress(IntPtr module, IntPtr ordinal);

    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate uint ColorFn(uint set, int type, int ignoreHighContrast, uint cacheMode);
    [UnmanagedFunctionPointer(CallingConvention.StdCall, CharSet = CharSet.Unicode)] delegate int NameFn([MarshalAs(UnmanagedType.LPWStr)] string name);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int PreferenceFn(int forceCheckRegistry, int skipCheckOnFail);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int BoolFn();

    static IntPtr module = LoadLibraryW("uxtheme.dll");

    static Delegate Find(int ordinal, Type type) {
        IntPtr p = GetProcAddress(module, (IntPtr)ordinal);
        if (p == IntPtr.Zero) { return null; }
        return Marshal.GetDelegateForFunctionPointer(p, type);
    }

    public static string UserSet() {
        PreferenceFn f = Find(98, typeof(PreferenceFn)) as PreferenceFn;
        if (f == null) { return "missing"; }
        return f(0, 0).ToString();
    }

    public static string DarkFlag(int ordinal) {
        BoolFn f = Find(ordinal, typeof(BoolFn)) as BoolFn;
        if (f == null) { return "missing"; }
        return (f() & 0xFF).ToString();
    }

    // 戻り値: 色（0xAABBGGRR）の 16 進数、または、理由。
    public static string Color(string name, uint set) {
        NameFn n = Find(96, typeof(NameFn)) as NameFn;
        ColorFn c = Find(95, typeof(ColorFn)) as ColorFn;
        if (n == null || c == null) { return "missing"; }
        int type = n(name);
        if (type == -1) { return "unknown_name"; }
        return c(set, type, 0, 0).ToString("X8");
    }
}
'@
  Add-Row 'immersive' 'ShouldAppsUseDarkMode (132)' ([ImmersiveProbe]::DarkFlag(132)) '' '0 or 1'
  Add-Row 'immersive' 'ShouldSystemUseDarkMode (138)' ([ImmersiveProbe]::DarkFlag(138)) '' '0 or 1'
  $userSet = [ImmersiveProbe]::UserSet()
  Add-Row 'immersive' 'GetImmersiveUserColorSetPreference (98)' $userSet '' 'color set index'
  $setIndex = 0
  if ($userSet -match '^-?\d+$') { $setIndex = [uint32]([int]$userSet -band 0x7FFFFFFF) }
  $immersiveNames = @(
    'ImmersiveApplicationBackground', 'ImmersiveApplicationBackgroundDarkTheme', 'ImmersiveApplicationBackgroundLightTheme',
    'ImmersiveApplicationText', 'ImmersiveApplicationTextDarkTheme', 'ImmersiveApplicationTextLightTheme',
    'ImmersiveSystemBackground', 'ImmersiveSystemBackgroundDarkTheme', 'ImmersiveSystemBackgroundLightTheme',
    'ImmersiveSystemText', 'ImmersiveSystemTextDarkTheme', 'ImmersiveSystemTextLightTheme'
  )
  foreach ($n in $immersiveNames) {
    $r = [ImmersiveProbe]::Color($n, [uint32]$setIndex)
    if ($r -match '^[0-9A-F]{8}$') {
      $v = [Convert]::ToUInt32($r, 16)
      Add-Row 'immersive' $n ('0x' + $r) (Format-Abgr $v) 'as 0xAABBGGRR; compare with the app mode'
    } else {
      Add-Row 'immersive' $n $r '' 'GetImmersiveColorFromColorSetEx'
    }
  }
} catch {
  Add-Row 'immersive' 'uxtheme ordinals' 'exception' '' $_.Exception.Message
}

# 5. ハイ コントラスト
try {
  Add-Type -AssemblyName PresentationFramework
  Add-Row 'env' 'high_contrast' ([string][System.Windows.SystemParameters]::HighContrast) '' ''
} catch {
  Add-Row 'env' 'high_contrast' 'unknown' '' $_.Exception.Message
}

$projectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$outDir = Join-Path $projectDir ('dist\verify\colors\' + (Get-Date -Format 'yyyyMMdd_HHmmss') + '_' + $Label)
[void](New-Item -ItemType Directory -Path $outDir -Force)
$csv = Join-Path $outDir 'colors.csv'
$rows | Export-Csv -LiteralPath $csv -NoTypeInformation -Encoding UTF8
$rows | Format-Table -AutoSize | Out-String -Width 200 | Write-Host
Write-Host ('記録: ' + $csv)
