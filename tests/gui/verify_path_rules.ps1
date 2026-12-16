<#
.SYNOPSIS
  path-rules の実機の確認（4.2〜4.5、5.3、5.5、6.3）に使う試験用のフォルダーを作る、または片付ける。

.DESCRIPTION
  -Action Setup: %TEMP%\furler-pr-fixture に、次の試験用のフォルダーとファイルを作り、設定の例と期待を表示する。
    - normal.txt、hidden.txt（隠し）、system.txt（システム）、.git\config、subdir\deep.txt
    - hiddendir\inside.txt（隠しのフォルダー）
    - linktarget\target.txt と、root\junction -> linktarget（ジャンクション）
    - linktarget\back -> root（循環するジャンクション）
    - root\symlink -> linktarget（シンボリック リンク。 作成に権限がなければ、省略する）
    - short8\Long Folder Name With Spaces\file.txt（短い名前の確認用。 短い名前の表示も行う）
  -Action Cleanup: 試験用のフォルダーを削除する。 ジャンクションとリンクは、辿らずに、リンク自体だけを削除する。

  Furler の実行と結果の記録は、利用者が行う。 手順:
    1. -Action Setup を実行し、表示された設定を config.toml の [[indexes.index.definition]] に書く
    2. Furler を（再）起動または設定を再読み込みして、各検索語の結果を、表示の期待と比べる
    3. 結果を tests\gui\verify_template.md の形式で dist\verify\<日時>_path-rules.md に書く
    4. -Action Cleanup で片付ける

  ネットワーク ドライブ（5.5）の確認は、このスクリプトでは用意しない。 利用者が、ネットワーク ドライブ（または共有）を
  割り当てて、その場所を dir に書いた定義が警告つきで無効になり、他の定義が使われることを確認する。

  ※ 作成した環境に PowerShell がなかったため、このスクリプトは未実行で、構文の検査もできていない。
     最初の実行で不具合があれば、画面の出力を知らせてほしい。

.PARAMETER Action
  Setup または Cleanup。
.PARAMETER BaseDir
  試験用のフォルダーを作る場所。 既定は %TEMP%。

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File tests\gui\verify_path_rules.ps1 -Action Setup
#>
[CmdletBinding()]
param(
  [Parameter(Mandatory = $true)][ValidateSet('Setup', 'Cleanup')][string]$Action,
  [string]$BaseDir = $env:TEMP
)

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

$Fixture = Join-Path $BaseDir 'furler-pr-fixture'
$Root = Join-Path $Fixture 'root'
$Target = Join-Path $Fixture 'linktarget'
$Short8 = Join-Path $Fixture 'short8'

# リンク（ジャンクションとシンボリック リンク）か。 削除の前に、辿らないために使う。
function Test-Link([string]$Path) {
  $item = Get-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue
  return ($null -ne $item) -and (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)
}

# フォルダーの木から、リンクだけを先に削除する（リンクの先を消さない）
function Remove-LinksUnder([string]$Dir) {
  if (-not (Test-Path -LiteralPath $Dir)) { return }
  foreach ($e in Get-ChildItem -LiteralPath $Dir -Force -ErrorAction SilentlyContinue) {
    if (Test-Link $e.FullName) {
      [IO.Directory]::Delete($e.FullName, $false)
    }
    elseif ($e.PSIsContainer) {
      Remove-LinksUnder $e.FullName
    }
  }
}

if ($Action -eq 'Cleanup') {
  if (Test-Path -LiteralPath $Fixture) {
    # 隠し、システムの属性を外してから、リンクを外し、残りを削除する
    Remove-LinksUnder $Fixture
    Get-ChildItem -LiteralPath $Fixture -Recurse -Force -ErrorAction SilentlyContinue |
      ForEach-Object { try { & attrib.exe -h -s $_.FullName | Out-Null } catch { } }
    Remove-Item -LiteralPath $Fixture -Recurse -Force
    Write-Host "削除した: $Fixture"
  }
  else {
    Write-Host "ない: $Fixture"
  }
  return
}

if (Test-Path -LiteralPath $Fixture) {
  throw "すでにある: $Fixture（先に -Action Cleanup を実行する）"
}

New-Item -ItemType Directory -Force -Path $Root, $Target, $Short8 | Out-Null
Set-Content -LiteralPath (Join-Path $Root 'normal.txt') -Value 'normal'
Set-Content -LiteralPath (Join-Path $Root 'hidden.txt') -Value 'hidden'
Set-Content -LiteralPath (Join-Path $Root 'system.txt') -Value 'system'
& attrib.exe +h (Join-Path $Root 'hidden.txt')
& attrib.exe +s (Join-Path $Root 'system.txt')
New-Item -ItemType Directory -Force -Path (Join-Path $Root '.git'), (Join-Path $Root 'subdir'), (Join-Path $Root 'hiddendir') | Out-Null
Set-Content -LiteralPath (Join-Path $Root '.git\config') -Value 'git'
Set-Content -LiteralPath (Join-Path $Root 'subdir\deep.txt') -Value 'deep'
Set-Content -LiteralPath (Join-Path $Root 'hiddendir\inside.txt') -Value 'inside'
& attrib.exe +h (Join-Path $Root 'hiddendir')
Set-Content -LiteralPath (Join-Path $Target 'target.txt') -Value 'target'

# ジャンクション: 権限は要らない。 リンクの先から根へ戻る循環も作る
New-Item -ItemType Junction -Path (Join-Path $Root 'junction') -Target $Target | Out-Null
New-Item -ItemType Junction -Path (Join-Path $Target 'back') -Target $Root | Out-Null
$symlinkMade = $true
try {
  New-Item -ItemType SymbolicLink -Path (Join-Path $Root 'symlink') -Target $Target | Out-Null
}
catch {
  $symlinkMade = $false
  Write-Host 'シンボリック リンクは作れなかった（権限または開発者モードが必要）。 ジャンクションだけで確認する'
}

# 短い名前の確認用（8.3 名が有効なボリュームだけ）
$long = Join-Path $Short8 'Long Folder Name With Spaces'
New-Item -ItemType Directory -Force -Path $long | Out-Null
Set-Content -LiteralPath (Join-Path $long 'file.txt') -Value 'short'
$shortPath = $null
try {
  $shortPath = (New-Object -ComObject Scripting.FileSystemObject).GetFolder($long).ShortPath
}
catch { }
if (-not $shortPath) {
  # 8.3 名が無効なボリュームなどで取得できないとき、空の dir を設定に書かず、長い名前で代用する（D は、短い名前の確認にならない）。
  Write-Host '短い名前を取得できなかった。 設定 D は、長い名前で代用する'
  $shortPath = $long
}

Write-Host ''
Write-Host "試験用のフォルダー: $Fixture"
Write-Host ''
Write-Host '--- config.toml の例（[[indexes.index]] の中に書く。 index の設定の名前は、各自の config.toml に合わせる） ---'
$cfg = @"
[[indexes.index.definition]]   # A: 既定のオプション。 隠しは対象、システムは対象外、リンクは辿らない
dir = '$Root'

[[indexes.index.definition]]   # B: 隠しを対象外、システムを対象、リンクを辿る
dir = '$Root'
hidden = false
system = true
follow_links = true

[[indexes.index.definition]]   # C: 存在しないディレクトリ（警告つきで無効）
dir = '$Fixture\no-such-dir'

[[indexes.index.definition]]   # D: 短い名前で指定（長い名前に展開される）
dir = '$shortPath'

[[indexes.index.definition]]   # E: .git を除外
dir = '$Root'
exclude = ['.git']
"@
Write-Host $cfg
Write-Host ''
Write-Host '--- 期待（検索語は部分一致のモードで入力する） ---'
Write-Host '- A: normal、hidden、deep が出る。 system は出ない。 junction 配下の target は出ない（4.2、4.3、4.4）'
Write-Host '- B: hidden は出ない（隠しのフォルダー hiddendir の inside も出ない）。 system が出る。 junction 経由の target が出る（4.2〜4.4）'
Write-Host '- B: 循環（back）は 1 周で打ち切られ、警告が出る。 無限に増えない（4.5）'
Write-Host '- C: 警告が出て、A、B、D、E は使われる（5.3）'
Write-Host '- D: short8 の 8.3 名で指定しても file.txt が検索できる。 8.3 名が無効なボリュームでは、同じ設定のまま動く（6.3）'
Write-Host '- E: .git\config が出ない（3.5）'
if ($null -eq $shortPath) { Write-Host '  ※ 短い名前を取得できなかった。 D は、この環境では確認できない' }
if (-not $symlinkMade) { Write-Host '  ※ symlink は作っていない' }
Write-Host ''
Write-Host '確認が済んだら、-Action Cleanup で片付ける。'
