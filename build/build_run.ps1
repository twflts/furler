<#
.SYNOPSIS
  Furler のビルド、試験、配布物の作成を、Windows の PowerShell から、Podman のコンテナで実行する。

.DESCRIPTION
  ホストに Rust も mingw-w64 も入れない。 すべてコンテナ内で実行し、成果物をプロジェクトの dist\ に出力する。
  build\podman_build.sh と同じ内容を、bash なしで（WSL なしで）実行できる（PowerShell から podman を直接呼ぶ）。

  -Step に、実行する段階を指定する（複数可。 指定した順に実行し、失敗したら止まる）。
    Image    ビルド用イメージを作る（作成済みなら省略。 -RebuildImage で作り直す）
    Test     cargo test、Windows ターゲットの clippy、cargo fmt --check
    Arm64    ARM64 の型検査（リンカーなし。 成果物は作らない）
    Audit    cargo-deny（依存の脆弱性、ライセンス、取得元）。 初回は cargo-deny の導入にネットワークを使う
    Release  dist\bin\furler.exe と、診断ツール（dist\bin\tools\）を作る（x86_64 のみ）
    TestTools  実機の確認用の補助プログラム（echoargs.exe、furler-inspect.exe、furler-trace.exe、furler-hooktrace.exe）を dist\bin\test\ に作る（配布しない）
    Size     実行ファイルの大きさの調査用に、設定を替えた furler.exe（base、sym、s、z、mix、mixz）を dist\bin\size\ に作る（配布しない。 Release とは別の出力先）
    Package  dist\release\Furler-<版>.zip を作り、検査する（Release の後）
    All      Image、Test、Arm64、Audit、Release、TestTools、Package を順に実行する
    Clean    ビルド用イメージを削除する

  結果: 画面と dist\logs\<段階>_<日時>.log（<段階>_latest.log が最新）。 ログの先頭に実行コマンド、末尾に「# exit: 終了コード」が付く。
  Release の後は、furler.exe の大きさと SHA-256 を表示する。

  Windows PowerShell 5.1 と PowerShell 7 の両方で動く書き方にしてある。
  ※ 作成した環境に PowerShell と Podman がなかったため、Windows での実行（2026-11-16）で確認した。
     不具合があれば、dist\logs と画面の出力を知らせてほしい。

.PARAMETER Step
  実行する段階。 省略時は All。
.PARAMETER RebuildImage
  ビルド用イメージを、作成済みでも作り直す（Containerfile を変更したとき）。
.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 1 つ上のフォルダー。

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File build\build_run.ps1
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File build\build_run.ps1 -Step Test
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File build\build_run.ps1 -Step Release,TestTools,Package
#>
[CmdletBinding()]
param(
  [string[]]$Step = @('All'),
  [switch]$RebuildImage,
  [string]$ProjectDir = ''
)

$ErrorActionPreference = 'Continue'
# -File で渡すと、カンマ区切りの配列が 1 つの文字列になるため、ここで分割する。
$Step = @($Step | ForEach-Object { "$_" -split ',' } | Where-Object { $_ -ne '' })
# ValidateSet は、-File での分割より先に検査して、「Release,TestTools」を拒否するため、分割の後に自分で検査する（大文字小文字は区別しない）。
$ValidSteps = @('Image', 'Test', 'Arm64', 'Audit', 'Release', 'TestTools', 'Size', 'Package', 'All', 'Clean')
$InvalidSteps = @($Step | Where-Object { $ValidSteps -notcontains $_ })
if ($InvalidSteps.Count -gt 0) {
  Write-Error ("-Step に、未知の段階がある: {0}（指定できる値: {1}）" -f ($InvalidSteps -join ', '), ($ValidSteps -join ', '))
  exit 2
}
if ($ProjectDir -eq '') {
  $scriptPath = $MyInvocation.MyCommand.Path
  if ([string]::IsNullOrEmpty($scriptPath)) { $scriptPath = $PSCommandPath }
  if ([string]::IsNullOrEmpty($scriptPath)) {
    Write-Error 'スクリプトの場所を判定できない。-ProjectDir にプロジェクトのルートを指定する。'
    exit 2
  }
  $ProjectDir = Split-Path -Parent (Split-Path -Parent $scriptPath)
}
$Stamp = Get-Date -Format 'yyyyMMdd_HHmmss'
$ProjectDir = (Resolve-Path -LiteralPath $ProjectDir).Path
# イメージの名前の版は、build\Containerfile の `FROM .../rust:X.Y.Z-...` から読む（版の正本は Containerfile だけ。
# scripts/check_rust_version.py が、他の記載との一致を検査する）。
$ContainerfileText = (Get-Content -LiteralPath (Join-Path (Join-Path $ProjectDir 'build') 'Containerfile') -Encoding UTF8) -join "`n"
$RustTag = [regex]::Match($ContainerfileText, '(?m)^FROM\s+\S*/rust:([^\s@]+)')
if (-not $RustTag.Success) {
  Write-Error 'build\Containerfile から Rust の版を読めない。'
  exit 2
}
$Image = 'localhost/furler-build:rust' + $RustTag.Groups[1].Value
$BuildDir = Join-Path $ProjectDir 'build'
$LogDir = Join-Path (Join-Path $ProjectDir 'dist') 'logs'

# 段階の名前（PowerShell）と、コンテナ内の副コマンド（build/workspace_build.sh）の対応。
$WorkspaceCommand = @{
  Test = 'test'; Arm64 = 'check-arm64'; Audit = 'audit'
  Release = 'release'; TestTools = 'testtools'; Size = 'size'; Package = 'package'
}

function Write-Info {
  param([string]$Message)
  Write-Host ("[{0}] {1}" -f (Get-Date -Format 'HH:mm:ss'), $Message)
}

function Write-Utf8 {
  param([string]$Path, [string]$Text)
  [System.IO.File]::WriteAllText($Path, $Text, (New-Object System.Text.UTF8Encoding($false)))
}

# コマンドを実行し、出力を画面とログに残す。 終了コードを返す。
function Invoke-Logged {
  param([string]$Name, [string]$Exe, [string[]]$ArgList)
  $log = Join-Path $LogDir ("{0}_{1}.log" -f $Name, $Stamp)
  Write-Utf8 $log ("# command: {0} {1}`r`n# start: {2}`r`n" -f $Exe, ($ArgList -join ' '), (Get-Date -Format 'yyyy-MM-ddTHH:mm:sszzz'))
  $previous = $ErrorActionPreference
  $ErrorActionPreference = 'Continue'
  # 1 行ごとに Add-Content でファイルを開き直さず、書き込みのストリームを 1 つ開いたままにする（出力が数千行になる）。
  $writer = New-Object System.IO.StreamWriter($log, $true, (New-Object System.Text.UTF8Encoding($false)))
  $writer.AutoFlush = $true
  try {
    & $Exe @ArgList 2>&1 | ForEach-Object {
      $line = "$_"
      Write-Host $line
      $writer.WriteLine($line)
    }
    $code = $LASTEXITCODE
    $writer.WriteLine(("# exit: {0}" -f $code))
  } finally {
    $writer.Dispose()
    $ErrorActionPreference = $previous
  }
  Copy-Item -LiteralPath $log -Destination (Join-Path $LogDir ("{0}_latest.log" -f $Name)) -Force
  return $code
}

# build\*.sh の改行が CRLF だと、コンテナの bash が失敗する（Git の autocrlf などで変わることがある）。
function Test-ShellScripts {
  $bad = @()
  foreach ($f in (Get-ChildItem -LiteralPath $BuildDir -Filter '*.sh')) {
    $bytes = [System.IO.File]::ReadAllBytes($f.FullName)
    if ($bytes -contains 13) { $bad += $f.Name }
  }
  return $bad
}

# dist\bin の実行ファイルを使っている Furler が起動中だと、cp が Permission denied で失敗する（Windows は、実行中のファイルを上書きできない）。
function Test-FurlerNotRunning {
  param([string[]]$Plan)
  if (-not ($Plan | Where-Object { @('Release', 'TestTools', 'Package') -contains $_ })) { return $true }
  $distBin = Join-Path $ProjectDir 'dist\bin'
  $running = @(Get-Process -Name furler, furler-trace, furler-hooktrace, furler-inspect, furler-report, echoargs -ErrorAction SilentlyContinue | Where-Object {
      # 場所を読めないプロセス（管理者権限など）は、念のため、対象に含める。
      -not $_.Path -or $_.Path.StartsWith($distBin, [System.StringComparison]::OrdinalIgnoreCase)
    })
  if ($running.Count -eq 0) { return $true }
  Write-Error ("Furler が起動している（{0}）。通知領域のアイコンから「終了」を選んでから、再実行する。" -f (($running | ForEach-Object { "$($_.Name) (PID $($_.Id))" }) -join ', '))
  return $false
}

function Test-Prerequisites {
  if (-not (Get-Command podman -ErrorAction SilentlyContinue)) {
    Write-Error 'podman が見つからない。Podman をインストールし、podman machine を起動してから再実行する。'
    return $false
  }
  & podman info *> $null
  if ($LASTEXITCODE -ne 0) {
    Write-Error 'podman info に失敗した。podman machine init と podman machine start を実行してから再実行する。'
    return $false
  }
  $crlf = Test-ShellScripts
  if ($crlf.Count -gt 0) {
    Write-Error ("改行が CRLF のシェルスクリプトがある: {0}。LF に直す（Git なら core.autocrlf を false にして、取得し直す）。" -f ($crlf -join ', '))
    return $false
  }
  return $true
}

function Step-Image {
  if (-not $RebuildImage) {
    & podman image exists $Image
    if ($LASTEXITCODE -eq 0) { Write-Info 'ビルド用イメージは作成済み（作り直すには -RebuildImage）'; return 0 }
  }
  Write-Info 'ビルド用イメージを作成する（初回は数分かかる）'
  return (Invoke-Logged -Name 'image' -Exe 'podman' -ArgList @('build', '--tag', $Image, '--file', (Join-Path $BuildDir 'Containerfile'), $BuildDir))
}

# コンテナ内で build/workspace_build.sh の副コマンドを実行する。 依存の取得のため、ネットワークを使う（権限は最小にする）。
function Step-Workspace {
  param([string]$Name)
  $sub = $WorkspaceCommand[$Name]
  Write-Info ("コンテナで {0} を実行する（初回は依存の取得のため、数分かかる）" -f $sub)
  return (Invoke-Logged -Name $sub -Exe 'podman' -ArgList @(
      'run', '--rm', '--cap-drop=all', '--security-opt=no-new-privileges',
      '--volume', ("{0}:/work" -f $ProjectDir), '--workdir', '/work',
      '--env', 'CARGO_HOME=/work/dist/cargo-home', $Image, 'bash', 'build/workspace_build.sh', $sub))
}

function Step-Clean {
  return (Invoke-Logged -Name 'clean' -Exe 'podman' -ArgList @('image', 'rm', $Image))
}

function Show-Artifacts {
  param([string]$Name)
  if ($Name -eq 'Release') {
    $exe = Join-Path (Join-Path (Join-Path $ProjectDir 'dist') 'bin') 'furler.exe'
    if (Test-Path -LiteralPath $exe) {
      $item = Get-Item -LiteralPath $exe
      Write-Info ("furler.exe: {0:N0} バイト、SHA-256 {1}" -f $item.Length, (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash)
    }
  }
  if ($Name -eq 'Package') {
    $dir = Join-Path (Join-Path $ProjectDir 'dist') 'release'
    foreach ($z in (Get-ChildItem -LiteralPath $dir -Filter 'Furler-*.zip' -ErrorAction SilentlyContinue)) {
      Write-Info ("配布物: {0}（{1:N0} バイト）" -f $z.FullName, $z.Length)
    }
  }
}

function Invoke-Main {
  New-Item -ItemType Directory -Force -Path $LogDir | Out-Null
  Write-Info "プロジェクト: $ProjectDir"
  $plan = New-Object System.Collections.ArrayList
  foreach ($s in $Step) {
    if ($s -eq 'All') {
      foreach ($x in @('Image', 'Test', 'Arm64', 'Audit', 'Release', 'TestTools', 'Package')) { [void]$plan.Add($x) }
    } else { [void]$plan.Add($s) }
  }
  # 作業が必要な段階の前に、イメージを用意する。
  if ($plan.Count -gt 0 -and $plan[0] -ne 'Image' -and $plan[0] -ne 'Clean') { $plan.Insert(0, 'Image') }
  if (-not (Test-Prerequisites)) { return 2 }
  if (-not (Test-FurlerNotRunning $plan)) { return 2 }
  $results = New-Object System.Collections.ArrayList
  foreach ($name in $plan) {
    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    $code = switch ($name) {
      'Image' { Step-Image }
      'Clean' { Step-Clean }
      default { Step-Workspace $name }
    }
    $watch.Stop()
    $ok = ($code -eq 0)
    [void]$results.Add([pscustomobject]@{ Step = $name; Result = $(if ($ok) { '成功' } else { "失敗（終了コード $code）" }); Seconds = [math]::Round($watch.Elapsed.TotalSeconds, 1) })
    if (-not $ok) {
      Write-Host ''
      $results | Format-Table -AutoSize | Out-String | Write-Host
      Write-Error ("{0} が失敗した。dist\logs\ の {1}_latest.log を確認する。" -f $name, $(if ($WorkspaceCommand.ContainsKey($name)) { $WorkspaceCommand[$name] } else { $name.ToLower() }))
      return 1
    }
    Show-Artifacts $name
  }
  Write-Host ''
  $results | Format-Table -AutoSize | Out-String | Write-Host
  Write-Info '完了。 ログは dist\logs\ にある。'
  return 0
}

exit (Invoke-Main)
