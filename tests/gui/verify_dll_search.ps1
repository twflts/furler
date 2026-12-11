<#
.SYNOPSIS
  実行ファイルのフォルダーに置いた同名の DLL が、読み込まれないことを確かめる（nfr の要件 1.7）。
  手順と期待は tests\gui\README.md の「DLL の探索先」。 判定は scripts\check_gui_evidence.py が行う。

.DESCRIPTION
  furler.exe を %TEMP% の空のフォルダーに複製して起動し、読み込まれた DLL のうち、System32 にあるものの名前を集める。
  次に、その名前の本物の DLL（System32 のファイル）を、同じフォルダーに複製して起動し直し、どこから読み込まれたかを調べる。
  依存先として読み込まれる DLL も、対象になる。 偽の DLL は作らない。

  Windows のフォルダーの外から読み込まれた DLL（全体フック、IME、シェル拡張など）は、loaded_all.csv に残し、
  あれば MANUAL にする（OS が絶対パスで読み込むもので、Furler は制御できない）。

  Windows の設定とレジストリは変えない（KnownDLLs の一覧は、読むだけ）。 Furler は、通常の設定で起動し、終わりに
  終了させる。 作業用のフォルダーは、終わりに消す。 実行の前に、通知領域のアイコンから Furler を終了する。
  結果は dist\verify\dll_search\<日時>[_<Label>]\ に出る（modules.csv に、DLL ごとの読み込み元）。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 不具合があれば、画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER WaitMs
  起動の後、DLL の読み込みを待つ時間（ミリ秒）。 既定 4000。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(500, 60000)][int]$WaitMs = 4000
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')

$System32 = Join-Path $env:SystemRoot 'System32'

# フォルダーの furler.exe を起動し、ウィンドウを表示して、読み込まれた DLL のパスの一覧を返す。 終わりに終了させる。
function Get-LoadedDlls([string]$Folder) {
  $process = Start-Process -FilePath (Join-Path $Folder 'furler.exe') -WorkingDirectory $Folder -PassThru
  try {
    if (-not (Wait-Until { (Get-FurlerWindow) -ne [IntPtr]::Zero } 15000)) { throw 'Furler のウィンドウができない' }
    # 2 つ目の起動で表示を求め、描画とアイコンの取得で読み込まれる DLL も、一覧に含める。
    $second = Start-Process -FilePath (Join-Path $Folder 'furler.exe') -PassThru
    [void]$second.WaitForExit(5000)
    Start-Sleep -Milliseconds $WaitMs
    $live = Get-Process -Id $process.Id
    return @($live.Modules | ForEach-Object { $_.FileName } | Where-Object { $_ -like '*.dll' })
  } finally {
    Get-Process -Id $process.Id -ErrorAction SilentlyContinue | Stop-Process
    [void](Wait-Until { -not (Get-Process -Id $process.Id -ErrorAction SilentlyContinue) } 5000)
  }
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'dll_search' -Label $Label -SettleMs 800
$work = Join-Path $env:TEMP ('furler-dll-' + (Get-Date -Format 'yyyyMMddHHmmss'))
try {
  [void](New-Item -ItemType Directory -Path $work)
  Copy-Item -LiteralPath $script:Exe -Destination (Join-Path $work 'furler.exe')

  Save-Step 'first'
  $first = @(Get-LoadedDlls $work)
  $names = @($first | Where-Object { (Split-Path -Parent $_) -eq $System32 } | ForEach-Object { Split-Path -Leaf $_ } | Sort-Object -Unique)

  Save-Step 'second'
  $copied = 0
  foreach ($n in $names) {
    Copy-Item -LiteralPath (Join-Path $System32 $n) -Destination (Join-Path $work $n)
    $copied++
  }
  Test-Check 'DL-PRECONDITION' 'nfr/1.7' '前提: 読み込まれた System32 の DLL の複製を、実行ファイルのフォルダーに置く' '1 個以上' "$copied 個" ($copied -ge 1)
  $second = @(Get-LoadedDlls $work)

  $known = @()
  $key = Get-Item -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\KnownDLLs'
  foreach ($v in $key.GetValueNames()) { $known += ([string]$key.GetValue($v)).ToLowerInvariant() }

  $local = @($second | Where-Object { (Split-Path -Parent $_) -like "*\$(Split-Path -Leaf $work)" })
  $rows = @('dll,loaded_from,known_dll')
  foreach ($n in $names) {
    $from = @($second | Where-Object { (Split-Path -Leaf $_) -eq $n } | ForEach-Object { if ($local -contains $_) { 'app_folder' } else { Split-Path -Parent $_ } })
    $where = if ($from.Count -gt 0) { $from -join ';' } else { '(not loaded)' }
    $rows += "$n,$where,$($known -contains $n.ToLowerInvariant())"
  }
  Set-Content -LiteralPath (Join-Path $script:Out 'modules.csv') -Encoding UTF8 -Value $rows

  $bad = @($local | ForEach-Object { Split-Path -Leaf $_ } | Sort-Object -Unique)
  Test-Check 'DL-LOADED' 'nfr/1.7' '実行ファイルのフォルダーに置いた同名の DLL を、読み込まない' '0 個' "$($bad.Count) 個: $($bad -join ' ')" ($bad.Count -eq 0)

  Set-Content -LiteralPath (Join-Path $script:Out 'loaded_all.csv') -Encoding UTF8 -Value (@('path') + @($second | Sort-Object))
  $windows = $env:SystemRoot.TrimEnd('\') + '\'
  $outside = @($second | Where-Object { (-not $_.StartsWith($windows, [System.StringComparison]::OrdinalIgnoreCase)) -and ($local -notcontains $_) } | ForEach-Object { Split-Path -Leaf $_ } | Sort-Object -Unique)
  $result = if ($outside.Count -eq 0) { 'PASS' } else { 'MANUAL' }
  Add-Check 'DL-OUTSIDE' 'nfr/1.7' 'Windows のフォルダーの外から読み込まれた DLL がない（あれば、利用者が出どころを確かめる）' '0 個' "$($outside.Count) 個: $($outside -join ' ')（パスは loaded_all.csv）" $result
} catch {
  Save-Abort $_
  throw
} finally {
  if (Test-Path -LiteralPath $work) {
    Start-Sleep -Milliseconds 500
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $work) { Write-Warning "作業用のフォルダーを消せなかった: $work" }
  }
  Complete-UiVerify -Summary @("wait_ms: $WaitMs")
}
Write-Info '次に、python3 scripts\check_gui_evidence.py で、判定を集計する（出力先は、上の「記録:」の行）。'
