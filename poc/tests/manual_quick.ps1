<#
.SYNOPSIS
  利用者の操作が要る PoC を、短時間（約 15 分）で行う対話式のスクリプト。
.DESCRIPTION
  画面の確認が要る項目だけを、利用者に尋ねる。ツールで測れる項目は自動で記録する。
  回答は dist\verify\poc\<日時>_<Tag>_manual\answers.md に保存される。 回答の入力に Enter だけを押すと、その質問は「未実施」になる。

  Mock          PoC-09 操作モック（約 8 分）。 表示形式の比較、偽装された名前の識別、100 万件の応答、全体の評価
  Assoc         PoC-08 関連付けの実行と前面化（約 2 分）、昇格の確認（UAC。約 1 分）
  Distribution  PoC-11 インターネットの印（Mark of the Web）つきの実行ファイルの警告（約 2 分）
  OneDrive      PoC-07 OneDrive など実環境での監視（約 1 分。自動）。 -IncludeOneDrive が要る

  PoC-06 は完了している。 PoC-07 のそれ以外、PoC-10 は自動のスクリプト（poc07_watch.ps1、poc10_footprint.ps1）。
.PARAMETER Parts
  実行する部分。 既定は Mock、Assoc、Distribution。
.PARAMETER IncludeOneDrive
  OneDrive の同期フォルダーに、一時のファイル（約 250 件、すぐに削除）を作って監視を試験する。 同期の通信が発生する。
.PARAMETER ExtraWatchRoot
  同じ監視の試験を行う追加の場所（USB メモリ、ネットワーク ドライブなど）。 複数指定できる。
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File poc\tests\manual_quick.ps1
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File poc\tests\manual_quick.ps1 -Parts Mock
#>
[CmdletBinding()]
param(
  [string]$BinDir = '',
  [string]$Tag = 'win',
  [string[]]$Parts = @('Mock', 'Assoc', 'Distribution'),
  [switch]$IncludeOneDrive,
  [string[]]$ExtraWatchRoot = @()
)
# -File で渡すと、カンマ区切りの配列が 1 つの文字列になるため、ここで分割する。
$Parts = @($Parts | ForEach-Object { "$_" -split ',' } | Where-Object { $_ -ne '' })
$ExtraWatchRoot = @($ExtraWatchRoot | ForEach-Object { "$_" -split ',' } | Where-Object { $_ -ne '' })
foreach ($part in $Parts) {
  if (@('Mock', 'Assoc', 'Distribution', 'OneDrive') -notcontains $part) {
    Write-Error "Parts に未知の値: $part。 使える値は Mock、Assoc、Distribution、OneDrive。"
    exit 2
  }
}
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $here 'common.ps1')
Initialize-PocTest -Name 'manual' -HereDir $here -BinDir $BinDir -Tag $Tag -Size 'Normal'
$ctx = $global:PocCtx
$answers = New-Object System.Collections.ArrayList
$work = Join-Path $env:TEMP ("poc-manual-{0}" -f $PID)
New-Item -ItemType Directory -Force -Path $work | Out-Null

# 回答の一覧を answers.md に保存する。 質問ごとに呼び、途中で中断しても、それまでの回答が残るようにする。
function Save-Answers {
  $lines = New-Object System.Collections.ArrayList
  [void]$lines.Add('# 利用者の操作が要る PoC の回答')
  [void]$lines.Add('')
  [void]$lines.Add("- 実施日時: $($ctx.Start.ToString('yyyy-MM-dd HH:mm:ss zzz'))、識別: $Tag、部分: $($Parts -join '、')")
  [void]$lines.Add('')
  [void]$lines.Add('| ID | 質問 | 回答 |')
  [void]$lines.Add('| --- | --- | --- |')
  foreach ($a in $answers) { [void]$lines.Add(("| {0} | {1} | {2} |" -f $a.Id, ($a.Question -replace '\|', '/'), (("$($a.Answer)") -replace '\|', '/' -replace "`r?`n", ' '))) }
  Write-Utf8 (Join-Path $ctx.OutDir 'answers.md') ($lines -join "`r`n")
}

# 選択式の質問。 番号を入力する。 Enter だけなら「未実施」。
function Ask-Choice {
  param([string]$Id, [string]$Question, [string[]]$Choices)
  Write-Host ''
  Write-Host ("[{0}] {1}" -f $Id, $Question)
  for ($i = 0; $i -lt $Choices.Count; $i++) { Write-Host ("  {0}: {1}" -f ($i + 1), $Choices[$i]) }
  $answer = ''
  while ($true) {
    $in = Read-Host '番号（Enter でスキップ）'
    if ($in -eq '') { $answer = '未実施'; break }
    $n = 0
    if ([int]::TryParse($in, [ref]$n) -and $n -ge 1 -and $n -le $Choices.Count) { $answer = $Choices[$n - 1]; break }
    Write-Host '範囲内の番号を入力する。'
  }
  [void]$answers.Add([pscustomobject]@{ Id = $Id; Question = $Question; Answer = $answer })
  Save-Answers
}

# 自由記述の質問。 Enter だけなら空欄。
function Ask-Text {
  param([string]$Id, [string]$Question)
  Write-Host ''
  $in = Read-Host ("[{0}] {1}（Enter でスキップ）" -f $Id, $Question)
  [void]$answers.Add([pscustomobject]@{ Id = $Id; Question = $Question; Answer = $in })
  Save-Answers
}

function Wait-Enter {
  param([string]$Message)
  Read-Host $Message | Out-Null
}

# ---- PoC-09 操作モック ----------------------------------------------------------------

function Invoke-MockPart {
  Write-Info '【PoC-09 操作モック】約 8 分'
  # 偽装された名前のファイル（攻撃の事例）が無ければ作る。
  Invoke-PocCase -Id 'M09_prep' -Title '攻撃の事例のファイルの作成' -Exe 'poc-exec.exe' -TimeoutSec 120 -ArgList @('make-files')
  Write-Host ''
  Write-Host '次のモックが起動する。 下の 4 つを順に試す（各 1〜2 分）。 終わったら、この画面に戻って Enter を押す（モックは自動で終了する）。'
  Write-Host '  1. 呼び出し: Win+Ctrl+I で表示と非表示。 「note」など 2〜3 文字を入力して Enter で起動できるか'
  Write-Host '  2. 表示形式の比較: F7 を押すたびに、表示 A → B → C と切り替わる（状態表示に出る）。 「exe」「pay」「invoice」で検索し、'
  Write-Host '     偽装された名前（拡張子を偽ったファイルや、見えない文字を含むファイル）が見分けやすいのはどれか'
  Write-Host '  3. 100 万件の応答: F3 で 3 つ目のインデックス（合成 100 万件）に切り替え、文字を入力して、応答の速さを確かめる'
  Write-Host '  4. 検索モード: F2 で切り替え、ワイルドカード（*.exe）と正規表現（^re）を試す'
  Wait-Enter '準備ができたら Enter を押す（モックが起動する）'
  $mockArgs = (@('--source', 'startmenu', '--source', 'evil', '--source', 'synthetic:1000000') | ForEach-Object { ConvertTo-QuotedArg $_ }) -join ' '
  $mock = Start-Process -FilePath (Join-Path $ctx.BinDir 'poc-mock.exe') -ArgumentList $mockArgs -WorkingDirectory $ctx.BinDir -PassThru
  Wait-Enter '試し終わったら、この画面に戻って Enter を押す'
  if (-not $mock.HasExited) { Stop-Process -Id $mock.Id -Force -ErrorAction SilentlyContinue }
  Ask-Choice -Id 'M09_1' -Question '起動の操作（数文字の入力と Enter）の回数と速さ' -Choices @('快適', '許容できる', '不満')
  Ask-Choice -Id 'M09_2' -Question '表示形式で、最も見やすかったもの' -Choices @('A（パスは名前の右、拡張子は太字、記号はコード）', 'B（パスは 2 行目、拡張子は色、記号は名前）', 'C（パスは右端、拡張子は下線、記号はコード）', 'どれも良くない')
  Ask-Choice -Id 'M09_3' -Question '最も見やすかった形式で、偽装された名前を見分けられたか' -Choices @('すべて見分けられた', '見分けられないものがあった', '試さなかった')
  Ask-Text -Id 'M09_3b' -Question '見分けられなかった名前があれば書く'
  Ask-Choice -Id 'M09_4' -Question '100 万件のインデックスでの入力の応答' -Choices @('快適', '許容できる', '遅い', '試さなかった')
  Ask-Choice -Id 'M09_5' -Question '全体の印象（5: 満足、1: 不満）' -Choices @('5', '4', '3', '2', '1')
  Ask-Text -Id 'M09_6' -Question '困った点、足りない機能'
}

# ---- PoC-08 関連付け、昇格 ------------------------------------------------------------

function New-SampleFiles {
  param([string]$Dir)
  New-Item -ItemType Directory -Force -Path $Dir | Out-Null
  [System.IO.File]::WriteAllText((Join-Path $Dir 'sample.txt'), 'poc')
  [System.IO.File]::WriteAllText((Join-Path $Dir 'sample.html'), '<html><body>poc</body></html>')
  # 1x1 ピクセルの PNG
  [System.IO.File]::WriteAllBytes((Join-Path $Dir 'sample.png'), [Convert]::FromBase64String('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=='))
  # 関連付けの確認が目的の最小の PDF（ビューアーが壊れた PDF として扱う場合がある）
  [System.IO.File]::WriteAllText((Join-Path $Dir 'sample.pdf'), "%PDF-1.1`n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj`n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj`n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>endobj`ntrailer<</Root 1 0 R>>`n")
  $shell = New-Object -ComObject WScript.Shell
  $link = $shell.CreateShortcut((Join-Path $Dir 'sample.lnk'))
  $link.TargetPath = Join-Path $env:SystemRoot 'System32\notepad.exe'
  $link.Save()
  New-Item -ItemType Directory -Force -Path (Join-Path $Dir 'sample_folder') | Out-Null
}

function Invoke-AssocPart {
  Write-Info '【PoC-08 関連付けの実行と昇格】約 3 分'
  $samples = Join-Path $work 'samples'
  New-SampleFiles -Dir $samples
  Write-Host ''
  Write-Host '6 種類のファイル（txt、html、png、pdf、lnk、フォルダー）を、続けて開く。 各アプリケーションの起動を待つので約 15 秒かかる。 手を触れずに待つ。'
  Wait-Enter '準備ができたら Enter を押す'
  $targets = @('sample.txt', 'sample.html', 'sample.png', 'sample.pdf', 'sample.lnk', 'sample_folder') | ForEach-Object { Join-Path $samples $_ }
  Invoke-PocCase -Id 'M08_assoc' -Title '関連付けの実行と前面化' -Exe 'poc-exec.exe' -TimeoutSec 180 -ArgList (@('assoc') + $targets)
  $report = Join-Path $ctx.OutDir 'M08_assoc_stdout.log'
  if (Test-Path -LiteralPath $report) { Get-Content -LiteralPath $report -Encoding UTF8 | Where-Object { $_ -like '|*' } | ForEach-Object { Write-Host $_ } }
  Wait-Enter '開いたウィンドウをすべて閉じてから Enter を押す'
  Ask-Choice -Id 'M08_1' -Question '開いたアプリケーションが、毎回、最前面に出たか（上の表の「前面に出たか」とは別に、目で見た印象）' -Choices @('毎回出た', '出ないものがあった', '確認できなかった')
  Ask-Text -Id 'M08_1b' -Question '出なかったものがあれば、種類を書く'
  Write-Host ''
  Write-Host '昇格の確認（UAC）を 2 回表示する。 1 回目は「はい」、2 回目は「いいえ」を選ぶ。 1 回目に開いたコマンド プロンプトは閉じる。'
  Wait-Enter '準備ができたら Enter を押す'
  $cmd = Join-Path $env:SystemRoot 'System32\cmd.exe'
  Invoke-PocCase -Id 'M08_uac_yes' -Title '昇格を要求（はい）' -Exe 'poc-exec.exe' -TimeoutSec 120 -ArgList @('elevate', '--target', $cmd, '--verb', 'runas')
  Invoke-PocCase -Id 'M08_uac_no' -Title '昇格を要求（いいえ）' -Exe 'poc-exec.exe' -TimeoutSec 120 -ArgList @('elevate', '--target', $cmd, '--verb', 'runas')
}

# ---- PoC-11 配布と実行制限 ------------------------------------------------------------

function Invoke-DistributionPart {
  Write-Info '【PoC-11 配布と実行制限】約 3 分'
  $dir = Join-Path $work 'dist'
  New-Item -ItemType Directory -Force -Path $dir | Out-Null
  $source = Join-Path $ctx.BinDir 'argecho.exe'
  $withMark = Join-Path $dir 'furler_motw.exe'
  $without = Join-Path $dir 'furler_local.exe'
  Copy-Item -LiteralPath $source -Destination $withMark
  Copy-Item -LiteralPath $source -Destination $without
  # ブラウザーでダウンロードしたファイルと同じ印（ZoneId=3: インターネット）を付ける。
  Set-Content -LiteralPath $withMark -Stream Zone.Identifier -Value "[ZoneTransfer]", "ZoneId=3"
  $stream = Get-Content -LiteralPath $withMark -Stream Zone.Identifier -ErrorAction SilentlyContinue
  [void]$answers.Add([pscustomobject]@{ Id = 'M11_mark'; Question = '印（Zone.Identifier）の書き込み'; Answer = ($stream -join ' ') })
  Save-Answers
  Write-Host ''
  Write-Host '署名のない実行ファイルを 2 つ実行する（印あり、印なし）。 警告や確認が出たら、内容を読み、実行を続けられる場合は続ける。'
  foreach ($item in @(@{ Id = 'M11_motw'; Path = $withMark; Label = '印あり（インターネットから取得した扱い）' }, @{ Id = 'M11_local'; Path = $without; Label = '印なし（ローカルのコピー）' })) {
    Wait-Enter ("{0} を実行する。 準備ができたら Enter を押す" -f $item.Label)
    $outcome = '実行できた'
    try { Start-Process -FilePath $item.Path -ArgumentList 'poc' -Wait -ErrorAction Stop } catch { $outcome = "実行できなかった: $($_.Exception.Message)" }
    [void]$answers.Add([pscustomobject]@{ Id = $item.Id + '_result'; Question = $item.Label + ' の起動（自動記録）'; Answer = $outcome })
    Save-Answers
    Ask-Choice -Id ($item.Id + '_ui') -Question ($item.Label + ' で表示されたもの') -Choices @('何も表示されなかった', '確認のダイアログ（このファイルを実行しますか、など）', 'SmartScreen の画面（Windows によって PC が保護されました）', '実行がブロックされた', 'その他')
    Ask-Text -Id ($item.Id + '_note') -Question '表示された文言と、実行を続ける操作（あれば）'
  }
  Ask-Choice -Id 'M11_sac' -Question 'Windows セキュリティ > アプリとブラウザー コントロール > スマート アプリ コントロールの状態' -Choices @('オフ', '評価中', 'オン', '項目がない、または不明')
}

# ---- PoC-07 実環境の監視 --------------------------------------------------------------

function Invoke-WatchPart {
  Write-Info '【PoC-07 実環境の監視】約 1 分（自動）'
  $roots = New-Object System.Collections.ArrayList
  if ($IncludeOneDrive -or $Parts -contains 'OneDrive') {
    if ($env:OneDrive -and (Test-Path -LiteralPath $env:OneDrive)) {
      Write-Host ''
      Write-Host "OneDrive の同期フォルダー（$env:OneDrive）の下に、一時のファイル（約 250 件）を作って、すぐに削除する。 同期の通信が発生する。"
      $yes = Read-Host '続けるか（y / n）'
      if ($yes -eq 'y') { [void]$roots.Add($env:OneDrive) }
    } else { Write-Info 'OneDrive の同期フォルダーが見つからない。 スキップする' }
  }
  foreach ($extra in $ExtraWatchRoot) { [void]$roots.Add($extra) }
  $n = 0
  foreach ($root in $roots) {
    $n++
    Invoke-PocCase -Id ("M07_watch_{0}" -f $n) -Title ("実環境の監視: {0}" -f $root) -Exe 'poc-watch.exe' -TimeoutSec 300 -Check 'Selftest' -ArgList @('selftest', $root, '--ops', '50')
  }
  if ($roots.Count -eq 0) { Write-Info '対象の場所がない。 スキップする' }
}

try {
  if ($Parts -contains 'Mock') { Invoke-MockPart }
  if ($Parts -contains 'Assoc') { Invoke-AssocPart }
  if ($Parts -contains 'Distribution') { Invoke-DistributionPart }
  if (($Parts -contains 'OneDrive') -or $IncludeOneDrive -or $ExtraWatchRoot.Count -gt 0) { Invoke-WatchPart }
} finally {
  Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
  Save-Answers
}
$exitCode = Complete-PocTest
exit $exitCode
