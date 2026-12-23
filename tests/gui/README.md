# GUI の実機の確認（Windows 実機の試験）

Furler の Windows 実機での動作（V2）を、PowerShell のスクリプトで再現できる形で確認する試験である。 利用者がスクリプトを実行し、記録を、確認する人（Claude）が、決まった手順で判定する。
目的は、CUI の試験と同じく、ブレのない確認にすることである。 確認する人が、Claude の Haiku でも、同じ結果になるように、判定の規則とチェックポイントを固定する。


## 構成

- `verify_*.ps1`: 確認のスクリプト。 設定の差し替え、Furler の起動、キー入力、撮影、記録を行う。 共通の処理は `verify_ui_lib.ps1`
- `gui_testdata.ps1`: 試験の対象のフォルダー（`%TEMP%\furler-v2\t`）を作る
- `configs/`: 設定の fixture（`config_*.toml`）。 コミットする。 個人のパスを含めない。 `config_opacity_*`、`config_style_*`、`config_icon_*`、`config_reload_*`、`config_kind_*`、`config_scale_*`、`config_ui_*` は、試験用のデータ（`%TEMP%\furler-v2\ui`）を指す。 手作業の手順書が使う `config_410*`、`config_47*`、`config_48*`、`config_excl_*`、`config_hook_*`、`config_paths_*`、`config_pos_*` は、まだ、利用者の環境のパス（Program Files など）を指す
- `expected/<区分>.txt`: 記録に残るべき項目の ID の一覧。 一覧にあって記録にない項目は、判定で `MISSING`（FAIL）になる
- `probe_keys.ps1`: 押したキーの仮想キーコードを記録する補助
- `verify_ui_transparency.ps1`: ウィンドウの透過（`[ui.backdrop] type = "transparent"`、`"layered"`）の実機の確認。 縞の補助のウィンドウを Furler の背後に置き、撮影した画像の画素で、透け方、文字の不透明、クリックの届き先を判定する。 `classic` と `mica`、`layered` の組み合わせ（スクロールバーを含む）も判定する。 設定は `configs/config_transparency_*.toml`、手順は `docs/verification/ui_transparency_runbook.md`
- `verify_ui_wincolor.ps1`: Windows の色への追従（`windows_accent` など、割合、棒）の実機の確認。 選択した行と棒の色、選択した行の不透明度（mica）、ポインタの下の行の塗りを、撮影した画像の画素で判定する。 設定は `configs/config_wincolor_*.toml`、手順は `docs/verification/ui_windows_colors_runbook.md`
- `probe_system_colors.ps1`: Windows の色（`GetSysColor`、`DwmGetColorizationColor`、レジストリ、`UISettings`）を、読み取るだけで記録する補助。 `-Label` を変えて 3 回実行し、実行の間に、設定アプリで色を手作業で変える。 結果は `dist/verify/colors/<日時>_<Label>/colors.csv`
- `probe_monitors.ps1`: モニターの番号（`\\.\DISPLAYn`）を、読み取るだけで記録する補助（仕様 `window-placement`）。 `-Identify` で、各モニターに番号を表示し、設定アプリの「識別」の番号と見比べる。 結果は `dist/verify/monitors/<日時>/monitors.csv`
- `verify_template.md`、`verify_gui_checklist.md`: 手作業の記録の書式と、確認の一覧
- 判定: `scripts/check_gui_evidence.py`。 その試験: `tests/scripts/test_check_gui_evidence.py`


## 規則

- fixture は、コミットする。 パスは、環境変数で渡す: `%TEMP%`（試験の対象は `%TEMP%\furler-v2\t`）、`%FURLER_TEST_BIN%`（`dist\bin\test`。 スクリプトが設定する）。 ユーザ名、開発のフォルダーなど、個人のパスを書かない（書いていないことは、`grep -rnE "C:\\\\Users\\\\[A-Za-z]|[A-Z]:\\\\work" tests/` で確かめる。 出力が空であること）
- 記録（撮影、ログ、CSV）は、`dist/verify/<区分>/<日時>[_<Label>]/` に出る。 `dist/` は、コミットしない（個人の情報を含み得る）。 プロジェクトの中にあるため、Claude は、直接読める
- スクリプトは、Windows の設定（レジストリなど）を変えない。 Furler の設定ファイルは、退避して、終了時に戻す
- Enter（実行）は、実行できる対象が、`notepad.exe`、`mspaint.exe`、`calc.exe`、`echoargs.exe` に限られる設定（試験専用の設定と、試験用のデータ）のときだけ送ってよい（利用者の承認。 2026-12-02）。 それ以外の設定では、送らない。 現在、Enter を送るのは `verify_actions.ps1`、`verify_actions_args.ps1`、`verify_status_message.ps1`（起動できるプログラムのないショートカット）だけである。 IME の操作は自動にしない（手作業の手順書に回し、判定は `MANUAL`）
- 項目の判定は、スクリプトが測れるものは、スクリプトが `checks.csv` に残す。 画像でしか測れないものは、`image_checks.csv` と撮影に残し、`check_gui_evidence.py` が、固定の規則で判定する。 人（Claude）が、画像を見て判断する項目を、増やさない


## 実行と判定の手順

利用者:

1. Furler を終了する（通知領域のアイコンから）。 ビルドする: `powershell -ExecutionPolicy Bypass -File build\build_run.ps1 -Step Release,TestTools`
2. スクリプトを実行する: `powershell -ExecutionPolicy Bypass -File tests\gui\verify_keybindings.ps1`。 実行中は、マウスとキーボードに触れない
3. 「実行した」と伝える

確認する人（Claude、Haiku を含む）:

1. 最新の記録のフォルダーを探す: `ls -t dist/verify/keybindings | head -1`
2. 判定を実行する: `python3 scripts/check_gui_evidence.py dist/verify/keybindings/<そのフォルダー>`
3. 出力の表と、最後の `RESULT:` の行を、そのまま報告する。 `FAIL` の項目は、項目の ID、期待、実際を、そのまま写す。 原因を推測しない
4. `MANUAL` の項目は、利用者の手作業の手順書（下の表の「手作業」）で確かめるよう、利用者に伝える
5. `summary.txt` の `modifier_method:` が `-1` なら、Ctrl と Alt の送信が効かなかった（K-P1 が FAIL）。 そのまま報告する
6. 終了コードは、`FAIL` がなければ 0、あれば 1、記録が読めなければ 2

画像の判定の規則（`scripts/check_gui_evidence.py` の先頭にも書いてある。 変えるときは、両方と、試験を直す）:

- 画素の値は、96 DPI の値で持ち、撮影ごとの DPI（`shots.csv` の `dpi` 列）で換算する。 長さは DPI / 96 倍、個数（面積）は、その 2 乗倍にする。 下の括弧は、120 DPI の値
- `row_delta`: 一覧の選択行の上端の位置の差が、期待の行数ぶん。 選択行は、上から 63 画素（79）より下を探す。 1 行の高さは、期待が 1 または -1 の最初の項目の差から求め、許容は、1 行の高さの 10 % と 2.4 画素（3）の大きい方
- `same`: 上から 63 画素（79）より下で、ウィンドウの周りの余白（16 画素）と端（3 画素）を除いた領域で、違う画素が 19.2 個（30）以下。 余白と端には、背景のウィンドウ（コンソールの文字など）が写り、撮影のたびに変わるため、除く
- `diff`: 同じ領域で、違う画素が 64 個（100）以上
- `same_list`、`diff_list`: `same`、`diff` と同じ。 ただし、下端の状態の行（26 画素。 32）も除く。 状態の行には、一時的な警告が、表示と自動消去の時刻で、出入りするため。 状態の行の内容そのものを比べるときは、`same`、`diff` を使う
- 比べる 2 枚の DPI が違えば、`FAIL`。 `shots.csv` に DPI がなければ、96 として判定する


## 表示倍率（DPI）

- Furler は、表示の開始時に、前面のウィンドウのあるモニターに出る（保存した位置の設定 `remember_position` は、既定で無効）。 試験のモニターは、スクリプトを実行したコンソールのあるモニターで決まる
- スクリプトは、スレッドを PerMonitorV2 にして、座標を物理画素で扱う。 撮影、クリック、ドラッグの位置は、Furler のウィンドウの DPI（`GetDpiForWindow`）で換算する（`verify_ui_lib.ps1`）
- 項目の判定のうち、入力欄の文字、選択、ウィンドウの表示、ログの警告は、DPI に依存しない。 画像の判定だけが DPI に依存し、上の換算で吸収する
- 記録の `summary.txt` に、撮影の DPI（`shot_dpi:`）と、モニターの構成（`monitors:`、`monitor:`）を残す。 判定の出力にも、DPI が出る
- 判定の画素の値は、120 DPI（表示倍率 125 %）の実機の撮影で測った。 ほかの DPI は、Furler が寸法を DPI に比例して拡大する前提で換算している（行の高さは、文字の高さに依存し、完全には比例しない）。 試験は、96、120、144、192 DPI の合成画像で、換算を確かめている。 実機では、120 DPI だけで確認した
- 判定が、DPI を変えたときだけ `FAIL` になるときは、まず、`summary.txt` の `shot_dpi:` を確かめ、該当の項目の `実際` の値（位置の差、行の高さ）を、そのまま報告する。 原因を推測しない
- 複数のモニターで DPI が異なるとき、設定ごとに前面のウィンドウが変わると、設定の間で DPI が変わり得る。 項目の中で比べる 2 枚は、同じ設定の中で撮るため、同じ DPI になる。 違えば、`FAIL`（DPI が違う）になる
- 手作業の手順書（`docs/verification/`）の、画素の期待は、表示倍率 100 % と 150 % の値で書いてある（`ui_icon_row_height_runbook.md`、`ui_icon_scaling_runbook.md`）。 ほかの倍率では、96 DPI の値 × DPI / 96 で読み替える（125 % で、32 画素のアイコンは 40 画素）
- ほかの DPI の実機の確認が要るとき: そのモニターにコンソールを置いて、スクリプトを実行し、`-Label` に DPI の値（例: `150`）を付ける


## キー割り当て（`verify_keybindings.ps1`）

仕様 `keybindings-modes` の要件 2.3〜2.5、2.8、2.9、2.11、2.14、2.17、2.18。 設定は `configs/config_keys_{base,a,b,c,d,e}.toml`。 設定ごとに、Furler を起動し直す。

修飾キーの送信は、最初に確かめる（K-P1: Ctrl+A でカーソルが先頭へ動くか）。 効く方法を 3 つ（仮想キー、待ちつき、スキャン コード）から選ぶ。 どれも効かなければ、Ctrl と Alt の項目は、`MANUAL` になる。

- K-P1: `abc` を入力し、Ctrl+A（基準の設定）。 期待: カーソルが先頭（選択 0,0）。 判定: `checks.csv`
- K-P0: `%TEMP%\furler-v2\t\items` のファイル数。 期待: 60。 判定: `checks.csv`（足りなければ、スクリプトが作る）
- K-P3: `furler_v2_item_001` を検索し、Ctrl+Shift+C（`copy_path`）。 期待: クリップボードに、先頭の候補のパスが入る。 判定: `checks.csv`。 実行中、クリップボードの内容が上書きされる（元には戻さない）。 今後の試験は、この方法で、検索結果の中身を読む
- K-P2: 検索語を入力する。 期待: 入力欄の文字が検索語と同じ。 判定: `checks.csv`
- K-A0: 基準で、`abc` を全選択して Ctrl+X。 期待: 空になる（比較）。 判定: `checks.csv`
- K-A0z: 基準で、`abc` の後に Ctrl+Z。 期待: `abc` でなくなる（比較）。 効かなければ `MANUAL`（K-A1 も `MANUAL`）。 実際の値に、入力欄が元に戻せる状態か（`EM_CANUNDO`）を書く
- K-A0d: 基準で、Home の後に Delete。 期待: `bc`（比較）。 判定: `checks.csv`
- K-a0、K-b0、K-E1: 設定の読み込み。 期待: `keys.` の警告がない。 判定: `checks.csv`（`furler.log`）
- K-A1: 設定 a: `abc` の後に Ctrl+Z。 期待: `abc` のまま（`none`）。 判定: `checks.csv`
- K-A2: 設定 a: 全選択して Ctrl+X。 期待: `abc` のまま。 判定: `checks.csv`
- K-A3: 設定 a: Ctrl+A の後に Delete。 期待: 先頭へ動き、文字が消えない。 判定: `checks.csv`
- K-A3b: 設定 a: Home の後に Delete。 期待: 文字が消えない。 判定: `checks.csv`
- K-A4: 設定 a: End の後に Backspace。 期待: `ab`。 判定: `checks.csv`
- K-A5: 設定 a: IME の変換中の Delete。 期待: 設定を外した場合と同じ。 判定: 手作業
- K-B1-down1、down2、up1: 設定 b: ↓、↓、↑。 期待: 1 行ずつ動く。 判定: `image_checks.csv`（`row_delta`）
- K-B1-pgdn、pgup: 設定 b: PageDown、PageUp。 期待: 一覧が変わる。 判定: `image_checks.csv`（`diff`）
- K-B1-left、right: 設定 b: ←、→。 期待: 入力欄のカーソルが動く。 判定: `checks.csv`
- K-B1-esc: 設定 b: Esc。 期待: ウィンドウが閉じる。 判定: `checks.csv`
- K-B2-f2、f3、tab: 設定 b: F2、F3、Tab。 期待: 何も起きない。 判定: `image_checks.csv`（`same`）
- K-B2-cn、a2: 設定 b: Ctrl+N、Alt+2。 期待: 何も起きない。 判定: `image_checks.csv`（`same`）
- K-B3: 設定 b: Ctrl+J。 期待: 1 行下へ。 判定: `image_checks.csv`（`row_delta`）
- K-C1: 設定 c の読み込み。 期待: `keys.no_execute` が 1 件だけ。 判定: `checks.csv`
- K-C2-down: 設定 c: ↓。 期待: 一覧の選択が動かない。 判定: `image_checks.csv`（`same`）
- K-C2-esc: 設定 c: Esc。 期待: ウィンドウが閉じない。 判定: `checks.csv`
- K-C3: 設定 c: ←。 期待: 入力欄のカーソルが動く。 判定: `checks.csv`
- K-D1: 設定 d の読み込み。 期待: 4 種類の警告（重複、不正なキー、未知の機能名、文字だけのキー）が、各 1 件。 判定: `checks.csv`
- K-D2-toggle、D2-down: 設定 d: Ctrl+N、↓。 期待: 一覧が変わる。 ↓ で 1 行下へ。 判定: `image_checks.csv`
- K-D3: 設定 d: Ctrl+K。 期待: 何も起きない。 判定: `image_checks.csv`（`same`）
- K-D4: 設定 d: Ctrl+Z。 期待: `abc` のまま。 判定: `checks.csv`
- K-D5: 設定 d: Ctrl+A。 期待: カーソルが先頭。 判定: `checks.csv`
- K-D6: 設定 d: `a`。 期待: `a` が入力される。 判定: `checks.csv`
- K-E2、E3、E4: 設定 e: Ctrl+-、Alt+-、Ctrl+（0xE2 のキー）。 期待: 下へ、上へ、下へ（各 1 行）。 判定: `image_checks.csv`（`row_delta`）

手作業（IME など。 利用者が行う）: `docs/verification/keybindings_notation_runbook.md` の a の A5。 自動が効かなかった項目も、この手順書で確かめる。


## UI の確認（`verify_ui_*.ps1`）

共通の方針: 一覧の中身は、試験用のデータ（`%TEMP%\furler-v2\ui`。 `gui_testdata.ps1` が、なければ作る）で決まり、利用者の環境（スタート メニュー、`%USERPROFILE%`、`D:\Tools`、Program Files）に依存しない。 画像は、撮影どうしの関係（同じ、違う、1 行の高さ）で判定する。 見て判断する項目は、判定を `MANUAL` にし、手作業の手順書（`docs/verification/`）に回す。 判定は `scripts/check_gui_evidence.py dist/verify/<区分>/<日時>`。 区分は、`ui_icon_rows`、`ui_reload`、`ui_kind`、`ui_style`、`ui_decor`、`ui_opacity`、`ui_wincolor`。 項目の一覧は `expected/<区分>.txt`。 `ui_opacity` と `ui_wincolor` は、既定のケースで実行したときだけ、一覧と一致する（`-Cases` で絞ると、足りない項目が `MISSING` になる）。 `ui_style` は、絞っても、ST-B9 を `MANUAL` で出す。

画像の判定に、1 行の高さ（`pitch`）がある。 `shot_a` で最初の行を選び、`shot_b` で 1 つ下げた 2 枚の、選択行の位置の差を測る。 期待は、`eq:V`（V 画素。 許容は、1 行の高さの 10 % と 2.4 画素の大きい方）、`ge:V`（V 以上。 許容は 2.4 画素）、`gt:STEP`（STEP の 2 枚で測った 1 行の高さより、2.4 画素を超えて大きい）。 V は 96 DPI の値で、撮影の DPI で換算する。

アイコンと行の高さ（`verify_ui_icon_rows.ps1`。 要件 ui/8.6）:

- IC-A1、B1、C1、D1: 設定 a、b（`[ui.icons] size` 32）、c（24）、d（48）で、1 行の高さが、それぞれ 16、32、24、48 以上。 判定: `image_checks.csv`（`pitch`）
- IC-G1: 設定 g（書体 18 ポイント）で、1 行が、a（A1）より高い（`gt:A1`）。 実測（120 DPI）は、a が 24、g が 41
- IC-E1: 設定 e（`row_height` 40）で、1 行が 40。 判定: `pitch`
- IC-F1: 設定 f（`row_height` 12。 小さすぎる指定）で、1 行がアイコン（16）以上に切り上げられる。 判定: `pitch`
- IC-G2: a に戻すと、A1 と同じ。 判定: `same_list`
- IC-F1-log: 設定 f で、`ui.height_raised` の警告が出る。 判定: `checks.csv`（`furler.log`）
- IC-F2-log: 閉じて、もう一度表示しても、`ui.height_raised` が増えない。 判定: `checks.csv`
- 手作業: IC-B1-clarity、C1-quality、D1-cover、E1-center、F1-clip、G1-icon、E2-ime

全体レビューの修正（`verify_review_ui.ps1`。 WIN-01、WIN-02。 手順書は `docs/verification/review_20261212_runbook.md`）:

- RV-WIN01-alive、RV-WIN01-input: Mica とカーソル色の設定（`config_review_a.toml`）で、表示、入力、F5 の再読み込みを繰り返しても、プロセスが終了せず、入力した文字が残る。 判定: `checks.csv`
- RV-WIN02-cpu: 実体のない候補を表示したまま 5 秒待つ間の CPU 時間が 1.5 秒未満。 判定: `checks.csv`
- 手作業: RV-WIN04-open

全体レビューの Medium・Low の修正（`verify_review_m4.ps1`。 区分 `review_m4`。 手順書は `docs/verification/review_20261212_runbook.md`）。 `-Scenario A,B` のように、シナリオ（A〜F）を選んで再実行できる（実行していない項目は MISSING になる）:

- A: RM4-WATCH-start（前提）、RM4-WATCH18-name、RM4-WATCH13-diff。 監視の対象のフォルダーを消し、10 秒以内に作り直して、F5 で再読み込みする。 判定: `checks.csv`
- B: RM4-WATCH09-exit。 Windows のフォルダー全体を走査している途中の終了が、5 秒未満
- C: RM4-WIN17-log。 スナップショットを共有なしで開いて、終了の保存を失敗させ、ログの `store.write_failed` を探す
- D: RM4-WIN08-alive、RM4-WIN08-input。 Mica、タイトル バー、背景色を、F5 で 4 回切り替える
- E: RM4-KEY06-ctrl-backspace、RM4-KEY06-ctrl-space、RM4-KEY08-dialog-shown、RM4-KEY08-window、RM4-KEY08-dialog。 クリップボードを上書きする
- F: RM4-WIN12-stale-tmp、RM4-WIN12-icons
- 手作業: RM4-MANUAL-WATCH08、WATCH12、KEY11、WIN13、WIN17-tray、WIN18、ACT06

設定の再設計（`verify_config_redesign.ps1`。 config-redesign 2、6、10）:

- CR-OLD-START、CR-OLD-WARN、CR-OLD-NOINDEX: 旧い構文の設定（`configs\legacy\config_redesign_old.toml`）でも起動して表示でき、旧キーの診断（`config.migrated_key`）と、インデックス 0 件の診断（`index.none_valid`）が出る。 判定: `checks.csv`
- CR-OLD-STATUS: 状態の行に、旧い設定が見つかったことが、最新の警告として表示される（インデックス 0 件の警告に隠れない）。 判定: MANUAL（`N1.png`）
- CR-NEW-CLEAN、CR-NEW-FOUND: 変換した設定（`config_redesign_new.toml`）に F5 で読み直すと、旧キーの診断が出ず、`furler_runapp` が見つかる（選択した候補のパスを、クリップボード経由で読む。 一覧の大きさが N1 と違うため、画像では比べない）。 判定: `checks.csv`
- CR-BLOCK、CR-PASS-BASE、CR-PASSTHROUGH: `block` のキーは、入力欄に渡らない。 既定の C-a は先頭へ動き、`passthrough` の C-a は動かない。 Ctrl の送信が効かない環境では、MANUAL。 判定: `checks.csv`
- CR-CLASSIC-LOOK、CR-MODERN-LOOK: 背景の素材なしの `classic`、`modern` の見た目が、0.1.1 のビルドの撮影と同じ。 判定: MANUAL（`N6_classic.png`、`N6_modern.png`）

設定の再読み込み（`verify_ui_reload.ps1`。 BUG-07、OPT-01）:

- RL-R2-icons、R3-icons、R4-icons: アイコンの有無の切り替え。 b にすると、R1 と違う。 a にすると、R1 と同じ。 b に戻すと、R2 と同じ。 判定: `diff_list`、`same_list`
- RL-R5-found: 設定 c（Extra を足す）で、Apps の検索語が見つかる（R7 と同じ）。 判定: `same_list`
- RL-R6-notfound: 設定 d（Apps の定義が変わる）で、検索語が見つからない（R7 と違う）。 判定: `diff_list`
- RL-P0: 前提。 試験データの `apps2\furler_locked`（インデックス Apps が、常に走査する。 Extra は走査しない）を、実行の間だけ読めなくできる。 スクリプトは、`icacls` で、現在のユーザーの読み取りを拒否し（ユーザーのフォルダーには触れない）、終了時（中断を含む）に外す。 判定: `checks.csv`
- RL-OPT01-scan、RL-OPT01-skip: 定義が変わる再読み込み（R6、R7）で、`scan.access_denied` が出る。 定義が変わらない再読み込み（R2〜R5）では、出ない。 判定: `checks.csv`（`furler.log`）
- 手作業: RL-R5-extra

種類の絞り込み（`verify_ui_kind.ps1`。 要件 ui/10.5）:

- KD-T1、T2: F6 で、Files、Folders に切り替えると、一覧が変わる（K1、T1 と違う）。 判定: `diff`
- KD-T3: もう一度 F6 で、K1 と同じになる。 判定: `same`
- KD-T6: 実行のモードで F6 を押しても、T6_run と同じ。 判定: `same`
- KD-O1、O2: `folders_first` で、並びが K1 から変わる。 設定を戻すと、K1 と同じ。 判定: `diff`、`same`
- 試験データ: `kinds` に、ファイルとフォルダーが名前の順に交互に並び（フォルダーを先にすると、順序が変わる）、ジャンクション `furler_k_appli_junction` がある
- 手作業: KD-K1、K2、T1-content、T2-content、T4、T5、O1-content、X（Ctrl+Alt の項目）

外観のスタイル（`verify_ui_style.ps1`。 要件 ui/13）:

- ST-B9: 背景の素材から、素材なしに戻すと、最初の撮影と同じ見た目になる。 判定: `same_list`。 既定のケースの並び（最初と最後が a）のときだけ。 絞ったときは `MANUAL`
- 手作業: ST-LOOK（角、素材、配色、非アクティブ、検索語の選択）

ウィンドウの配置（`verify_window_placement.ps1`。 仕様 window-placement）:

- 設定の基準は `configs/config_wp_base.toml`。 スクリプトが、ケースごとに `[ui.window.placement]` などを足して、設定ファイルにする。 実行の前に、Furler を終了する。 モニターを 2 台以上つないだ状態で実行すると、cursor と番号の指定も確かめる
- 判定は、ウィンドウの矩形の測定（`checks.csv`）。 画像は使わない。 期待値は、モニターの作業領域とウィンドウの DPI から、スクリプトが求める
- WP-DEFAULT、WP-PIXELS、WP-PERCENT: 既定、画素、割合の幅と位置。 WP-HEIGHT-PX、WP-ROWS、WP-HEIGHT-ROWS: 高さと行数（`rows` は、高さの指定のとき使わない）
- WP-RELOAD: 表示中の再読み込みで、幅が変わる。 WP-NUMBER、WP-CURSOR: 番号とカーソルのモニター（WP-CURSOR は 2 台以上のとき。 1 台のときは `MANUAL`）
- WP-MISSING、WP-MISSING-RELOAD: 該当しない番号で、警告 `ui.monitor_unavailable` が、再読み込みまで 1 回。 WP-INSPECT: `dist\bin\test\furler-inspect.exe --monitors` の出力が、列挙したモニターと一致する（ビルドは `build\build_run.ps1 -Step TestTools`）
- WP-TITLEBAR: `title_bar = true` と `false` で、内容（クライアント領域）の大きさが同じで、`width` と `height` どおり。 全体がタイトルバーの分だけ高い
- WP-REMEMBER、WP-REMEMBER-SIZE、WP-REMEMBER-OFF: 位置の保存（`remember_position = true`）。 余白のドラッグで動かした位置が、次の表示で `left`、`top` より優先する。 大きさは、保存せず、設定から求める。 `false` に戻すと、`left`、`top` の位置に戻る。 `window_pos.toml` は、退避して、終わりに戻す。 ドラッグの移動量が期待と違うときは、前提を作れず、3 項目とも `MANUAL`
- 手作業: WP-DPI（DPI の異なるモニター。 WP-NUMBER の幅が DPI 倍であることで確かめる）
- モニターの番号と設定アプリの番号の対応は、`probe_monitors.ps1 -Identify` で確かめる

一覧のスクロールバー（`verify_list_scrollbar.ps1`。 仕様 list-scrollbar）:

- 設定は、`configs/config_wp_base.toml` の末尾に、ケースの本文（`rows` と `scrollbar`。 External Launcher の確認では、`exe` の方法を `open`、`Notepad`、`Calc` の 3 つにする設定）を足したもの。 実行の前に、Furler を終了する。 検索語は、`a`（結果が 2 件以上）、`furler_runapp`（1 件）、`furler_ui_app`（12 件）。 約 2 分。 実行中は、マウスとキーボードに触れない。 クリップボードは、上書きされる（選択中の候補の確認に使う）
- 表示と設定: LS-OFF、LS-CLASSIC-SHOWN、LS-CLASSIC-HIDDEN、LS-CLASSIC-POS、LS-RELOAD、LS-MODERN-NOCHILD は `checks.csv`。 `classic` のバーは、`SCROLLBAR` 子ウィンドウの有無、表示、位置、`GetScrollPos` で測る。 LS-MODERN-SHOWN、LS-MODERN-HIDDEN は、`modern` のつまみの描画（バーあり、なしの撮影を比べる。 判定: `diff_list`、`same_list`）
- `classic` の操作（`rows = 3`、結果 12 件）: LS-CLASSIC-ARROW（下の矢印で 1 行）、LS-CLASSIC-TRACK（つまみの下の空き部分で 3 行）、LS-CLASSIC-THUMB（つまみのドラッグ。 下へ動かすと進み、戻すと戻る）、LS-CLASSIC-WHEEL-LIST、LS-CLASSIC-WHEEL-BAR（一覧の上とバーの上のホイール）。 つまみの位置は、`GetScrollBarInfo` で得る（得られなければ、範囲、ページ、位置から求める）。 判定は、`GetScrollPos`
- `modern` の操作（`rows = 3`、結果 12 件）: LS-MODERN-THUMB、LS-MODERN-TRACK、LS-MODERN-WHEEL-LIST、LS-MODERN-WHEEL-BAR。 OS にバーの位置を問い合わせられないため、バーなし（`scrollbar = false`）との画像の差からバーの位置を求め、一覧の行の領域の画像が、操作の前後で 300 画素以上変わることで、動いたと判定する。 バーの位置を求められないときは、5 項目とも `MANUAL`
- LS-CLASSIC-STABLE、LS-MODERN-STABLE: 操作の後も、ウィンドウが動かず、フォーカスが入力欄にあり、検索語と選択中の候補が変わらない（候補は、`copy_path` でクリップボード経由で読む）
- LS-EXTERNAL-CLASSIC、LS-EXTERNAL-MODERN: External Launcher の方法の一覧（`C-Tab`。 方法は 3 つ、`rows = 1`）に、バーが出る。 `classic` は子ウィンドウ、`modern` は撮影の差（`diff_list`）。 Ctrl の送信が効かないときは `MANUAL`
- 手作業: LS-LOOK（見た目。 `classic` のダークでの見え方、ハイ コントラスト、背景の素材、DPI の異なるモニター）

文字の装飾（`verify_ui_decor.ps1`。 要件 ui/4.4、8.3、14）:

- DC-B-diff: 規則（設定 b）で、一覧が基準から変わる。 判定: `diff_list`
- DC-R-same: 基準に戻して再読み込みすると、最初と同じになる。 判定: `same_list`
- DC-N-same、DC-N-log: `default_decoration = false` でも、補いで拡張子の下線が付く（`same_list`）。 警告 `ui.ext_plain_restored` が、再読み込みごとに 1 回。 判定: `checks.csv`（ログ）
- DC-P-diff、DC-P-log: `allow_plain_extension = true` で補わず、一覧が変わる（`diff_list`）。 警告は出ない
- DC-H-diff: 検索語に一致した部分の規則で、一覧が変わる。 判定: `diff_list`
- DC-L-diff、DC-ARGS: ラベル `Run:`（F4）と `Args:`（F3 で Apps に切り替え、`furler_runapp` を選んで Tab）の装飾で、入力欄が変わる。 判定: `diff_input`（入力欄だけを比べる）
- DC-I-same: 斜体の名前の後ろに空白を足しても、一覧が同じになる（右端が欠けない）。 判定: `same_list`
- DC-HC: 色の指定の有無で、通常は一覧が変わり（`diff_list`）、ハイ コントラストでは同じになる（`same_list`）。 ハイ コントラストは、利用者が有効にして実行する（`-Label hc`）
- 試験データ: `kinds`（ファイル、フォルダー、ジャンクション）。 設定は `config_decor_{a..f}.toml`
- 手作業: DC-LOOK、DC-SEL、DC-WIDTH（手順書 `docs/verification/ui_decor_runbook.md`）

背景の不透明度（`verify_ui_opacity.ps1`。 要件 ui/13.6〜13.19）:

- OP-DRAG-b、OP-DRAG-k: マウスのドラッグで、検索語が選択される。 判定: `checks.csv`（`EM_GETSEL`）
- 手作業: OP-LOOK、OP-CARET、OP-SELECT、OP-INACTIVE、OP-IME。 画素の色や、半透明の見え方は、判定の規則がまだない（次の課題）


## 状態の行の一時の表示（`verify_status_message.ps1`）

検索語のエラー、呼び出せるキーがないときの案内、状態の行を表示しない設定での一時の表示、`Starting...` を確かめる。 約 1 分。 事前に `build\build_run.ps1 -Step Release,TestTools` でビルドする。

```powershell
powershell -ExecutionPolicy Bypass -File tests\gui\verify_status_message.ps1
```

判定は、`python3 scripts/check_gui_evidence.py dist/verify/status_message/<日時>` で集計する。

- AS-QERR-*: 不正な正規表現 `(` のエラーの出現と消去（`ui` 5.3）
- AS-HINT-*: 呼び出せるキーがないときの案内（`ui` 5.13）。 スクリプトが先に Ctrl+Alt+Shift+F11 を登録して、Furler の登録を失敗させる
- AS-HIDDEN-*: `[ui.status] visible = false` で、理由の文がある間だけ状態の行が出る（`ui` 5.12）
- AS-LOG-*: ログの下限 `[log] level` の起動と再読み込みでの反映（`nfr` 6.6、6.8）
- AS-START-*: `Starting...`（`ui` 5.11、5.12）。 リンク先を削除したショートカットを実行し、OS がリンク先を探している間に撮る。 実行がすぐに終わる環境では `MANUAL` になる


## 起動のオプション（`verify_command_line.ps1`）

起動のオプション（仕様 `command-line`）の保存先、多重起動、指定の誤り、`--quit`、診断ツールを確かめる。 約 1 分。 事前に `build\build_run.ps1 -Step Release,TestTools` でビルドする。 利用者の設定と保存先は使わず、`%TEMP%\furler-v2\c` の下で起動する。

```powershell
powershell -ExecutionPolicy Bypass -File tests\gui\verify_command_line.ps1
```

判定は、`python3 scripts/check_gui_evidence.py dist/verify/command_line/<日時>` で集計する。

次の 2 項目は `MANUAL` になる。 スクリプトの後で、次の手順で確かめる（リポジトリのフォルダーの PowerShell）。

1. CL-TIP: `dist\bin\furler.exe --profile-dir "$env:TEMP\furler-tip\p2"` を実行し、通知領域の Furler のアイコンにポインタを置く。 ツールチップが `Furler - p2` なら合格
2. CL-OPEN: `Set-Content "$env:TEMP\furler-tip\my.toml" '# my'` の後、`dist\bin\furler.exe --config "$env:TEMP\furler-tip\my.toml" --data-dir "$env:TEMP\furler-tip\d"` を実行し、アイコンのメニューの「Open settings file」を選ぶ。 `my.toml` が開けば合格
3. 確認の後、2 つのアイコンのメニューから「Quit」を選び、`%TEMP%\furler-tip` を削除する


## 引数入力のモード（`verify_actions_args.ps1`）

仕様 `actions` の要件 6.1、6.4、6.9、6.11、6.14、6.16。 試験データ（`%TEMP%\furler-v2\ui\args`）は、スクリプトが、なければ作る。 設定は `config_args_{a,b,c}.toml`。 事前に `build\build_run.ps1 -Step Release,TestTools` で、`furler.exe` と `echoargs.exe` を作る。 Enter（実行）は、ケース c、d、e で送る。 いずれも、起動されるのは `echoargs.exe`（の複製）だけである。 `open`（OS の関連付け）の方法は、実行しない（ケース e の `.log` は、2 番目の EchoArgs を選ぶ。 `.md` は、Ctrl+Tab で External Launcher モードに入るだけで、起動しない）。

- AR-A-exe、bat、cmd、lnk: 内蔵の既定で、Tab を押すと、引数入力のモードに入る（ラベル `Args:` が出て、入力欄が変わる）。 判定: `diff_input`
- AR-A-txt、md: 内蔵の既定で、Tab を押しても、入らない（入力欄が同じ）。 判定: `same_input`
- AR-B-exe、lnk: `methods = []` で、入らない。 判定: `same_input`
- AR-B-txt、md、bat: 設定で、`.txt` は外部アプリケーション、`.md` は `open` で入る。 `.bat` は、設定の上書きの後も、既定のまま入る。 判定: `diff_input`
- AR-RUN-1: 入力 `-R "a b"` で、`args = ["{1:raw}", "{path}", "{2}"]` の外部アプリケーションが、`-R`、パス、`a b`（1 つの引数）を受け取る。 判定: `checks.csv`
- AR-RUN-2: 入力 `"x y"` で、`{1:raw}` は引用符なしで差し込まれ、`x`、`y`、パスの順に受け取る（`{2}` は省かれる）。 判定: `checks.csv`


## 索引の対象のオプション（`verify_index_options.ps1`）

仕様 `path-rules` の要件 3.5、4.2〜4.5、5.3、6.3。 試験データ（`%TEMP%\furler-v2\p`）は、スクリプトが作り、終わりに消す（リンクを先に外す）。 設定は `configs/config_pr_{a,b,c,d,e}.toml`。 設定ごとに、Furler を起動し直し、ファイル名を検索して、先頭の候補のパスを、クリップボード（`copy_path`。 Ctrl+Shift+C）で読む。 候補がなければ、クリップボードが変わらないため、「ない」と判定する。 アプリケーションは起動せず、Enter も送らない。 判定: `checks.csv`。 実行中、クリップボードが上書きされる。

- IX-P0、P1: 前提。 試験データに、隠し、システムの属性が付く。 修飾キーの送信が効く
- IX-A-*: 設定 a（既定）。 通常、隠し、隠しフォルダーの中、サブフォルダー、`.git` の中のファイルが見つかる。 システム ファイルと、ジャンクションの先は、見つからない
- IX-B-*: 設定 b（隠しを対象外、システムを対象、リンクを辿る）。 隠しと、隠しフォルダーの中は、見つからない。 システム ファイルと、ジャンクションの先が見つかる（循環があっても、走査が終わる）
- IX-C-warn、C-others: 設定 c（存在しないディレクトリ）。 警告 `rules.dir_missing` が 1 件出る。 有効な定義は使われる
- IX-D-short: 設定 d（8.3 形式の短い名前で指定）。 ファイルが見つかる。 8.3 名が取得できない環境では `MANUAL`
- IX-E-*: 設定 e（`.git` を除外）。 `.git` の中のファイルは見つからない
- 手作業: IX-B-cycle-warn（循環を打ち切ったときの警告。 ログから ID を特定できない）


## 監視と差分走査

`verify_watch.ps1` が、試験データ（`%TEMP%\furler-v2\w\root`）のファイルを操作し、候補の有無をクリップボード（`copy_path`）で判定する。 約 3 分。 実行中は、クリップボードの内容が上書きされる。

```
powershell -ExecutionPolicy Bypass -File tests\gui\verify_watch.ps1
python3 scripts\check_gui_evidence.py dist\verify\watch\<日時>
```

- WT-CREATE、NEWDIR、RENAME-*、MOVE、DELETE-*: 作成、名前変更、移動、削除の 1 秒後に打った検索語の結果（要件 1.1、1.3、1.4、1.5）。 1 秒の判定は、打鍵の時間を含む近似である
- WT-BURST*: 20,000 件の作成の後、抜き取りの 11 件が見つかり、削除の後に消える（1.6）
- WT-LONGPATH: 260 文字を超えるパス（4.4）
- WT-EXIT: 通常の終了の処理で、`internal.panic` がログに出ない（設定は `hook_keys` を持ち、フックのスレッドが動いている状態で終了する）
- WT-DIFF-*: Furler の停止中の作成と削除が、起動時の差分走査で反映される（3.1）
- WT-LOCKED-*: 読めないフォルダー（`icacls` で拒否し、終わりに外す）の警告（4.1）
- WT-GONE*、BACK*: 対象のフォルダーの削除と作り直し（2.5、2.6）
- 手作業: 通知の溢れ（WT-OVERFLOW）、監視の再試行（WT-RETRY）、50 万件の差分走査の時間（WT-SCALE）


## 非機能の計測

`verify_nfr.ps1` は、利用者の設定のまま Furler を起動して測る（約 2 分。 事前に Furler を終了する）。 常駐メモリの判定には、読み込む索引の件数（状態の行の全件の数）を `-Entries` で指定する。

```
powershell -ExecutionPolicy Bypass -File tests\gui\verify_nfr.ps1 -Entries 500000
python3 scripts\check_gui_evidence.py dist\verify\nfr\<日時>_win
```

- NF-SIZE（3.1）、NF-CPU（3.6）、NF-EXEDIR（4.5）: 常に判定する。 NF-CPU は、測定の 60 秒の間に、監視の対象でファイルが変わると、FAIL になることがある
- NF-MEM（3.2）: 50 万件以上で 100 MiB 以下なら PASS、50 万件以下で超えたら FAIL、ほかは MANUAL
- 手作業: 応答の時間（NF-TIMING。 `timing-trace` の版）


## 実行

`verify_actions.ps1` が、試験データ（`%TEMP%\furler-v2\x`）の `echoargs.exe` の複製を Furler で実行し、引数、作業ディレクトリ、実行ファイル名で判定する。 約 2 分。 事前に `build\build_run.ps1 -Step Release,TestTools` でビルドする。 Enter を送る前に、対象が試験用のフォルダーの中にあることを確かめる。

```
powershell -ExecutionPolicy Bypass -File tests\gui\verify_actions.ps1
python3 scripts\check_gui_evidence.py dist\verify\actions\<日時>
```

- AX-ONE*、LNK、MULTI*: 1 件、ショートカット、複数選択の実行と、作業ディレクトリ（要件 1.1、1.2、2.1、2.2、2.4、2.5）
- AX-GONE*、PART-*: 存在しない対象と、一部の失敗（2.7、5.2、`ui` 1.8）
- AX-EXT-*、SPECIAL: 外部アプリケーションの引数と作業ディレクトリ、特殊な文字のファイル名、実行ファイルがない定義（3.2、3.5、3.7、3.10）
- AX-RUN*: 実行モード（4.1、4.5）
- AX-ARGS-*、COPY-*: 引数入力モードと、パスの取得（6.1、6.2、6.5、6.7）
- AX-CLICK*、DBLCLICK: 候補のクリックとダブルクリック（`ui` 3.11、3.13。 行の位置は、入力欄の下をクリックして探す）
- AX-SWITCH-*: 引数入力モードで、同じ候補と別の候補の Tab（`keybindings-modes` 3.8。 引数を受け取れない候補は、確かめない）
- AX-HIST-*: 履歴の消去の確認の「いいえ」と「はい」（`history-ranking` 4.1、4.2、`ui` 5.5。 ボタンは `WM_COMMAND` で選び、Enter は送らない。 履歴は、終わりに戻る）
- 手作業: フォルダーをエクスプローラーで開く（2.3）、失敗の文言（5.5）、昇格の取り消し（5.8）、リンク先のない `.lnk`（5.9）、クリップボードの失敗（6.8）


## 実行の手作業の項目

`manual_actions.ps1` が、試験データ（`%TEMP%\furler-v2\m`）と専用の設定を用意し、項目ごとに操作と期待を表示する。 利用者は Furler で操作し、コンソールに戻って `y`、`n`、`s` を入力する。 約 5 分。

```
powershell -ExecutionPolicy Bypass -File tests\gui\manual_actions.ps1
python3 scripts\check_gui_evidence.py dist\verify\actions_manual\<日時>
```

- AM-CLIP（要件 6.8）: スクリプトがクリップボードを開いたままにして、パスの取得を失敗させる（自動）
- AM-TEXT、IMAGE、FOLDER（2.1、2.3）、RUN-CMD、RUN-URL（4.1）、UAC（5.8）、LNK（5.9）: 手作業


## 呼び出しと既定のキー

`verify_keys.ps1` が自動で判定する。 約 3 分。 呼び出しキー（`Win+Ctrl+I`、`Win+Ctrl+Shift+J`）を送り、キーの登録の失敗は、スクリプトが先に同じキーを登録して起こす。

```
powershell -ExecutionPolicy Bypass -File tests\gui\verify_keys.ps1
```

- KY-HOTKEY*、REGFAIL*、OLDKEY、NEWKEY: 呼び出しキー（`keybindings-modes` 1、4.4）
- KY-DOWN〜ESC、FOCUS: 既定のキーでの移動、カーソル、インデックスの切り替え（2.7、2.10、2.13）
- KY-RELOAD、QUIT*: 再読み込みと終了（4.1、5.1）
- KY-ORPHAN、SAVE、QUIT-SAVE、FIRST-CONFIG: スナップショットと既定の設定（`index` 1.7、6.1、6.8、6.9）
- KY-ENV-OS、ENV-UAC: Windows 11 の 64bit と、昇格なしの起動（`nfr` 1.1、1.2）。 管理者として実行した PowerShell では、ENV-UAC が `MANUAL`
- KY-TYPE-*、PASTE、SELECT、UNDO: 入力欄の更新と、貼り付け、範囲選択、取り消し（`ui` 2.1、2.4）
- KY-START-*: 表示のたびに、既定の状態で始まること（`keybindings-modes` 3.1。 START-SAME、DIFF、RUN-SAME、RUN-DIFF は画像の判定）
- KY-LOG-PLACE、MISSING-*: 保存先の場所と、フォルダーの作成（`nfr` 4.2、4.3。 最後に、保存先を別の名前に変えて確かめ、元へ戻す）
- KY-SECOND*、BLUR*: 二重の起動と、他のウィンドウがアクティブになったとき（`ui` 1.6、1.9）
- KY-REGFAIL-HINT: 呼び出しキーを登録できないとき、案内の行が出て、ウィンドウが高くなる（`keybindings-modes` 1.5。 文言は `hotkey.png`）


## ウィンドウの位置とタイトルバー

`verify_window.ps1` が、ウィンドウの矩形とスタイルで判定する。 約 1 分半。 マウスのドラッグとクリックを行う。

```
powershell -ExecutionPolicy Bypass -File tests\gui\verify_window.ps1
```

- WN-POS、DRAG、*-DRAG、NOSAVE*、SAVE*: 表示の位置、移動、位置の保存（`ui` 1.3、10.2〜10.6、10.13）
- WN-TITLE*、CLOSE: タイトルバー（10.10〜10.12）
- WN-GROW: 下端の近くで行が増えると、作業領域の内に収まる（10.7）
- 撮影の判定: ダークのタイトルバー（WN-TITLE-DARK。 10.15）
- 手作業: タスクバーと Alt+Tab（WN-TASKBAR。 1.5）、DPI の異なるモニター（WN-DPI。 10.14）


## アイコンの保存

`verify_ui_icon_cache.ps1` が、保存のファイル（`icons.bin`）の有無と、ログの読み込みの件数で判定する。 約 1 分。

```
powershell -ExecutionPolicy Bypass -File tests\gui\verify_ui_icon_cache.ps1
```

- IS-SAVE、ONE-FILE、LOAD、LOG: 保存と、次の起動での読み込み（`ui` 12.8）
- IS-RELOAD-DIR: 保存先を変える設定の再読み込み（`ui` 12.16 のうち、保存先。 方式と保持する数は、確かめない）


## DLL の探索先

`verify_dll_search.ps1` が、`furler.exe` を `%TEMP%` のフォルダーに複製し、読み込まれる System32 の DLL の本物の複製を隣に置いて、読み込み元を調べる（`nfr` 1.7）。 約 30 秒。 偽の DLL は作らない。 DLL ごとの読み込み元と、KnownDLLs かどうかは、記録の `modules.csv`、読み込んだすべての DLL は `loaded_all.csv` にある。 Windows の外の DLL があれば、`DL-OUTSIDE` が `MANUAL` になる。

```
powershell -ExecutionPolicy Bypass -File tests\gui\verify_dll_search.ps1
```


## 診断ツールの DLL の探索先

`verify_tools_dll_search.ps1` が、`dist\bin\tools` の `furler-inspect.exe` と `furler-report.exe` を `%TEMP%` のフォルダーに複製し、読み込まれる System32 の DLL の本物の複製を隣に置いて、読み込み元を調べる（`nfr` 1.7。 全体レビュー ACT-09）。 約 20 秒。 偽の DLL は作らない。 診断ツールは終了が速いため、標準出力を読まない起動で出力を詰まらせ、プロセスが生きている間に、読み込み済みの DLL を読む。 `furler-inspect` には、合成の履歴ファイル（300 件）を渡す。 `furler-report` は、実際の保存先を読み取り、出力が詰まらないほど小さいときは、`TD-REPORT-PRE` が FAIL になる。

```
powershell -ExecutionPolicy Bypass -File tests\gui\verify_tools_dll_search.ps1
```

- TD-INSPECT-PRE、TD-REPORT-PRE: 前提（出力で詰まった状態で、System32 の DLL を 1 個以上読み込んでいる）
- TD-INSPECT-LOADED、TD-REPORT-LOADED: 実行ファイルのフォルダーに置いた同名の DLL を、読み込まない。 ツールごとの読み込み元は、記録の `modules.csv`


## 診断ツール

`verify_tools.ps1` が、配布の zip（`dist\release` の最新）を `%TEMP%\furler-tools-test` に展開し、`tools\` の 3 つの実行ファイルを確認する（`nfr` 10.4〜10.7。 手順書は `docs/verification/tools_runbook.md` の T1〜T10 と同じ内容）。 約 1 分。 実行の前に、`build\build_run.ps1 -Step Release,Package` を行い、通知領域のアイコンから Furler を終了する。

- 設定（`configs/config_tools.toml`）、履歴（合成のパス 2 件）、スナップショットは、確認の間だけ差し替え、終わりに元へ戻す。 診断ビルドの確認の間は、`Win+Ctrl+J` をフックで受ける
- 項目: `TL-LAYOUT`（tools の構成）、`TL-REP-*`（レポートの内容）、`TL-RED-*`、`TL-FULL`（秘匿とパス）、`TL-OUT-GUARD`（保存先への出力の拒否）、`TL-INS-*`（保存ファイルの表示）、`TL-READONLY`（読み取りのみ）、`TL-HOOKTRACE`（診断ビルド）
- 記録は `dist\verify\tools\<日時>\`（`report.txt`、`report_full.txt`、`inspect_*.txt`、`hook_trace.log`）

```
powershell -ExecutionPolicy Bypass -File tests\gui\verify_tools.ps1
python scripts\check_gui_evidence.py dist\verify\tools\<日時>
```


## 他の確認の状況

次のスクリプトは、利用者が手順を実行して記録する（項目の判定を `checks.csv` に移すのは、これからである）: `verify_path_rules.ps1`（パスの規則の手作業の確認。 自動の確認は、上の `verify_index_options.ps1`）（アクション）、`verify_review_fixes.ps1`（全体レビューの修正）。
