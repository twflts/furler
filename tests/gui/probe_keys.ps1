<#
  押したキーの仮想キーコードを記録する（キー割り当ての表記 `vk:0xNN` を決めるための補助）。

  目的: 日本語配列などのキーボードで、記号のキー（\ ¥ ろ : ; ^ @ [ ]）、無変換、変換、半角/全角、CapsLock が、どの仮想キーコードに
        なるかを調べる。 Furler の設計書（docs/specs/keybindings-modes/design.md「実機で未確認の事項」）に結果を反映する。
  使い方: powershell -ExecutionPolicy Bypass -File tests\gui\probe_keys.ps1
          小さなウィンドウが開く。 調べたいキーを 1 つずつ押す。 IME のオンとオフの両方で押す（切り替えは、利用者が行う）。
          ウィンドウを閉じると、dist\verify\key_probe\<日時>.csv に保存する。
  記録: vk は WM_KEYDOWN の wParam。 IME が処理したキーは vk が 229（VK_PROCESSKEY）になるため、ImmGetVirtualKey の値を
        orig_vk に残す。 scan はスキャン コード、ext は拡張キーの印、mods は押していた修飾キー。 繰り返しの押下は記録しない。
  依存: Windows PowerShell 5.1 以降（System.Windows.Forms）。 キー入力は送らず、Windows の設定も変えない。
  ※ Claude の環境（Linux）に PowerShell がなく、動作は未確認。 不具合があれば、画面の出力を知らせてほしい。
#>

Add-Type -AssemblyName System.Windows.Forms
Add-Type -ReferencedAssemblies System.Windows.Forms -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Windows.Forms;

public class KeyProbeFilter : IMessageFilter {
    [DllImport("imm32.dll")] static extern uint ImmGetVirtualKey(IntPtr hwnd);
    public Action<string> OnRow;

    public bool PreFilterMessage(ref Message m) {
        bool down = m.Msg == 0x100 || m.Msg == 0x104;
        bool up = m.Msg == 0x101 || m.Msg == 0x105;
        if (!down && !up) { return false; }
        long lp = m.LParam.ToInt64();
        if (down && ((lp >> 30) & 1) != 0) { return false; }   // 自動の繰り返し
        int vk = (int)m.WParam.ToInt64();
        uint orig = vk == 0xE5 ? ImmGetVirtualKey(m.HWnd) : (uint)vk;
        int scan = (int)((lp >> 16) & 0xFF);
        int ext = (int)((lp >> 24) & 1);
        string mods = Control.ModifierKeys.ToString().Replace(", ", "+");
        if (OnRow != null) {
            OnRow(string.Format("{0},{1},{2},0x{3:X2},0x{4:X2},0x{5:X2},{6},{7}",
                DateTime.Now.ToString("HH:mm:ss.fff"), down ? "down" : "up", vk, vk, orig, scan, ext, mods));
        }
        return false;
    }
}
'@

$projectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$outDir = Join-Path $projectDir 'dist\verify\key_probe'
[void](New-Item -ItemType Directory -Path $outDir -Force)
$outFile = Join-Path $outDir ((Get-Date -Format 'yyyyMMdd_HHmmss') + '.csv')
$layout = [System.Windows.Forms.InputLanguage]::CurrentInputLanguage.Culture.Name
$header = 'time,event,vk,vk_hex,orig_vk_hex,scan_hex,ext,mods'
$rows = New-Object System.Collections.Generic.List[string]
$rows.Add("# input_language: $layout")
$rows.Add($header)

$form = New-Object System.Windows.Forms.Form
$form.Text = 'キーの記録（閉じると保存する）'
$form.Width = 760; $form.Height = 480; $form.StartPosition = 'CenterScreen'
$box = New-Object System.Windows.Forms.TextBox
$box.Multiline = $true; $box.ReadOnly = $true; $box.ScrollBars = 'Vertical'; $box.Dock = 'Fill'
$box.Font = New-Object System.Drawing.Font('Consolas', 10)
$box.Text = ($header + "`r`n")
$form.Controls.Add($box)

$filter = New-Object KeyProbeFilter
$filter.OnRow = [Action[string]]{
  param($row)
  $rows.Add($row)
  $box.AppendText($row + "`r`n")
}
[System.Windows.Forms.Application]::AddMessageFilter($filter)
try {
  [void]$form.ShowDialog()
} finally {
  [System.Windows.Forms.Application]::RemoveMessageFilter($filter)
  [System.IO.File]::WriteAllLines($outFile, $rows, (New-Object System.Text.UTF8Encoding($true)))
  Write-Host "記録: $outFile（$($rows.Count - 2) 行）"
}
