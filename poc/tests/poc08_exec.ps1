<#
.SYNOPSIS
  PoC-08 実行と引数の引用（テスト ケース A30〜A35）。
.DESCRIPTION
  特殊な名前のファイルの作成、引数の引用（5 経路）、パスの正準化、実行モードの解釈、
  存在しない対象と関連付けのない拡張子の実行を確かめる。判定は、レポートを人が読んで行う。
  -Interactive を付けると、関連付けの実行（アプリケーションが開き、前面に出るか）を案内する。
.PARAMETER Interactive
  関連付けの実行を、対話で案内する。記入先は docs\poc\templates\poc08_exec_sheet.md。
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File poc\tests\poc08_exec.ps1
#>
[CmdletBinding()]
param(
  [string]$BinDir = '',
  [string]$Tag = 'win',
  [ValidateSet('Quick', 'Normal', 'Full')][string]$Size = 'Normal',
  [switch]$Interactive
)
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $here 'common.ps1')
Initialize-PocTest -Name 'poc08' -HereDir $here -BinDir $BinDir -Tag $Tag -Size $Size
$ctx = $global:PocCtx
$work = Join-Path $env:TEMP ("poc08-work-{0}" -f $PID)
New-Item -ItemType Directory -Force -Path $work | Out-Null

try {
  Invoke-PocCase -Id 'A30' -Title '特殊な名前のファイルの作成' -Exe 'poc-exec.exe' -TimeoutSec 120 -ArgList @('make-files')
  Invoke-PocCase -Id 'A31' -Title '引数の引用（全経路）' -Exe 'poc-exec.exe' -TimeoutSec 900 -ArgList @('quote')
  Invoke-PocCase -Id 'A32' -Title 'パスの正準化と短い名前' -Exe 'poc-exec.exe' -TimeoutSec 60 -ArgList @('canon', 'C:\Windows\..\Windows\System32', 'C:\PROGRA~1', $env:TEMP, '.', 'C:/Windows//System32/')
  $runInputs = @('notepad', 'notepad a.txt', '"C:\Program Files\x\y.exe" arg', 'C:\Program Files\x y\z.exe', '%USERPROFILE%', 'https://example.com', 'mailto:a@example.com', 'ms-settings:', 'shell:startup', '\\server\share\x', 'not_exist_command')
  $n = 0
  foreach ($runInput in $runInputs) {
    $n++
    Invoke-PocCase -Id ('A33_{0:D2}' -f $n) -Title "実行モードの解釈: $runInput" -Exe 'poc-exec.exe' -TimeoutSec 60 -ArgList @('runmode', $runInput, '--dry')
  }
  Invoke-PocCase -Id 'A34' -Title '存在しない対象の実行' -Exe 'poc-exec.exe' -TimeoutSec 60 -ArgList @('assoc', 'C:\poc_not_exist_12345.xyz')
  $noAssoc = Join-Path $work 'noassoc.pocnoassoc'
  Invoke-PocCase -Id 'A35' -Title '関連付けのない拡張子の実行' -Exe 'poc-exec.exe' -TimeoutSec 60 -ArgList @('assoc', $noAssoc) `
    -Pre { [System.IO.File]::WriteAllText($noAssoc, 'x') }

  if ($Interactive) {
    Write-Info 'docs\poc\templates\poc08_exec_sheet.md を開き、次の対象を 1 つずつ実行して、前面に出るかを記入する。'
    foreach ($target in @('C:\Windows\notepad.exe')) {
      Read-Host "Enter を押すと poc-exec assoc $target を実行する" | Out-Null
      Start-PocApp -Exe 'poc-exec.exe' -ArgList @('assoc', $target)
    }
    Write-Info '.txt、.pdf、.png、.lnk などは、`poc-exec.exe assoc <ファイル>` で個別に試す。'
  }
} finally {
  Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
$exitCode = Complete-PocTest
exit $exitCode
