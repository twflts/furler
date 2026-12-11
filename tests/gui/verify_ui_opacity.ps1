<#
.SYNOPSIS
  区画ごとの背景の不透明度、入力欄の半透明、カーソルの色（ui 12、要件 ui/13.6、13.7、13.13〜13.19）の実機の確認のうち、
  Furler の操作と撮影を自動で行う。 手順と期待は docs\verification\ui_opacity_runbook.md。

.DESCRIPTION
  Windows の設定（テーマ、表示倍率、ハイ コントラスト、透明効果）は変えない。 利用者が設定してから、このスクリプトを実行する。
  このスクリプトが行うのは、Furler の設定ファイルの差し替え、Furler の起動と表示、キー入力、撮影、後始末だけである。
  共通の処理（退避と復元、表示、キー入力、撮影、記録）は tests\gui\verify_ui_lib.ps1 にある。

  設定: tests\gui\configs\config_opacity_<記号>.toml（ドッグフーディング用の設定のインデックスとホットキーに、外観の指定を足したもの）
    a  Mica、既定の不透明度（入力ボックス 100 %、ほか 0 %）
    b  Mica、入力ボックスの中 70 %
    c  Mica、全体 70 %、マージン 30 %、一覧のマージンだけ 0 %（README の例）
    d  Mica Alt、全体 50 %、選択した行 60 %
    e  Mica、状態の行を表示しない、一覧のマージン 50 %
    f  Mica、タイトルバー、入力ボックスの中 70 %
    g  Mica、全体の背景の色と、一覧の背景の色（一覧だけ 40 %）
    h  Mica、すべて 100 %（警告 ui.backdrop_hidden）
    k  Mica、ダーク、全体 60 %、入力ボックスの中 70 %
    i  素材なしで不透明度とカーソルの色（赤）を指定（警告 ui.opacity_ignored）
    j  素材なし、指定なし（従来の見た目に戻る）

  撮影（<番号>_<記号>[_<状態>].png）。 ケースごとに、検索語 a を入力して撮る。 次のケースでは、続けて撮る。
    _caret_end    End の直後（カーソルを末尾に置いた状態。 点滅の間隔より短い時間で撮る）     a b f k i
    _caret_start  Home の直後（末尾に、古いカーソルの跡が残らないか）                         a b f k i
    _selected     Shift+Home（検索語の選択）                                                  a b f k
    _dragging     マウスのドラッグで検索語を選択している途中（ボタンを押したまま）              b k
    _dragged      ボタンを離した後（選択の反転が見え、文字が読める）                            b k
    _inactive     別のウィンドウを前面にした状態                                              a b c
    _clicked      続けて、入力欄をマウスでクリックして戻した直後（カーソルが、指定の色で見え、   a b c
                  反転して薄く見えない。 2026-12-02 の手作業の確認で見つけた不具合）
  ケースは、1 回目だけ起動し、以降は表示中に F5 で読み直す（再起動なしの反映。 要件 ui/13.13）。

  自動にしない項目: IME（CorvusSKK）の変換中の表示（IME の操作は自動にしない）。 手順書のとおり、手作業で行う。
  Enter（実行）は送らない。 マウスは、入力欄の中のクリックとドラッグだけ（_clicked、_dragging）。

  実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 2 分）は、マウスとキーボードに触れない。
  結果は dist\verify\ui_opacity\<日時>[_<Label>]\ に出る（PNG、shots.csv、summary.txt、furler_log.txt）。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 初回の実行で不具合があれば、
     画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Cases
  実行するケースの記号を、カンマで区切った 1 つの文字列で指定する（例: b,c）。 既定は a,b,c,d,e,f,g,h,k,i,j。
  配列で受けない理由: powershell -File で起動すると、配列にならず、1 つの文字列として渡るため（2026-11-30 の実行）。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列（例: 150、dark）。
.PARAMETER SettleMs
  表示や再読み込みの後、撮影までに待つ時間（ミリ秒）。 既定 800。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[a-k](,[a-k])*$')][string]$Cases = 'a,b,c,d,e,f,g,h,k,i,j',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(100, 10000)][int]$SettleMs = 800
)

$ErrorActionPreference = 'Stop'
$CaseList = $Cases -split ','
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')

# カーソルを撮るケース（入力欄の描き方が異なる: a は不透明、b、f、k は半透明、i は素材なしで Furler が描く赤いカーソル）。
$CaretCases = @('a', 'b', 'f', 'k', 'i')
# 検索語の選択を撮るケース。
$SelectCases = @('a', 'b', 'f', 'k')
# マウスのドラッグでの選択を撮るケース（半透明の入力欄。 描き直しを、ボタンを押した間の移動だけにしたため）。
$DragCases = @('b', 'k')
# 非アクティブの状態を撮るケース。
$InactiveCases = @('a', 'b', 'c')

# カーソルを末尾、先頭の順に置いて撮る。 Send-Key の待ち（100 ミリ秒）と、Save-Shot の待ち（100 ミリ秒）の後に撮るため、
# 点滅の間隔（既定 530 ミリ秒）の前で、カーソルは表示の状態である（Furler は、入力のたびに点滅を数え直す）。
function Save-Caret([string]$Prefix) {
  Send-Key $VK.End
  Save-Shot "${Prefix}_caret_end" 'furler'
  Send-Key $VK.Home
  Save-Shot "${Prefix}_caret_start" 'furler'
  Send-Key $VK.End
}

# 検索語を選択した状態を撮り、選択を外す。
function Save-Selection([string]$Prefix) {
  Send-Key $VK.End
  Send-Key $VK.Home 1
  Save-Shot "${Prefix}_selected" 'furler'
  Send-Key $VK.End
}

foreach ($c in ($CaseList | Select-Object -Unique)) {
  $f = Join-Path $ProjectDir "tests\gui\configs\config_opacity_$c.toml"
  if (-not (Test-Path -LiteralPath $f)) { throw "ケースの設定がない: $f" }
}
Initialize-UiVerify -ProjectDir $ProjectDir -Area 'ui_opacity' -Label $Label -SettleMs $SettleMs
$summaryLines = @()
try {
  $index = 0
  foreach ($c in $CaseList) {
    $index++
    $prefix = '{0:D2}_{1}' -f $index, $c
    Write-Info "[$prefix] tests\gui\configs\config_opacity_$c.toml"
    Set-Case "config_opacity_$c.toml"
    if ($index -eq 1) {
      Start-Furler
    } else {
      Hide-Furler
      Show-Furler
      Invoke-Reload
      Clear-Query
    }
    Send-Text 'a'
    Save-Shot $prefix 'furler'
    if ($CaretCases -contains $c) { Save-Caret $prefix }
    if ($SelectCases -contains $c) { Save-Selection $prefix }
    if ($DragCases -contains $c) {
      Start-InputDrag
      Save-Shot "${prefix}_dragging" 'furler' -KeepCursor
      $summaryLines += "drag_${c}_selected: $script:DragSelected"
      Test-Check "OP-DRAG-$c" 'ui/13.7' "ケース ${c}: マウスのドラッグで、検索語が選択される（EM_GETSEL）" '選択あり（True）' "$script:DragSelected" ([bool]$script:DragSelected)
      Stop-InputDrag
      Save-Shot "${prefix}_dragged" 'furler'
      Send-Key $VK.End
    }
    if ($InactiveCases -contains $c) {
      Show-Decoy
      Start-Sleep -Milliseconds $SettleMs
      Save-Shot "${prefix}_inactive" 'decoy'
      Invoke-InputClick
      Save-Shot "${prefix}_clicked" 'furler'
    }
  }
  Hide-Furler

  # ---- 見て判断する項目（tests\gui\README.md の「背景の不透明度」） ----
  foreach ($m in @(
      @('OP-LOOK', '区画ごとの背景の不透明度、入力ボックスの半透明、選択行の不透明度、背景の色（ケース a〜k）'),
      @('OP-CARET', 'カーソルの色、位置、古いカーソルの跡（_caret_end、_caret_start）'),
      @('OP-SELECT', '検索語の選択の反転と、文字の読みやすさ（_selected、_dragging、_dragged）'),
      @('OP-INACTIVE', '非アクティブの見た目と、クリックで戻した直後のカーソル（_inactive、_clicked）'),
      @('OP-IME', 'IME の変換中の表示（IME の操作は自動にしない）')
    )) {
    Add-Check $m[0] 'ui/13' $m[1] '見て判断する項目' '手作業の手順書（docs\verification\ui_opacity_runbook.md）で確かめる' 'MANUAL'
  }
} finally {
  Complete-UiVerify -Summary (@("cases: $($CaseList -join ' ')") + $summaryLines)
}
