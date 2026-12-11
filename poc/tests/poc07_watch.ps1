<#
.SYNOPSIS
  PoC-07 監視と列挙（テスト ケース A20〜A27）。標準ユーザの PowerShell で実行する。
.DESCRIPTION
  ReadDirectoryChangesW による監視の可否・遅延・欠落・溢れ、列挙の速度、260 文字を超えるパス、
  差分走査と枝刈りの見逃しを確かめる。作業フォルダーは終了時に削除する。
.PARAMETER ScanRoot
  列挙の速度を測る対象。ファイル数の多いフォルダーを指定する。既定はドキュメント。
.PARAMETER WatchRoot
  監視の試験の場所。この下に専用の作業フォルダー（poc07-work-<PID>）を作り、終了時にそのフォルダーだけを削除する。
  既定は %TEMP%。OneDrive の同期フォルダーや外付けドライブなど、実環境の監視を試すときに指定する。
.PARAMETER AllowAdmin
  管理者権限での実行を許す（結果は標準ユーザの結果ではなくなる）。
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File poc\tests\poc07_watch.ps1 -ScanRoot D:\Projects
#>
[CmdletBinding()]
param(
  [string]$BinDir = '',
  [string]$Tag = 'win',
  [ValidateSet('Quick', 'Normal', 'Full')][string]$Size = 'Normal',
  [string]$ScanRoot = '',
  [string]$WatchRoot = '',
  [switch]$AllowAdmin
)
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $here 'common.ps1')
Initialize-PocTest -Name 'poc07' -HereDir $here -BinDir $BinDir -Tag $Tag -Size $Size -RequireStandardUser -AllowAdmin:$AllowAdmin
$c = $global:PocCtx.Sizes
if ($ScanRoot -eq '') { $ScanRoot = Get-DefaultScanRoot }
if ($WatchRoot -eq '') { $WatchRoot = $env:TEMP }
# 指定された場所の既存の内容を消さないよう、専用のサブフォルダーを作業フォルダーにする。
$WatchRoot = Join-Path $WatchRoot ("poc07-work-{0}" -f $PID)
New-Item -ItemType Directory -Force -Path $WatchRoot | Out-Null
Write-Info "列挙の対象: $ScanRoot（レポートにパスが残る）"
Write-Info "作業フォルダー: $WatchRoot"

try {
  Invoke-PocCase -Id 'A20' -Title '監視と列挙の可否' -Exe 'poc-watch.exe' -TimeoutSec 120 -ArgList @('access')
  Invoke-PocCase -Id 'A21' -Title '変更の通知の遅延' -Exe 'poc-watch.exe' -TimeoutSec 600 -Check 'Selftest' -ArgList @('selftest', $WatchRoot, '--ops', "$($c.Ops)")
  Invoke-PocCase -Id 'A22' -Title '大量の変更と溢れ' -Exe 'poc-watch.exe' -TimeoutSec 1800 -Check 'Stress' -ArgList @('stress', $WatchRoot, '--files', "$($c.Stress)")
  Invoke-PocCase -Id 'A22b' -Title '読み取りを遅らせた溢れの検出' -Exe 'poc-watch.exe' -TimeoutSec 1800 -Check 'Stress' -ArgList @('stress', $WatchRoot, '--files', "$($c.Stress)", '--stall-ms', '50')
  Invoke-PocCase -Id 'A23' -Title '列挙の速度（1 回目）' -Exe 'poc-watch.exe' -TimeoutSec 3600 -ArgList @('enum', $ScanRoot)
  Invoke-PocCase -Id 'A24' -Title '列挙の速度（2 回目）' -Exe 'poc-watch.exe' -TimeoutSec 3600 -ArgList @('enum', $ScanRoot)
  # 循環するジャンクション（a\back が親を指す）を列挙しても、止まらずに終わること。
  $loopRoot = Join-Path $WatchRoot 'loop'
  Invoke-PocCase -Id 'A28' -Title '循環するジャンクションの列挙' -Exe 'poc-watch.exe' -TimeoutSec 60 `
    -ArgList @('enum', $loopRoot, '--method', 'fast') -Pre {
      $loopRoot = Join-Path $WatchRoot 'loop'
      New-Item -ItemType Directory -Force -Path (Join-Path $loopRoot 'a') | Out-Null
      New-Item -ItemType Junction -Path (Join-Path $loopRoot 'a\back') -Target $loopRoot | Out-Null
    }
  Invoke-PocCase -Id 'A25' -Title '260 文字を超えるパス' -Exe 'poc-watch.exe' -TimeoutSec 300 -ArgList @('deep', $WatchRoot)

  $tree = Join-Path $WatchRoot 'difftree'
  $snap = Join-Path $WatchRoot 'snapshot.txt'
  Invoke-PocCase -Id 'A26' -Title '差分走査の準備（スナップショットの保存）' -Exe 'poc-watch.exe' -TimeoutSec 300 `
    -ArgList @('enum', $tree, '--method', 'fast', '--save', $snap) -Pre {
      $tree = Join-Path $WatchRoot 'difftree'
      if (Test-Path -LiteralPath $tree) { Remove-Item -LiteralPath $tree -Recurse -Force }
      for ($d = 0; $d -lt 50; $d++) {
        $dir = Join-Path $tree ("d{0:D2}\sub" -f $d)
        New-Item -ItemType Directory -Path $dir -Force | Out-Null
        for ($f = 0; $f -lt 40; $f++) { [System.IO.File]::WriteAllText((Join-Path $dir ("f{0:D3}.txt" -f $f)), 'x') }
      }
    }
  Invoke-PocCase -Id 'A27' -Title '差分走査と枝刈りの見逃し' -Exe 'poc-watch.exe' -TimeoutSec 300 -Check 'Diff' `
    -ArgList @('diff', $tree, '--snapshot', $snap, '--prune') -Pre {
      # スナップショットの後に、追加 20 件、削除 10 件、フォルダーの名前変更 1 件、深い階層の追加 1 件を行う。
      $tree = Join-Path $WatchRoot 'difftree'
      Start-Sleep -Seconds 2
      for ($f = 100; $f -lt 120; $f++) { [System.IO.File]::WriteAllText((Join-Path $tree ("d03\sub\g{0:D3}.txt" -f $f)), 'x') }
      for ($f = 0; $f -lt 10; $f++) { Remove-Item -LiteralPath (Join-Path $tree ("d07\sub\f{0:D3}.txt" -f $f)) -Force }
      Rename-Item -LiteralPath (Join-Path $tree 'd10') -NewName 'd10_renamed'
      [System.IO.File]::WriteAllText((Join-Path $tree 'd20\sub\deep_new.txt'), 'x')
    }
} finally {
  Remove-Item -LiteralPath $WatchRoot -Recurse -Force -ErrorAction SilentlyContinue
}
$exitCode = Complete-PocTest
exit $exitCode
