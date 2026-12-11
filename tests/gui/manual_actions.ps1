<#
.SYNOPSIS
  actions の実機の確認のうち、手作業の項目（要件 2.1、2.3、4.1、5.8、5.9）の準備と記録をする。 クリップボードの失敗（6.8）は自動で判定する。

.DESCRIPTION
  試験データ（%TEMP%\furler-v2\m。 フォルダー、テキスト、画像、リンク先のないショートカット）と専用の設定を用意して Furler を起動し、
  項目ごとに操作と期待を表示する。 利用者は、Furler で操作し、このコンソールに戻って、結果を y、n、s で入力する。
  結果は checks.csv に残る。 python3 scripts\check_gui_evidence.py <出力先> で集計する。
  終わりに、設定、インデックスの保存、履歴を元に戻し、試験データを消す。 開いたアプリケーションは、利用者が閉じる。

  Furler の呼び出しは Win+A（または Win+Ctrl+I）。 4.1 では、既定のブラウザーで https://example.com を開く。
  5.8 は、管理者のアカウントで確認の画面が出る場合に確かめる。 出ない場合は s を入力する。
  Windows の設定は変えない。 実行中、クリップボードの内容が上書きされる。
  実行の前に、通知領域のアイコンから Furler を終了する。 結果は dist\verify\actions_manual\<日時>[_<Label>]\ に出る。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 不具合があれば、画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  入力の後に待つ時間（ミリ秒）。 既定 800。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(100, 10000)][int]$SettleMs = 800
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')
Add-Type -Namespace FurlerTest -Name Clip -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool OpenClipboard(IntPtr h);
[DllImport("user32.dll")] public static extern bool CloseClipboard();
'@

$Base = Join-Path (Join-Path $env:TEMP 'furler-v2') 'm'
$Items = Join-Path $Base 'items'

function New-ManualData {
  if (Test-Path -LiteralPath $Base) { Remove-Item -LiteralPath $Base -Recurse -Force }
  $missing = Join-Path $Base 'missing'
  New-Item -ItemType Directory -Force -Path (Join-Path $Items 'furler_m_folder'), $missing | Out-Null
  Set-Content -LiteralPath (Join-Path $Items 'furler_m_folder\inside.txt') -Value 'inside'
  Set-Content -LiteralPath (Join-Path $Items 'furler_m_text.txt') -Value 'furler manual check'
  $bmp = New-Object System.Drawing.Bitmap(64, 64)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.Clear([System.Drawing.Color]::SteelBlue)
  $g.Dispose()
  $bmp.Save((Join-Path $Items 'furler_m_image.png'), [System.Drawing.Imaging.ImageFormat]::Png)
  $bmp.Dispose()
  # ショートカットは、リンク先がある状態で保存してから、リンク先を消す（リンク先のパスが、ファイルに書かれる）。
  $target = Join-Path $missing 'furler_m_none.exe'
  Set-Content -LiteralPath $target -Value 'x'
  $lnk = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $Items 'furler_m_broken.lnk'))
  $lnk.TargetPath = $target
  $lnk.Save()
  Remove-Item -LiteralPath $target -Force
}

# 操作と期待を表示して、利用者の回答を記録する。 LogPrefix を指定すると、回答の間に、その接頭辞の ID のログが出ていないことも確かめる。
function Request-Result([string]$Id, [string]$Req, [string]$What, [string[]]$Steps, [string]$Expect, [string]$LogPrefix = '') {
  Write-Host ''
  Write-Host "== $Id  $What"
  foreach ($s in $Steps) { Write-Host "   - $s" }
  Write-Host "   期待: $Expect"
  $before = Get-LogLength
  $answer = ''
  while ($answer -notmatch '^[yns]$') { $answer = (Read-Host '   結果（y: 期待どおり / n: 違う / s: 実施できない）').Trim().ToLower() }
  $actual = "利用者の回答: $answer"
  if ($answer -eq 'n') { $actual += "（$(Read-Host '   違った点')）" }
  $result = switch ($answer) { 'y' { 'PASS' } 'n' { 'FAIL' } default { 'MANUAL' } }
  if ($LogPrefix -and ($answer -ne 's')) {
    $ids = @(Get-LogIds $before @($LogPrefix))
    $actual += "。 ログの $LogPrefix* は $($ids.Count) 件"
    if ($ids.Count -gt 0) { $result = 'FAIL' }
  }
  Add-Check $Id $Req $What $Expect $actual $result
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'actions_manual' -Label $Label -SettleMs $SettleMs -LocalPatterns @('idx_*.snap', 'history.bin')
New-ManualData
try {
  Restart-Furler 'config_manual.toml' 3000
  $modOk = Find-ModifierMethod
  if (-not $modOk) { throw 'Ctrl の送信が効かないため、クリップボードの確認ができない' }

  # ---- 6.8: クリップボードを、このスクリプトが開いたままにして、パスの取得を失敗させる（自動） ----
  Write-Info '[6.8] クリップボードの失敗（自動。 マウスとキーボードに触れない）'
  Start-Query 'furler_m_text'
  $before = Get-LogLength
  $holder = New-Object System.Windows.Forms.Form
  try {
    if (-not [FurlerTest.Clip]::OpenClipboard($holder.Handle)) { throw 'クリップボードを開けない' }
    try {
      Send-Chord 0x43 @($VK.Ctrl, $VK.Shift)
      Start-Sleep -Milliseconds 1500
    } finally {
      [void][FurlerTest.Clip]::CloseClipboard()
    }
  } finally {
    $holder.Dispose()
  }
  Save-Shot 'clip' 'furler'
  $count = Get-IdCount $before 'launch.clipboard_failed'
  Test-Check 'AM-CLIP' 'actions/6.8' 'クリップボードに設定できないとき、失敗を示す（表示は clip.png）' 'launch.clipboard_failed 1 件' "$count 件" ($count -eq 1)
  Hide-Furler

  Write-Host ''
  Write-Host 'ここから手作業。 Furler の呼び出しは Win+A（または Win+Ctrl+I）。 操作の後、このコンソールに戻って回答する。'
  Request-Result 'AM-TEXT' 'actions/2.1' 'テキストは、関連付けのアプリケーションで開く' @('Furler を表示し、furler_m_text と入力して Enter', '開いたアプリケーションは閉じる') '.txt の既定のアプリで開き、Furler のウィンドウは閉じる'
  Request-Result 'AM-IMAGE' 'actions/2.1' '画像は、関連付けのアプリケーションで開く' @('furler_m_image と入力して Enter') '.png の既定のアプリで開く'
  Request-Result 'AM-FOLDER' 'actions/2.3' 'フォルダーは、エクスプローラーで開く' @('furler_m_folder と入力して Enter') 'エクスプローラーで furler_m_folder が開く'
  Request-Result 'AM-RUN-CMD' 'actions/4.1' '実行モードで、コマンドを実行する' @('F4 を押して実行モードにし、notepad と入力して Enter') 'メモ帳が開く'
  Request-Result 'AM-RUN-URL' 'actions/4.1' '実行モードで、URL を開く' @('F4 を押して、https://example.com と入力して Enter') '既定のブラウザーで開く'
  Request-Result 'AM-UAC' 'actions/5.8' '昇格の確認を取り消すと、エラーを表示しない' @('F4 を押して、regedit と入力して Enter', '確認の画面で「いいえ」を選ぶ', '確認の画面が出ない場合は、レジストリ エディターを閉じて s') 'Furler にエラーが表示されない' 'launch.'
  Request-Result 'AM-LNK' 'actions/5.9' 'リンク先のないショートカットは、Windows の画面を出して実行する' @('furler_m_broken と入力して Enter', 'Windows の画面を閉じる。 ショートカットの削除を尋ねられたら、削除しない', 'Furler で、もう一度 furler_m_broken を検索する') 'Windows の画面が出る。 閉じた後も、検索の結果に残る'
} catch {
  Save-Abort $_
  throw
} finally {
  Complete-UiVerify
  if (Test-Path -LiteralPath $Base) { Remove-Item -LiteralPath $Base -Recurse -Force -ErrorAction SilentlyContinue }
}
Write-Info '次に、python3 scripts\check_gui_evidence.py で、判定を集計する（出力先は、上の「記録:」の行）。'
