<#
  モニターの番号（表示デバイスの名前 \\.\DISPLAYn）と、Windows の設定アプリの「識別」の番号が、一致するかを確かめる
  （仕様 window-placement の未確認事項。 設計: docs/specs/window-placement/）。 読み取りだけを行い、Windows の設定を変えない。

  目的: 次の 3 つを確かめる。
        1. 表示デバイスの名前の番号 n が、設定アプリの「ディスプレイ > 識別」で各モニターに出る番号と同じか
        2. 番号 1（\\.\DISPLAY1）が、主モニターか
        3. EnumDisplayMonitors の列挙の順が、番号の順と同じか（異なれば、列挙の順で番号を決めてはいけない）
  使い方: powershell -ExecutionPolicy Bypass -File tests\gui\probe_monitors.ps1 [-Identify]
          -Identify: 各モニターに、表示デバイスの名前の番号を、4 秒間、大きく表示する。
                     同時に、設定アプリの「システム > ディスプレイ > 識別」を押して、表示される番号と見比べる。
          モニターを 2 台以上つないだ状態で実行する。 可能なら、主モニターを切り替えた後（設定アプリの
          「これをメイン ディスプレイにする」）にも、もう一度実行する。 変えた設定は、終わりに、元へ戻す。
  記録: dist\verify\monitors\<日時>\monitors.csv（列: enum_order,device,primary,left,top,width,height,work_left,work_top,work_width,work_height）。
        ユーザー名、PC 名、モニターの機器の識別子は、書かない。
  結果の渡し方: 「識別」で見えた番号と、このスクリプトが出した device の対応を、利用者が Claude に伝える。
  依存: Windows PowerShell 5.1 以降。 管理者の権限は要らない。
  ※ Claude の環境（Linux）に PowerShell がなく、動作は未確認。 不具合があれば、画面の出力を知らせてほしい。
#>
[CmdletBinding()]
param([switch]$Identify)

$ErrorActionPreference = 'Stop'
$ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$stamp = Get-Date -Format 'yyyyMMdd_HHmmss'
$outDir = Join-Path $ProjectDir "dist\verify\monitors\$stamp"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

public static class MonProbe {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int left, top, right, bottom; }
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  public struct MONITORINFOEX {
    public int cbSize; public RECT rcMonitor; public RECT rcWork; public uint dwFlags;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string szDevice;
  }
  delegate bool MonitorEnumProc(IntPtr h, IntPtr dc, ref RECT r, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumDisplayMonitors(IntPtr dc, IntPtr clip, MonitorEnumProc proc, IntPtr data);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool GetMonitorInfo(IntPtr h, ref MONITORINFOEX mi);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();

  // EnumDisplayMonitors の列挙の順に、情報を返す。
  public static List<MONITORINFOEX> List() {
    var list = new List<MONITORINFOEX>();
    EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, delegate (IntPtr h, IntPtr dc, ref RECT r, IntPtr d) {
      var mi = new MONITORINFOEX(); mi.cbSize = Marshal.SizeOf(typeof(MONITORINFOEX));
      if (GetMonitorInfo(h, ref mi)) list.Add(mi);
      return true;
    }, IntPtr.Zero);
    return list;
  }
}
'@

# 画素の値を、拡大率に左右されずに得る（DPI 非対応のままだと、仮想化された座標になる）。
[void][MonProbe]::SetProcessDPIAware()
$mons = [MonProbe]::List()
if ($mons.Count -eq 0) { throw 'モニターの情報を得られませんでした。' }

$rows = @()
$i = 0
foreach ($m in $mons) {
  $i++
  $rows += [pscustomobject]@{
    enum_order  = $i
    device      = $m.szDevice
    primary     = [bool]($m.dwFlags -band 1)
    left        = $m.rcMonitor.left
    top         = $m.rcMonitor.top
    width       = $m.rcMonitor.right - $m.rcMonitor.left
    height      = $m.rcMonitor.bottom - $m.rcMonitor.top
    work_left   = $m.rcWork.left
    work_top    = $m.rcWork.top
    work_width  = $m.rcWork.right - $m.rcWork.left
    work_height = $m.rcWork.bottom - $m.rcWork.top
  }
}
$rows | Export-Csv -Path (Join-Path $outDir 'monitors.csv') -NoTypeInformation -Encoding UTF8
$rows | Format-Table -AutoSize | Out-String | Write-Host
Write-Host ("記録: " + $outDir)

if ($Identify) {
  $forms = @()
  foreach ($r in $rows) {
    $f = New-Object System.Windows.Forms.Form
    $f.FormBorderStyle = 'None'; $f.StartPosition = 'Manual'; $f.TopMost = $true; $f.ShowInTaskbar = $false
    $f.BackColor = [System.Drawing.Color]::FromArgb(30, 60, 140)
    # 引数は、変数に取ってから渡す（`New-Object T($a + 1, $b + 1)` は、カンマが + より優先され、配列の加算になる）。
    $bx = [int]$r.left + 40
    $by = [int]$r.top + 40
    $f.Bounds = New-Object System.Drawing.Rectangle -ArgumentList $bx, $by, 700, 260
    $l = New-Object System.Windows.Forms.Label
    $l.Dock = 'Fill'; $l.ForeColor = [System.Drawing.Color]::White; $l.TextAlign = 'MiddleCenter'
    $l.Font = New-Object System.Drawing.Font('Segoe UI', 28)
    $l.Text = ($r.device + "`r`nprimary=" + $r.primary + "  enum_order=" + $r.enum_order)
    $f.Controls.Add($l)
    $f.Show()
    $forms += $f
  }
  $until = (Get-Date).AddSeconds(4)
  while ((Get-Date) -lt $until) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 50 }
  foreach ($f in $forms) { $f.Close() }
}
