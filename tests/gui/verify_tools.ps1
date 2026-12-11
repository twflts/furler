<#
.SYNOPSIS
  診断ツール（配布物の tools\）の実機の確認を、自動で行う（nfr の要件 10.4〜10.7）。
  手順と期待は docs\verification\tools_runbook.md。 判定は scripts\check_gui_evidence.py が行う。

.DESCRIPTION
  配布の zip（dist\release\Furler-*.zip の最新）を、%TEMP%\furler-tools-test\zip に展開し、展開した furler.exe と tools\ の
  3 つの実行ファイルを確認する。 Windows の設定とレジストリは変えない。 このスクリプトが行うのは、次の操作だけである。
    - Furler の設定（%APPDATA%\Furler\config.toml）の差し替え。 対象は、合成のファイル（%TEMP%\furler-tools-test\data）
    - 合成の履歴（%LOCALAPPDATA%\Furler\history.bin）の作成。 パスは、合成のファイルだけ
    - Furler の起動と、保存を伴う終了（スナップショットを作らせる）
    - 診断ツールの実行（--out と標準出力の取得）
    - 診断ビルド（furler-hooktrace.exe）の起動と、hook_trace.log の確認
  終わりに、設定、履歴、スナップショットを元の版に戻し、作業用のフォルダーを消す。 Furler は、通常のビルドを、先に終了しておく。
  実行中（約 1 分）は、診断ビルドが、Win+Ctrl+J をフックで受ける（ほかのキーには反応しない）。
  結果は dist\verify\tools\<日時>[_<Label>]\ に出る（report.txt、report_full.txt、inspect_*.txt、hook_trace.log）。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 不具合があれば、画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのフォルダー。 既定は、このスクリプトの 2 つ上。
.PARAMETER Zip
  確認する zip。 既定は、dist\release の最新の Furler-*.zip。
.PARAMETER Label
  記録のフォルダー名に足す語。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [string]$Zip = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = ''
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class ToolsWin {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string cls, string title);
    // クラス名だけで探す。 PowerShell から $null を渡すと、空の文字列に変わり、タイトルが "" のウィンドウを探してしまうため、
    // タイトルの null は C# の側で渡す（verify_ui_lib.ps1 の FindByClass と同じ理由）。
    public static IntPtr FindByClass(string cls) { return FindWindowW(cls, null); }
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr wParam, IntPtr lParam);
}
'@

$ClassName = 'FurlerMainWindow'
$Marker = 'furler_tools_marker'   # 合成のファイル名に含める語。 パスを出す、出さないの判定に使う。
$Utf8 = New-Object System.Text.UTF8Encoding($false)

function Write-Info([string]$Message) { Write-Host $Message }
function ConvertTo-CsvField([string]$Value) { '"' + ($Value -replace '"', '""') + '"' }

function Add-Check([string]$Id, [string]$Req, [string]$What, [string]$Expect, [string]$Actual, [string]$Result) {
  $script:Checks.Add((@($Id, $Req, $What, $Expect, $Actual, $Result) | ForEach-Object { ConvertTo-CsvField $_ }) -join ',')
  Write-Info "[$Result] $Id $What（期待: $Expect。 実際: $Actual）"
}

function Test-Check([string]$Id, [string]$Req, [string]$What, [string]$Expect, [string]$Actual, [bool]$Ok) {
  Add-Check $Id $Req $What $Expect $Actual $(if ($Ok) { 'PASS' } else { 'FAIL' })
}

function Test-AppRunning { [bool](Get-Process -Name 'furler', 'furler-hooktrace' -ErrorAction SilentlyContinue) }

# 保存を伴う終了（WM_ENDSESSION）。 通知領域のメニューの「終了」と同じ経路で、スナップショットと履歴を保存して終わる。
function Stop-App {
  $hwnd = [ToolsWin]::FindByClass($ClassName)
  if ($hwnd -ne [IntPtr]::Zero) { [void][ToolsWin]::PostMessageW($hwnd, 0x0016, [IntPtr]1, [IntPtr]::Zero) }
  $limit = (Get-Date).AddSeconds(15)
  while ((Get-Date) -lt $limit -and (Test-AppRunning)) { Start-Sleep -Milliseconds 200 }
  if (Test-AppRunning) {
    Write-Warning 'Furler が、保存を伴う終了の要求で終了しなかった。 強制的に終了する。'
    Get-Process -Name 'furler', 'furler-hooktrace' -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 500
  }
}

function Start-App([string]$Exe) {
  $p = Start-Process -FilePath $Exe -PassThru
  $limit = (Get-Date).AddSeconds(15)
  while ((Get-Date) -lt $limit -and [ToolsWin]::FindByClass($ClassName) -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 100 }
  if ([ToolsWin]::FindByClass($ClassName) -eq [IntPtr]::Zero) { throw "Furler のウィンドウができない: $Exe" }
  return $p
}

# 診断ツールを実行し、終了コードと、標準出力と標準エラー（UTF-8）を返す。
function Invoke-Tool([string]$Exe, [string[]]$ToolArgs = @()) {
  $o = Join-Path $script:Work 'stdout.txt'
  $e = Join-Path $script:Work 'stderr.txt'
  Remove-Item -LiteralPath $o, $e -ErrorAction SilentlyContinue
  $params = @{ FilePath = $Exe; NoNewWindow = $true; Wait = $true; PassThru = $true; RedirectStandardOutput = $o; RedirectStandardError = $e }
  if ($ToolArgs.Count -gt 0) { $params.ArgumentList = (($ToolArgs | ForEach-Object { '"' + $_ + '"' }) -join ' ') }
  $p = Start-Process @params
  [pscustomobject]@{
    Code = $p.ExitCode
    Out  = [System.IO.File]::ReadAllText($o, $script:Utf8)
    Err  = [System.IO.File]::ReadAllText($e, $script:Utf8)
  }
}

# CRC-32（IEEE。 多項式 0xEDB88320）。 値は、long（符号なしの 32 ビットの範囲）で扱う。 PowerShell の 0xEDB88320 は、負の int になるため、10 進で書く。
function Get-Crc32([byte[]]$Bytes) {
  $poly = [long]3988292384
  $mask = [long]4294967295
  if (-not $script:CrcTable) {
    $script:CrcTable = New-Object 'long[]' 256
    foreach ($i in 0..255) {
      [long]$c = $i
      foreach ($k in 0..7) { if (($c -band 1) -eq 1) { $c = ($c -shr 1) -bxor $poly } else { $c = $c -shr 1 } }
      $script:CrcTable[$i] = $c
    }
  }
  [long]$crc = $mask
  foreach ($b in $Bytes) { $crc = $script:CrcTable[($crc -bxor $b) -band 0xFF] -bxor ($crc -shr 8) }
  return [uint32]($crc -bxor $mask)
}

# 履歴ファイル（形式は crates\furler-core\src\history\codec.rs）。 エントリは、(パス、実行回数、最終実行日時の UNIX 秒)。
function New-HistoryBytes($Entries) {
  $body = New-Object System.IO.MemoryStream
  foreach ($e in $Entries) {
    $path = $script:Utf8.GetBytes($e.Path)
    $body.Write([BitConverter]::GetBytes([uint16]$path.Length), 0, 2)
    $body.Write($path, 0, $path.Length)
    $body.Write([BitConverter]::GetBytes([uint32]$e.Count), 0, 4)
    $body.Write([BitConverter]::GetBytes([int64]$e.Last), 0, 8)
  }
  $bodyBytes = $body.ToArray()
  $head = New-Object System.IO.MemoryStream
  $head.Write([System.Text.Encoding]::ASCII.GetBytes('FHST'), 0, 4)
  $head.Write([BitConverter]::GetBytes([uint16]1), 0, 2)
  $head.Write([BitConverter]::GetBytes([uint16]0), 0, 2)
  $head.Write([BitConverter]::GetBytes([uint32]@($Entries).Count), 0, 4)
  $head.Write([BitConverter]::GetBytes((Get-Crc32 $bodyBytes)), 0, 4)
  $headBytes = $head.ToArray()
  $all = New-Object System.IO.MemoryStream
  $all.Write($headBytes, 0, $headBytes.Length)
  $all.Write([BitConverter]::GetBytes((Get-Crc32 $headBytes)), 0, 4)
  $all.Write($bodyBytes, 0, $bodyBytes.Length)
  return $all.ToArray()
}

# 保存先のファイルの状態（名前、大きさ、更新日時）。 ログは、Furler が書くため、対象にしない。
function Get-StateSnapshot {
  $items = @()
  foreach ($d in @($script:ConfigDir, $script:LocalDir)) {
    $items += @(Get-ChildItem -LiteralPath $d -File -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -ne 'furler.log' -and $_.Name -notlike 'furler.log.*' -and $_.Name -ne 'hook_trace.log' } |
        ForEach-Object { "$($_.FullName)|$($_.Length)|$($_.LastWriteTimeUtc.Ticks)" })
  }
  return ($items | Sort-Object) -join "`n"
}

# 他のプロセスが書き込み中のファイル（診断ビルドの hook_trace.log）も読めるように、共有を許可して読む。
function Read-SharedText([string]$Path) {
  $fs = New-Object System.IO.FileStream($Path, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite)
  try {
    $reader = New-Object System.IO.StreamReader($fs, $script:Utf8)
    try { return $reader.ReadToEnd() } finally { $reader.Dispose() }
  }
  finally { $fs.Dispose() }
}

function Get-FileSha256([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash }

# ---- 準備 ----

$script:Checks = New-Object System.Collections.Generic.List[string]
$stamp = Get-Date -Format 'yyyyMMdd_HHmmss'
$name = if ($Label) { "${stamp}_$Label" } else { $stamp }
$script:Out = Join-Path $ProjectDir "dist\verify\tools\$name"
$script:Work = Join-Path $env:TEMP 'furler-tools-test'
$script:ConfigDir = Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'Furler'
$script:LocalDir = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Furler'
$configFile = Join-Path $script:ConfigDir 'config.toml'
$historyFile = Join-Path $script:LocalDir 'history.bin'
$hookLog = Join-Path $script:LocalDir 'hook_trace.log'

if (-not $Zip) {
  $latest = Get-ChildItem -LiteralPath (Join-Path $ProjectDir 'dist\release') -Filter 'Furler-*.zip' -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
  if (-not $latest) { throw 'dist\release に Furler-*.zip がない（先に build\build_run.ps1 -Step Release,Package を実行する）' }
  $Zip = $latest.FullName
}
if (-not (Test-Path -LiteralPath $Zip)) { throw "zip がない: $Zip" }
if (Test-AppRunning) { throw 'Furler が起動している。 通知領域のアイコンから「終了」を選んでから、もう一度実行する。' }

[void](New-Item -ItemType Directory -Path $script:Out -Force)
[void](New-Item -ItemType Directory -Path $script:ConfigDir -Force)
[void](New-Item -ItemType Directory -Path $script:LocalDir -Force)
Write-Info "出力先: $($script:Out)"
Write-Info "zip: $Zip"

# 退避: 設定、履歴、スナップショット、診断ビルドのログ。
$backup = Join-Path $script:Out 'backup'
[void](New-Item -ItemType Directory -Path $backup -Force)
$hadConfig = Test-Path -LiteralPath $configFile
if ($hadConfig) { Copy-Item -LiteralPath $configFile -Destination (Join-Path $backup 'config.toml') }
$localBefore = @()
foreach ($pattern in @('history.bin', 'idx_*.snap', 'hook_trace.log')) {
  foreach ($f in @(Get-ChildItem -LiteralPath $script:LocalDir -Filter $pattern -File -ErrorAction SilentlyContinue)) {
    Copy-Item -LiteralPath $f.FullName -Destination $backup
    $localBefore += $f.Name
  }
}

$aborted = $false
try {
  # zip の展開と、合成のデータ。
  if (Test-Path -LiteralPath $script:Work) { Remove-Item -LiteralPath $script:Work -Recurse -Force }
  $zipDir = Join-Path $script:Work 'zip'
  $dataDir = Join-Path $script:Work 'data'
  [void](New-Item -ItemType Directory -Path $zipDir -Force)
  [void](New-Item -ItemType Directory -Path $dataDir -Force)
  Expand-Archive -LiteralPath $Zip -DestinationPath $zipDir
  $root = @(Get-ChildItem -LiteralPath $zipDir -Directory)[0].FullName
  if (-not (Test-Path -LiteralPath (Join-Path $root 'furler.exe'))) { $root = $zipDir }
  $exe = Join-Path $root 'furler.exe'
  $tools = Join-Path $root 'tools'
  $hist = @()
  foreach ($i in 1..2) {
    $file = Join-Path $dataDir ("${Marker}_$i.txt")
    Set-Content -LiteralPath $file -Value 'x'
    $hist += [pscustomobject]@{ Path = $file; Count = $i; Last = 1700000000 + $i }
  }

  # T1（nfr 10.4）: tools の構成。
  $toolNames = @(Get-ChildItem -LiteralPath $tools -File -ErrorAction SilentlyContinue | ForEach-Object { $_.Name } | Sort-Object)
  $wantNames = @('furler-hooktrace.exe', 'furler-inspect.exe', 'furler-report.exe')
  Test-Check 'TL-LAYOUT' 'nfr/10.4' 'tools に、3 つの実行ファイルだけがある（DLL を含まない）' ($wantNames -join ' ') ($toolNames -join ' ') (($toolNames -join ' ') -eq ($wantNames -join ' '))

  # 準備: 設定と履歴を置き、Furler を起動して、スナップショットを作らせる（保存を伴う終了）。
  Copy-Item -LiteralPath (Join-Path $ProjectDir 'tests\gui\configs\config_tools.toml') -Destination $configFile -Force
  Get-ChildItem -LiteralPath $script:LocalDir -Filter 'idx_*.snap' -File -ErrorAction SilentlyContinue | Remove-Item -Force
  [System.IO.File]::WriteAllBytes($historyFile, (New-HistoryBytes $hist))
  Remove-Item -LiteralPath $hookLog -ErrorAction SilentlyContinue
  [void](Start-App $exe)
  Start-Sleep -Seconds 4
  Stop-App
  $snaps = @(Get-ChildItem -LiteralPath $script:LocalDir -Filter 'idx_*.snap' -File -ErrorAction SilentlyContinue)
  Test-Check 'TL-PRECONDITION' 'nfr/10.6' '準備: Furler の終了で、スナップショットができる' '1 個以上' "$($snaps.Count) 個" ($snaps.Count -ge 1)

  # Furler を起動したまま、診断ツールを実行する。
  [void](Start-App $exe)
  Start-Sleep -Seconds 3
  $before = Get-StateSnapshot
  $reportExe = Join-Path $tools 'furler-report.exe'
  $inspectExe = Join-Path $tools 'furler-inspect.exe'

  # T2、T3（nfr 10.6、10.7）: 既定のレポート。
  $reportFile = Join-Path $script:Out 'report.txt'
  $r = Invoke-Tool $reportExe @('--out', $reportFile)
  $text = if (Test-Path -LiteralPath $reportFile) { [System.IO.File]::ReadAllText($reportFile, $Utf8) } else { '' }
  $heads = @('## 環境', '## 設定', '## 保存ファイル', '## ログ（furler.log）', '## 確認が要る点')
  $missingHeads = @($heads | Where-Object { $text -notmatch [regex]::Escape($_) })
  Test-Check 'TL-REP-RUN' 'nfr/10.6' 'furler-report が、終了コード 0 で、5 つの節を出す' '終了コード 0、欠けた節 0' "終了コード $($r.Code)、欠けた節 $($missingHeads.Count)（$($missingHeads -join ' ')）" (($r.Code -eq 0) -and ($missingHeads.Count -eq 0))
  $nt = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
  $okOs = ($text -match "- ビルド: $([regex]::Escape($nt.CurrentBuildNumber))\.") -and ($text -match '- Furler: 起動中')
  Test-Check 'TL-REP-ENV' 'nfr/10.6' 'OS のビルドが実機と一致し、Furler が起動中と出る' "ビルド $($nt.CurrentBuildNumber)、起動中" ($(if ($okOs) { '一致' } else { '不一致（report.txt）' })) $okOs
  $okFiles = ($text -match 'history\.bin: 履歴、[^\r\n]*項目 2、検証に成功') -and ($text -match 'idx_[0-9a-f]{16}\.snap: スナップショット、[^\r\n]*検証に成功')
  Test-Check 'TL-REP-FILES' 'nfr/10.6' '履歴（項目 2）とスナップショットが、検証に成功と出る' '2 行とも検証に成功' ($(if ($okFiles) { '一致' } else { '不一致（report.txt）' })) $okFiles
  $okNotes = $text -match '## 確認が要る点\s+なし'
  Test-Check 'TL-REP-NOTES' 'nfr/10.6' '正常な状態では、確認が要る点が「なし」' 'なし' ($(if ($okNotes) { 'なし' } else { 'あり（report.txt）' })) $okNotes

  $leaks = @()
  foreach ($pair in @(@('USERNAME', $env:USERNAME), @('COMPUTERNAME', $env:COMPUTERNAME), @('USERPROFILE', $env:USERPROFILE), @('LOCALAPPDATA', $env:LOCALAPPDATA), @('APPDATA', $env:APPDATA))) {
    if ($pair[1] -and $pair[1].Length -ge 3 -and $text.IndexOf($pair[1], [StringComparison]::OrdinalIgnoreCase) -ge 0) { $leaks += $pair[0] }
  }
  $okRedact = ($leaks.Count -eq 0) -and ($text.Contains('%LOCALAPPDATA%\Furler'))
  Test-Check 'TL-RED-NAMES' 'nfr/10.7' '既定のレポートに、ユーザー名、コンピューター名、プロファイル配下のパスがない（%LOCALAPPDATA% に置き換わる）' '含まれない' ($(if ($okRedact) { '含まれない' } else { "含まれる: $($leaks -join ' ')（report.txt）" })) $okRedact
  # 2 文字の名前は、語の境界の位置だけを置き換える。 1 文字の名前は、置き換えない（仕様）。
  $oneChar = @(@($env:USERNAME, $env:COMPUTERNAME) | Where-Object { $_ -and $_.Length -eq 1 })
  $twoChar = @(@($env:USERNAME, $env:COMPUTERNAME) | Where-Object { $_ -and $_.Length -eq 2 })
  $wordLeaks = @($twoChar | Where-Object { $text -match ('(?i)(?<![A-Za-z0-9_])' + [regex]::Escape($_) + '(?![A-Za-z0-9_])') })
  if ($oneChar.Count -gt 0) { Add-Check 'TL-RED-SHORT' 'nfr/10.7' '1 文字のユーザー名とコンピューター名は、置き換えない（仕様）。 利用者が、report.txt を目で確かめる' '2 文字以上' ($oneChar -join ' ') 'MANUAL' }
  else { Test-Check 'TL-RED-SHORT' 'nfr/10.7' '2 文字のユーザー名とコンピューター名が、語として、レポートに含まれない（なければ、対象なし）' '含まれない' ($(if ($wordLeaks.Count -eq 0) { "含まれない（2 文字の名前 $($twoChar.Count) 個）" } else { "含まれる: $($wordLeaks -join ' ')" })) ($wordLeaks.Count -eq 0) }
  Test-Check 'TL-RED-PATHS' 'nfr/10.7' '既定では、履歴とインデックスの項目のパスを出さない' "「$Marker」を含まない" ($(if ($text.Contains($Marker)) { '含む' } else { '含まない' })) (-not $text.Contains($Marker))

  # T4（nfr 10.7）: --full。
  $fullFile = Join-Path $script:Out 'report_full.txt'
  $r = Invoke-Tool $reportExe @('--full', '--out', $fullFile)
  $full = if (Test-Path -LiteralPath $fullFile) { [System.IO.File]::ReadAllText($fullFile, $Utf8) } else { '' }
  $fullLeaks = @()
  foreach ($pair in @(@('USERNAME', $env:USERNAME), @('COMPUTERNAME', $env:COMPUTERNAME), @('USERPROFILE', $env:USERPROFILE))) {
    if ($pair[1] -and $pair[1].Length -ge 3 -and $full.IndexOf($pair[1], [StringComparison]::OrdinalIgnoreCase) -ge 0) { $fullLeaks += $pair[0] }
  }
  $okFull = ($r.Code -eq 0) -and $full.Contains("${Marker}_2.txt") -and $full.Contains('パスの出力（--full）: あり') -and ($fullLeaks.Count -eq 0)
  Test-Check 'TL-FULL' 'nfr/10.7' '--full で、パスを出し、ユーザー名などは置き換える' "終了コード 0、「$Marker」を含む、置き換え済み" "終了コード $($r.Code)、含む: $($full.Contains($Marker))、漏れ: $($fullLeaks -join ' ')" $okFull

  # T5（nfr 10.6）: --no-log（標準出力）。
  $r = Invoke-Tool $reportExe @('--no-log')
  $okNoLog = ($r.Code -eq 0) -and $r.Out.Contains('## 環境') -and $r.Out.Contains('含めない、またはファイルがない')
  Test-Check 'TL-REP-NOLOG' 'nfr/10.6' '--no-log は、標準出力に出し、ログの節を含めない' '終了コード 0、「含めない」' "終了コード $($r.Code)、標準出力 $($r.Out.Length) 文字" $okNoLog

  # T6: 保存先の保護（既存のファイル、まだないファイルのどちらも、拒否する）。
  $hashBefore = Get-FileSha256 $historyFile
  $r1 = Invoke-Tool $reportExe @('--out', $historyFile)
  $newName = Join-Path $script:LocalDir 'furler_tools_must_not_exist.txt'
  $r2 = Invoke-Tool $reportExe @('--out', $newName)
  $okGuard = ($r1.Code -eq 1) -and ($r2.Code -eq 1) -and ((Get-FileSha256 $historyFile) -eq $hashBefore) -and (-not (Test-Path -LiteralPath $newName))
  Remove-Item -LiteralPath $newName -ErrorAction SilentlyContinue
  Test-Check 'TL-OUT-GUARD' 'nfr/10.7' '--out に保存先の中を指定すると、終了コード 1 で拒否し、ファイルを書き換えず、作らない' '終了コード 1 が 2 回、履歴は不変、新しいファイルなし' "終了コード $($r1.Code)、$($r2.Code)" $okGuard

  # T7、T8（nfr 10.5）: furler-inspect。
  $r = Invoke-Tool $inspectExe
  Set-Content -LiteralPath (Join-Path $script:Out 'inspect_list.txt') -Value $r.Out -Encoding UTF8
  $okList = ($r.Code -eq 0) -and ($r.Out -match 'history\.bin: 履歴[^\r\n]*検証に成功') -and ($r.Out -match 'idx_[0-9a-f]{16}\.snap: スナップショット[^\r\n]*検証に成功')
  Test-Check 'TL-INS-LIST' 'nfr/10.5' '引数なしの furler-inspect が、履歴とスナップショットを、検証に成功と一覧にする' '終了コード 0、2 行とも検証に成功' "終了コード $($r.Code)（inspect_list.txt）" $okList
  $histCopy = Join-Path $script:Work 'history_copy.bin'
  Copy-Item -LiteralPath $historyFile -Destination $histCopy
  $r = Invoke-Tool $inspectExe @($histCopy)
  Set-Content -LiteralPath (Join-Path $script:Out 'inspect_history.txt') -Value $r.Out -Encoding UTF8
  $okHist = ($r.Code -eq 0) -and ($r.Out -match '項目: 2 件') -and $r.Out.Contains("${Marker}_1.txt") -and $r.Out.Contains("${Marker}_2.txt")
  Test-Check 'TL-INS-HIST' 'nfr/10.5' 'furler-inspect が、履歴の 2 件のパスを表示する' '終了コード 0、項目 2 件、2 つのパス' "終了コード $($r.Code)（inspect_history.txt）" $okHist
  $snapCopy = Join-Path $script:Work 'snap_copy.snap'
  Copy-Item -LiteralPath (Get-ChildItem -LiteralPath $script:LocalDir -Filter 'idx_*.snap' -File | Select-Object -First 1).FullName -Destination $snapCopy
  $r = Invoke-Tool $inspectExe @($snapCopy, '--top-dirs', '--limit', '5')
  Set-Content -LiteralPath (Join-Path $script:Out 'inspect_snapshot.txt') -Value $r.Out -Encoding UTF8
  $okSnap = ($r.Code -eq 0) -and $r.Out.Contains('結果: 成功') -and $r.Out.Contains('## 項目の多いディレクトリ') -and ($r.Out -match '生存する項目: 2')
  Test-Check 'TL-INS-SNAP' 'nfr/10.5' 'furler-inspect が、スナップショットの検証と、項目の多いディレクトリを表示する' '終了コード 0、検証に成功、生存する項目 2' "終了コード $($r.Code)（inspect_snapshot.txt）" $okSnap

  # T9: 読み取りのみ。
  $after = Get-StateSnapshot
  Test-Check 'TL-READONLY' 'nfr/10.6' '診断ツールの実行の前後で、設定、履歴、スナップショットが、変わらない（名前、大きさ、更新日時）' '同じ' ($(if ($before -eq $after) { '同じ' } else { '違う（Furler の保存の可能性も確認する）' })) ($before -eq $after)

  # T10（診断ビルド）: フックの設置が、hook_trace.log に記録される。
  Stop-App
  $hook = Join-Path $tools 'furler-hooktrace.exe'
  [void](Start-App $hook)
  Start-Sleep -Seconds 3
  $logText = ''
  if (Test-Path -LiteralPath $hookLog) {
    $logText = Read-SharedText $hookLog
    [System.IO.File]::WriteAllText((Join-Path $script:Out 'hook_trace.log'), $logText, $Utf8)
  }
  $okHook = $logText.Contains('hook trace start') -and $logText.Contains('hook installed')
  Test-Check 'TL-HOOKTRACE' 'nfr/10.4' '診断ビルドが、hook_trace.log に、フックの設置を記録する' '「hook trace start」と「hook installed」' ($(if ($okHook) { '記録あり' } else { '記録なし（hook_trace.log）' })) $okHook
  Stop-App
}
catch {
  $aborted = $true
  Set-Content -LiteralPath (Join-Path $script:Out 'abort.txt') -Encoding UTF8 -Value @($_.Exception.Message, $_.ScriptStackTrace)
  Write-Error $_
}
finally {
  # 後始末: Furler を終了し、設定、履歴、スナップショット、診断ビルドのログを、元に戻し、作業用のフォルダーを消す。
  if (Test-AppRunning) { Stop-App }
  if ($hadConfig) { Copy-Item -LiteralPath (Join-Path $backup 'config.toml') -Destination $configFile -Force }
  elseif (Test-Path -LiteralPath $configFile) { Remove-Item -LiteralPath $configFile }
  foreach ($pattern in @('history.bin', 'idx_*.snap', 'hook_trace.log')) {
    foreach ($f in @(Get-ChildItem -LiteralPath $script:LocalDir -Filter $pattern -File -ErrorAction SilentlyContinue)) {
      if ($localBefore -notcontains $f.Name) { Remove-Item -LiteralPath $f.FullName -Force }
    }
  }
  foreach ($n in $localBefore) { Copy-Item -LiteralPath (Join-Path $backup $n) -Destination (Join-Path $script:LocalDir $n) -Force }
  if (Test-Path -LiteralPath $script:Work) { Remove-Item -LiteralPath $script:Work -Recurse -Force -ErrorAction SilentlyContinue }
  if ($script:Checks.Count -gt 0) {
    Set-Content -LiteralPath (Join-Path $script:Out 'checks.csv') -Encoding UTF8 -Value (@('id,requirement,what,expect,actual,result') + $script:Checks)
  }
  $nt2 = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
  Set-Content -LiteralPath (Join-Path $script:Out 'summary.txt') -Encoding UTF8 -Value @(
    "os_build: $($nt2.CurrentBuildNumber).$($nt2.UBR)",
    "display_version: $($nt2.DisplayVersion)",
    "zip: $Zip",
    "zip_modified: $((Get-Item -LiteralPath $Zip).LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss'))",
    "aborted: $aborted"
  )
  Write-Info "記録: $($script:Out)"
  Write-Info "判定: python scripts\check_gui_evidence.py `"$($script:Out)`""
}
