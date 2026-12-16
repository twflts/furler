<#
.SYNOPSIS
  設定の再設計（config-redesign。 0.2.0）の実機の確認を、自動で行う。 共通の処理は tests\gui\verify_ui_lib.ps1。

.DESCRIPTION
  設定（tests\gui\configs\。 インデックスは %TEMP%\furler-v2\ui\apps の exe）:
    legacy\config_redesign_old.toml  0.1.x の構文（default_index、[[index]]、[keys] の "none"）
    config_redesign_new.toml         上を furler-inspect --migrate-config で変換した内容（既定のキー + C-z を block）
    config_redesign_pass.toml        C-a を passthrough にする
    config_redesign_classic.toml     classic、背景の素材なし
    config_redesign_modern.toml      modern、背景の素材なし

  手順と期待:
    N1  旧い構文で起動し、furler_runapp を入力する    → 旧キーの診断（config.migrated_key）が出る。 インデックスは 0 件（index.none_valid）。
                                                       Furler は起動して表示できる。 検索結果は空
    N2  新しい構文に、F5 で読み直す                    → 旧キーの診断が出ない。 furler_runapp が見つかる（選択した候補のパスで判定）
    N3  C-z（block）                                   → 入力した文字が、取り消されない（block は、入力欄にも渡さない）
    N4  既定のキーで C-a                               → カーソルが先頭へ動く（選択 0,0）
    N5  C-a を passthrough にして F5、C-a              → 先頭へ動かない（既定の割り当てが外れ、入力欄の通常の処理になる）
    N6  classic、modern（素材なし）の撮影               → 手作業で、0.1.1 のビルドの撮影と比べる（MANUAL）

  Windows の設定は変えない。 Furler の設定は、出力先に退避し、終わりに戻す。 Enter は送らない。
  実行の前に、通知領域のアイコンから Furler を終了する。 実行中（約 1 分）は、マウスとキーボードに触れない。
  結果は dist\verify\config_redesign\<日時>[_<Label>]\ に出る。 実行の後に、
  python3 scripts\check_gui_evidence.py <そのフォルダー> で判定を集計する。

  ※ このスクリプトは、作成した環境（Linux）に PowerShell がなく、Claude は実行できない。 初回の実行で不具合があれば、
     画面の出力を知らせてほしい。

.PARAMETER ProjectDir
  プロジェクトのルート。 省略時は、このスクリプトの 2 つ上のフォルダー。
.PARAMETER Label
  出力先のフォルダー名に付ける文字列。
.PARAMETER SettleMs
  表示、再読み込み、入力の後、撮影までに待つ時間（ミリ秒）。 既定 1000。
.PARAMETER ScanMs
  起動、再読み込みの後、インデックスの走査を待つ時間（ミリ秒）。 既定 3000。
#>
[CmdletBinding()]
param(
  [string]$ProjectDir = '',
  [ValidatePattern('^[A-Za-z0-9_-]*$')][string]$Label = '',
  [ValidateRange(100, 10000)][int]$SettleMs = 1000,
  [ValidateRange(500, 60000)][int]$ScanMs = 3000
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
. (Join-Path $PSScriptRoot 'verify_ui_lib.ps1')

$Req = 'config-redesign'
$Query = 'furler_runapp'

function Search-AndShot([string]$Step, [string]$Text) {
  Clear-Query
  Send-Text $Text
  Save-Shot $Step 'furler'
}

Initialize-UiVerify -ProjectDir $ProjectDir -Area 'config_redesign' -Label $Label -SettleMs $SettleMs
try {
  Write-Info '[N1] 旧い構文の設定で起動'
  Set-Case 'legacy\config_redesign_old.toml'
  $logN1 = Get-LogLength
  Start-Furler -StartupMs $ScanMs
  Search-AndShot 'N1' $Query
  $visible = Test-FurlerVisible
  $migrated = Get-IdCount $logN1 'config.migrated_key'
  $noIndex = Get-IdCount $logN1 'index.none_valid'
  Test-Check 'CR-OLD-START' "$Req/2.6" '旧い構文の設定でも、Furler が起動して、ウィンドウを表示できる' '表示される' "表示: $visible" $visible
  Test-Check 'CR-OLD-WARN' "$Req/2.1 $Req/2.3" '旧キーの診断（config.migrated_key）が、ログに出る（旧キーは default_index、index、keys の none など）' '1 件以上' "$migrated 件" ($migrated -ge 1)
  Test-Check 'CR-OLD-NOINDEX' "$Req/2.6" '旧い設定だけで、新しいインデックスの定義がないとき、インデックスは 0 件（index.none_valid）' '1 件以上' "$noIndex 件" ($noIndex -ge 1)
  Add-Check 'CR-OLD-STATUS' "$Req/2.4" '状態の行に、旧い設定が見つかったこと（A setting from an older version was not read...）が、最新の警告として表示される（N1.png。 総数は (N warnings)）' '表示される' 'N1.png を見て判断する' 'MANUAL'

  Write-Info '[N2] 新しい構文の設定に再読み込み'
  Set-Case 'config_redesign_new.toml'
  $logN2 = Get-LogLength
  Invoke-Reload -WaitMs $ScanMs
  $migratedN2 = Get-IdCount $logN2 'config.migrated_key'
  Test-Check 'CR-NEW-CLEAN' "$Req/3.7" '変換した設定の読み込みで、旧キーの診断が出ない' '0 件' "$migratedN2 件" ($migratedN2 -eq 0)
  # 修飾キーの送信の方法を決める（既定のキー。 Ctrl+A でカーソルが先頭へ動くか）。 直後の選択を、N4 の前提に使う。
  $modOk = Find-ModifierMethod
  $baseSel = Get-Selection
  Search-AndShot 'N2' $Query
  # 一覧の大きさは、結果の件数で変わり、N1 と画像で比べられない。 選択した候補のパスを、クリップボード経由で読む。
  $foundPath = if ($modOk) { Get-SelectedPathViaClipboard } else { '' }
  Test-Check 'CR-NEW-FOUND' "$Req/2.6" '新しい構文では、furler_runapp が見つかる（選択した候補のパスが furler_runapp.exe）' 'furler_runapp.exe で終わる' "'$foundPath'" ($modOk -and $foundPath -like '*furler_runapp.exe')

  Write-Info '[N3] C-z（block）'
  if ($modOk) {
    Reset-Query 'abc'
    Send-Chord 0x5A @($VK.Ctrl)
    $afterBlock = Get-Query
    Test-Check 'CR-BLOCK' "$Req/6.5" 'block のキー（C-z）を押しても、入力した文字が取り消されない（キーは、入力欄に渡らない）' "'abc'" "'$afterBlock'" ($afterBlock -eq 'abc')
  } else {
    Add-Check 'CR-BLOCK' "$Req/6.5" 'block のキー（C-z）を押しても、入力した文字が取り消されない' "'abc'" 'Ctrl の送信が効かない' 'MANUAL'
  }

  Write-Info '[N4] 既定のキーで C-a'
  Test-Check 'CR-PASS-BASE' "$Req/6.6" '前提: 既定のキーでは、C-a でカーソルが先頭へ動く（選択 0,0）' '0,0' "$($baseSel[0]),$($baseSel[1])" ($modOk -and $baseSel[0] -eq 0 -and $baseSel[1] -eq 0)

  Write-Info '[N5] C-a を passthrough にして再読み込み'
  Set-Case 'config_redesign_pass.toml'
  Invoke-Reload -WaitMs $ScanMs
  if ($modOk) {
    Reset-Query 'abc'
    Send-Chord 0x41 @($VK.Ctrl)
    $sel = Get-Selection
    Test-Check 'CR-PASSTHROUGH' "$Req/6.6" 'passthrough のキー（C-a）では、既定の割り当て（先頭へ移動）が外れ、カーソルが先頭へ動かない' '0,0 以外' "$($sel[0]),$($sel[1])" (-not ($sel[0] -eq 0 -and $sel[1] -eq 0))
  } else {
    Add-Check 'CR-PASSTHROUGH' "$Req/6.6" 'passthrough のキー（C-a）では、カーソルが先頭へ動かない' '0,0 以外' 'Ctrl の送信が効かない' 'MANUAL'
  }

  Write-Info '[N6] classic、modern（素材なし）の撮影'
  foreach ($c in @(@('classic', 'config_redesign_classic.toml'), @('modern', 'config_redesign_modern.toml'))) {
    Set-Case $c[1]
    Invoke-Reload -WaitMs $ScanMs
    Search-AndShot "N6_$($c[0])" $Query
  }
  Add-Check 'CR-CLASSIC-LOOK' "$Req/10.4" 'classic（背景の素材なし）の一覧と状態の行の見た目が、0.1.1 のビルドの同じ設定の撮影（N6_classic.png）と同じ' '同じ' 'N6_classic.png を、0.1.1 の撮影と比べて判断する' 'MANUAL'
  Add-Check 'CR-MODERN-LOOK' "$Req/10.4" 'modern（背景の素材なし）の見た目が、0.1.1 のビルドの同じ設定の撮影（N6_modern.png）と同じ' '同じ' 'N6_modern.png を、0.1.1 の撮影と比べて判断する' 'MANUAL'
  Hide-Furler
} catch {
  Save-Abort $_
  throw
} finally {
  Complete-UiVerify -Summary @("scan_ms: $ScanMs")
}
