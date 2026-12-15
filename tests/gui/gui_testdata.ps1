<#
  試験の対象のフォルダー（%TEMP%\furler-v2\t）を作る。 設定の fixture（tests\gui\configs）が、このフォルダーを指す。
  verify_review_fixes.ps1 の Setup と、共通の処理（verify_ui_lib.ps1）が、ドット ソースで読み込んで使う。

  内容: furler_v2_item_001〜060.txt（items）、実行ファイルの複製（tools、amp）、& を含む名前（docs、amp）、PATH 上の mytool.cmd（bin）、
        孤立サロゲートの名前（odd）、リンク先のない .lnk（lnk）。 カレント ディレクトリの罠（cwdtrap\notepad.exe）は、Work の下。
  依存: dist\bin\test\echoargs.exe（build\build_run.ps1 -Step TestTools で作る）。 中身は決まった値のため、何度作っても同じ。
#>

function New-GuiDir([string]$Path) {
  if (-not (Test-Path -LiteralPath $Path)) { [void](New-Item -ItemType Directory -Path $Path -Force) }
}

# $Work: 作業のフォルダー（%TEMP%\furler-v2）。 $TestBin: echoargs.exe のあるフォルダー（dist\bin\test）。
function New-GuiTestData([string]$Work, [string]$TestBin) {
  $Root = Join-Path $Work 't'
  $Trap = Join-Path $Work 'cwdtrap'
  if (-not (Test-Path -LiteralPath (Join-Path $TestBin 'echoargs.exe'))) {
    throw "ファイルがない: $(Join-Path $TestBin 'echoargs.exe')（build\build_run.ps1 -Step TestTools を先に実行する）"
  }
  foreach ($d in @('items', 'bin', 'tools', 'amp', 'docs', 'odd', 'lnk', 'log')) { New-GuiDir (Join-Path $Root $d) }
  New-GuiDir $Trap
  1..60 | ForEach-Object { Set-Content -LiteralPath (Join-Path (Join-Path $Root 'items') ('furler_v2_item_{0:000}.txt' -f $_)) -Value 'x' }
  $echoargs = Join-Path $TestBin 'echoargs.exe'
  $notepad = Join-Path $env:windir 'System32\notepad.exe'
  Copy-Item -LiteralPath $echoargs -Destination (Join-Path (Join-Path $Root 'tools') 'furler_v2_echoargs.exe')
  Copy-Item -LiteralPath $notepad -Destination (Join-Path (Join-Path $Root 'tools') 'furler_v2_other.exe')
  # A3: ファイル名に & を含む（cmd.exe 経由の注入の確認。 中身は、メモ帳）。
  Copy-Item -LiteralPath $notepad -Destination (Join-Path (Join-Path $Root 'amp') 'furler_v2_a&calc.exe')
  # A4: PATH 上の mytool.cmd と、& を含む対象。 カレント ディレクトリに置く notepad.exe の罠（中身は echoargs）。
  Set-Content -LiteralPath (Join-Path (Join-Path $Root 'bin') 'mytool.cmd') -Value ('@echo off' + "`r`n" + 'echo %* >> "' + $Work + '\mytool.txt"') -Encoding ASCII
  Set-Content -LiteralPath (Join-Path (Join-Path $Root 'docs') 'furler_v2_a&b.txt') -Value 'x'
  Set-Content -LiteralPath (Join-Path (Join-Path $Root 'docs') 'furler_v2_plain.txt') -Value 'x'
  Copy-Item -LiteralPath $echoargs -Destination (Join-Path $Trap 'notepad.exe')
  # A2: 孤立サロゲートを含む名前（U+D800）。 .NET は UTF-16 のまま Win32 に渡す。
  $odd = '\\?\' + (Join-Path $Root 'odd') + '\furler_v2_' + [char]0x61 + [char]0xD800 + '.txt'
  [System.IO.File]::WriteAllText($odd, 'x')
  # A5: リンク先のない .lnk。 作成の時点でリンク先が存在しないと、LinkInfo が入らず、判定できないことがある。
  # そのため、リンク先を作ってから .lnk を作り、リンク先を削除する（2 つ: furler_v2_broken と furler_v2_broken_nolinkinfo）。
  $gone = Join-Path $Work 'gone'
  New-GuiDir $gone
  $goneExe = Join-Path $gone 'furler_v2_missing.exe'
  Copy-Item -LiteralPath $notepad -Destination $goneExe
  $shell = New-Object -ComObject WScript.Shell
  $lnk = $shell.CreateShortcut((Join-Path (Join-Path $Root 'lnk') 'furler_v2_broken.lnk'))
  $lnk.TargetPath = $goneExe
  $lnk.Save()
  Remove-Item -LiteralPath $goneExe -Force
  $lnk2 = $shell.CreateShortcut((Join-Path (Join-Path $Root 'lnk') 'furler_v2_broken_nolinkinfo.lnk'))
  $lnk2.TargetPath = 'C:\furler-v2-nonexistent\missing.exe'
  $lnk2.Save()
}

# 試験の対象が揃っていなければ作る（items に 60 件あれば、何もしない）。
function Initialize-GuiTestData([string]$ProjectDir) {
  $work = Join-Path $env:TEMP 'furler-v2'
  # フォルダーの有無でなく、items のファイル数で判定する（Restore は、ファイルだけを消し、空のフォルダーが残る）。
  $items = @(Get-ChildItem -LiteralPath (Join-Path (Join-Path $work 't') 'items') -File -ErrorAction SilentlyContinue)
  if ($items.Count -ne 60) {
    $bin = Join-Path $ProjectDir 'dist\bin\test'
    if (-not (Test-Path -LiteralPath (Join-Path $bin 'echoargs.exe'))) {
      # echoargs.exe を使わない確認（UI の外観など）は、試験の対象がなくても動く。 使う設定では、Furler が警告を出す。
      Write-Warning "試験の対象を作れない（echoargs.exe がない: $bin）。 build\build_run.ps1 -Step TestTools を先に実行する。"
      return
    }
    New-GuiTestData $work $bin
  }
}

# ---------------------------------------------------------------------------
# UI の確認（verify_ui_*.ps1）用の試験データ: %TEMP%\furler-v2\ui。 利用者の環境（スタート メニュー、%USERPROFILE%、D:\Tools、
# Program Files）に依存しないように、設定（tests\gui\configs）は、このフォルダーを指す。
#   apps     furler_ui_app_01〜12.exe（メモ帳、ペイント、電卓の複製。 アイコンが異なる）と、furler_runapp.exe（メモ帳の複製）
#   apps2    furler_ui_pf_01〜03.exe（Program Files の代わり。 インデックス Apps が、常に走査する）
#   menu     furler_menu_a1〜a4.lnk（メモ帳へ）と、furler_menu_a5、a6.url（スタート メニューの代わり）
#   kinds    ファイルとフォルダーを、名前の順に交互に 12 件と、フォルダー furler_k_b2 へのジャンクション furler_k_appli_junction
#   args     furler_arg_exe.exe（メモ帳の複製）、furler_arg_bat.bat、furler_arg_cmd.cmd、furler_arg_lnk.lnk（メモ帳へ）、
#            furler_arg_txt.txt、furler_arg_two.txt（方法の選択で、対象を替える確認用）、furler_arg_mix.log（内蔵の方法と外部アプリケーションの混在の確認用）、furler_arg_md.md（引数入力のモードに入れる拡張子の確認。 actions 6。 verify_actions_args.ps1）、furler_arg_ea.exe（echoargs の複製。 既定の方法の確認用）、furler_arg_long_xxx….exe（名前が長い。 ラベルの幅の確認用）
#   apps2\furler_locked  読めないフォルダー（走査の警告 scan.access_denied の試験用。 Lock-GuiFolder で読めなくする。
#                        インデックス Extra（apps）は、これを走査しない）
# 検索語 a、furler_runapp、appli は、このデータの名前に一致する。
# ---------------------------------------------------------------------------

function Get-GuiUiRoot { Join-Path (Join-Path $env:TEMP 'furler-v2') 'ui' }

# 現在のユーザーの SID（icacls の指定に使う）。
function Get-CurrentUserSid { [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value }

# フォルダーを、現在のユーザーが読めないようにする（拒否の ACE を足す）。 Unlock-GuiFolder で戻す。
function Lock-GuiFolder([string]$Path) {
  $sid = Get-CurrentUserSid
  & icacls.exe $Path /deny "*${sid}:(RX)" | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "フォルダーを読めなくできない: $Path" }
}

# Lock-GuiFolder の拒否の ACE を外す（ない場合も、エラーにしない）。
function Unlock-GuiFolder([string]$Path) {
  if (-not (Test-Path -LiteralPath $Path)) { return }
  $sid = Get-CurrentUserSid
  & icacls.exe $Path /remove:d "*${sid}" | Out-Null
}

# フォルダーを一覧できないか（読めないフォルダーの確認）。
function Test-GuiFolderDenied([string]$Path) {
  try {
    [void](Get-ChildItem -LiteralPath $Path -ErrorAction Stop)
    return $false
  } catch {
    return $true
  }
}

function New-GuiUiData {
  $ui = Get-GuiUiRoot
  $apps = Join-Path $ui 'apps'
  $apps2 = Join-Path $ui 'apps2'
  $menu = Join-Path $ui 'menu'
  $kinds = Join-Path $ui 'kinds'
  $argsDir = Join-Path $ui 'args'
  $locked = Join-Path $apps2 'furler_locked'
  foreach ($d in @($apps, $apps2, $menu, $kinds, $argsDir, $locked)) { New-GuiDir $d }

  # アイコンが異なる実行ファイル。 なければ、メモ帳で代える（Windows の版による）。
  $sys = Join-Path $env:windir 'System32'
  $notepad = Join-Path $sys 'notepad.exe'
  $sources = @($notepad)
  foreach ($n in @('mspaint.exe', 'calc.exe')) {
    $p = Join-Path $sys $n
    if (Test-Path -LiteralPath $p) { $sources += $p }
  }
  foreach ($i in 1..12) {
    $dst = Join-Path $apps ('furler_ui_app_{0:00}.exe' -f $i)
    Copy-Item -LiteralPath $sources[($i - 1) % $sources.Count] -Destination $dst -Force
  }
  Copy-Item -LiteralPath $notepad -Destination (Join-Path $apps 'furler_runapp.exe') -Force
  foreach ($i in 1..3) {
    Copy-Item -LiteralPath $notepad -Destination (Join-Path $apps2 ('furler_ui_pf_{0:00}.exe' -f $i)) -Force
  }

  # スタート メニューの代わり: lnk（メモ帳へ）と url。
  $shell = New-Object -ComObject WScript.Shell
  foreach ($i in 1..4) {
    $lnk = $shell.CreateShortcut((Join-Path $menu ('furler_menu_a{0}.lnk' -f $i)))
    $lnk.TargetPath = $notepad
    $lnk.Save()
  }
  foreach ($i in 5..6) {
    Set-Content -LiteralPath (Join-Path $menu ('furler_menu_a{0}.url' -f $i)) -Value ('[InternetShortcut]' + "`r`n" + 'URL=https://example.invalid/') -Encoding ASCII
  }

  # 種類の確認用: 名前の順に、ファイルとフォルダーが交互に並ぶ（フォルダーを先に並べると、順序が変わる）。
  $letters = 'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l'
  foreach ($i in 0..11) {
    $name = 'furler_k_{0}{1}' -f $letters[$i], ($i + 1)
    if ($i % 2 -eq 0) {
      Set-Content -LiteralPath (Join-Path $kinds ($name + '.txt')) -Value 'x'
    } else {
      New-GuiDir (Join-Path $kinds $name)
    }
  }
  # 引数入力のモードの確認用: 拡張子ごとに 1 件。 どれも、実行しない（Tab で、引数入力のモードに入るかだけを見る）。
  Copy-Item -LiteralPath $notepad -Destination (Join-Path $argsDir 'furler_arg_exe.exe') -Force
  Set-Content -LiteralPath (Join-Path $argsDir 'furler_arg_bat.bat') -Value '@echo off' -Encoding ASCII
  Set-Content -LiteralPath (Join-Path $argsDir 'furler_arg_cmd.cmd') -Value '@echo off' -Encoding ASCII
  $argLnk = $shell.CreateShortcut((Join-Path $argsDir 'furler_arg_lnk.lnk'))
  $argLnk.TargetPath = $notepad
  $argLnk.Save()
  Set-Content -LiteralPath (Join-Path $argsDir 'furler_arg_txt.txt') -Value 'x'
  Set-Content -LiteralPath (Join-Path $argsDir 'furler_arg_two.txt') -Value 'x'
  Set-Content -LiteralPath (Join-Path $argsDir 'furler_arg_mix.log') -Value 'x'
  Set-Content -LiteralPath (Join-Path $argsDir 'furler_arg_md.md') -Value 'x'
  # 長いラベルの確認用（ui 3.17。 全体レビュー UIR-03）: 名前が 100 文字を超える、メモ帳の複製（Tab で、引数入力のモードに入る。 実行しない）。
  Copy-Item -LiteralPath $notepad -Destination (Join-Path $argsDir ('furler_arg_long_' + ('x' * 90) + '.exe')) -Force
  # 既定の方法の確認用（actions 6.12）: echoargs の複製。 open で実行すると、echoargs が、入力した引数だけを書く（外部アプリケーションなら、書式の引数も付く）。
  if ($env:FURLER_TEST_BIN -and (Test-Path -LiteralPath (Join-Path $env:FURLER_TEST_BIN 'echoargs.exe'))) {
    Copy-Item -LiteralPath (Join-Path $env:FURLER_TEST_BIN 'echoargs.exe') -Destination (Join-Path $argsDir 'furler_arg_ea.exe') -Force
  }
  $junction = Join-Path $kinds 'furler_k_appli_junction'
  if (-not (Test-Path -LiteralPath $junction)) {
    [void](New-Item -ItemType Junction -Path $junction -Target (Join-Path $kinds 'furler_k_b2'))
  }
}

# UI の試験データが揃っていなければ作る（apps に 13 件の exe、menu に 6 件、kinds に 13 件、args に 10 件あれば、何もしない）。
# 各 verify_ui_*.ps1 と verify_actions_args.ps1 は、Initialize-UiVerify から、これを呼ぶ（手で作る必要はない）。
function Initialize-GuiUiData {
  $ui = Get-GuiUiRoot
  $apps = @(Get-ChildItem -LiteralPath (Join-Path $ui 'apps') -File -ErrorAction SilentlyContinue).Count
  $menu = @(Get-ChildItem -LiteralPath (Join-Path $ui 'menu') -File -ErrorAction SilentlyContinue).Count
  $kinds = @(Get-ChildItem -LiteralPath (Join-Path $ui 'kinds') -Force -ErrorAction SilentlyContinue).Count
  $argsCount = @(Get-ChildItem -LiteralPath (Join-Path $ui 'args') -File -ErrorAction SilentlyContinue).Count
  if (($apps -ne 13) -or ($menu -ne 6) -or ($kinds -ne 13) -or ($argsCount -ne 10)) { New-GuiUiData }
}

# ---------------------------------------------------------------------------
# 索引の対象のオプションの確認（verify_index_options.ps1）用の試験データ: %TEMP%\furler-v2\p。 実行のたびに作り、終わりに消す。
#   root\pr_normal.txt、pr_hidden.txt（隠し）、pr_system.txt（システム）、.git\pr_gitfile.txt、subdir\pr_deep.txt、
#   hiddendir（隠し）\pr_inside.txt、junction -> linktarget（ジャンクション）
#   linktarget\pr_target.txt、back -> root（循環するジャンクション）
#   short8\Long Folder Name With Spaces\pr_short.txt（8.3 名の確認用）
# ---------------------------------------------------------------------------

function Get-GuiIndexRoot { Join-Path (Join-Path $env:TEMP 'furler-v2') 'p' }

# 試験データを作り、short8 の下のフォルダーの 8.3 名（取得できなければ $null）を返す。
function New-GuiIndexData {
  $base = Get-GuiIndexRoot
  $root = Join-Path $base 'root'
  $target = Join-Path $base 'linktarget'
  $long = Join-Path (Join-Path $base 'short8') 'Long Folder Name With Spaces'
  foreach ($d in @($root, $target, $long, (Join-Path $root '.git'), (Join-Path $root 'subdir'), (Join-Path $root 'hiddendir'))) { New-GuiDir $d }
  Set-Content -LiteralPath (Join-Path $root 'pr_normal.txt') -Value 'normal'
  Set-Content -LiteralPath (Join-Path $root 'pr_hidden.txt') -Value 'hidden'
  Set-Content -LiteralPath (Join-Path $root 'pr_system.txt') -Value 'system'
  Set-Content -LiteralPath (Join-Path $root '.git\pr_gitfile.txt') -Value 'git'
  Set-Content -LiteralPath (Join-Path $root 'subdir\pr_deep.txt') -Value 'deep'
  Set-Content -LiteralPath (Join-Path $root 'hiddendir\pr_inside.txt') -Value 'inside'
  Set-Content -LiteralPath (Join-Path $target 'pr_target.txt') -Value 'target'
  Set-Content -LiteralPath (Join-Path $long 'pr_short.txt') -Value 'short'
  & attrib.exe +h (Join-Path $root 'pr_hidden.txt') | Out-Null
  & attrib.exe +s (Join-Path $root 'pr_system.txt') | Out-Null
  & attrib.exe +h (Join-Path $root 'hiddendir') | Out-Null
  # ジャンクション: 権限は要らない。 リンクの先から根へ戻る循環も作る。
  [void](New-Item -ItemType Junction -Path (Join-Path $root 'junction') -Target $target)
  [void](New-Item -ItemType Junction -Path (Join-Path $target 'back') -Target $root)
  try {
    return (New-Object -ComObject Scripting.FileSystemObject).GetFolder($long).ShortPath
  } catch {
    return $null
  }
}

# 試験データを消す。 リンクを先に外す（リンクの先を消さない。 循環を辿らない）。
function Remove-GuiIndexData {
  $base = Get-GuiIndexRoot
  if (-not (Test-Path -LiteralPath $base)) { return }
  foreach ($link in @((Join-Path (Join-Path $base 'root') 'junction'), (Join-Path (Join-Path $base 'linktarget') 'back'))) {
    if (Test-Path -LiteralPath $link) { [IO.Directory]::Delete($link, $false) }
  }
  Remove-Item -LiteralPath $base -Recurse -Force
}
