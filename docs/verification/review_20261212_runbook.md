# 全体レビューの修正の実機の確認手順

Windows 実機で、2026-12-12 の全体レビュー（`bug_reports/20261212`。 非公開）の High の修正のうち、自動の確認（`tests\gui\verify_review_ui.ps1`、`verify_actions_args.ps1`）が覆えないものを確認する手順である。
利用者が実行し、Claude が記録を読んで、結果を `dist/verify/` に記録する。


## 自動の確認

- WIN-01: Mica とカーソル色の指定で、表示と再読み込みを繰り返しても終了しない。 `verify_review_ui.ps1` の `RV-WIN01-alive`、`RV-WIN01-input`
- WIN-02: 実体のない候補を表示したまま待つ間、CPU 時間が増え続けない。 `verify_review_ui.ps1` の `RV-WIN02-cpu`
- ACT-01: Tab が効かない対象で、理由の行が出る。 `verify_actions_args.ps1` の `AR-REASON-*`
- UIR-03: 名前が長い対象でも、入力欄が、ウィンドウの内側に残る。 `verify_actions_args.ps1` の `AR-LONG-LABEL`

Medium・Low の修正は、`tests\gui\verify_review_m4.ps1`（区分 `review_m4`、ID `RM4-*`）で確かめる。 約 3 分。 アプリケーションは起動せず、Enter は送らない。

- WATCH-13、WATCH-18: 監視の対象を消して作り直し、F5 で再読み込みした後、増えたファイルが見つかる。 警告に、インデックスの名前が付く。 `RM4-WATCH13-diff`、`RM4-WATCH18-name`
- WATCH-09: 走査の途中で終了を要求しても、5 秒以内に終わる。 `RM4-WATCH09-exit`
- WIN-17: 終了の保存が失敗したとき、ログに `store.write_failed` が残る。 `RM4-WIN17-log`
- WIN-08: Mica、タイトル バー、入力欄の背景色を、F5 で切り替えても、終了しない。 `RM4-WIN08-alive`、`RM4-WIN08-input`
- KEY-06: `none` を割り当てた Ctrl+Backspace と Ctrl+Space で、入力欄に文字が入らない（割り当てのないキーは、入力欄の標準の処理のまま）。 `RM4-KEY06-*`
- KEY-08: 履歴の消去の確認の表示中に、ホットキーを押しても、ウィンドウとダイアログが残る。 `RM4-KEY08-*`
- WIN-12: 前回の取り残しの `icons.bin.tmp` が消え、終了の保存の後、`icons.bin` だけが残る。 `RM4-WIN12-*`

判定は、`python3 scripts/check_gui_evidence.py dist/verify/<区分>/<日時>` を実行し、出力をそのまま報告する。


## 手作業の確認

### WIN-04: 設定ファイルを開く

1. Furler を起動する
2. 通知領域のアイコンを右クリックし、「Open settings file」を選ぶ
3. 設定ファイルが、既定のエディターで開くことを確かめる。 「Open data folder」も同じように確かめる

サードパーティのシェル拡張を入れた環境で、失敗がないことが目的である。 結果は、`RV-WIN04-open` に記録する。


### KEY-01: Emacs が後から起動する環境

1. `hook_keys = ["W-a"]` を設定し、Furler を起動する
2. 後から、`runemacs.exe` を起動して、前面にする
3. Win+A を押して、Furler を開き、閉じる。 もう一度、Emacs が前面の状態で、Win+A を押す
4. 2 回目も、Furler が開くことを確かめる

`dist\bin\test\` の `hooktrace` 付きビルドを使うと、`dist\logs\` のログで、Emacs の注入（`dwExtraInfo` が 0）と、Furler のマスク キー（`dwExtraInfo` が 0x4655524C）を区別して確かめられる（`hook_trace_runbook.md`）。


### WATCH-04: 空のドライブのルート

1. ファイルもフォルダーもない、空のドライブ（仮想ディスクや空の USB メモリ）を用意する。 ルートを、インデックスの `paths` に入れる
2. ドライブに `a.txt` を作り、Furler を起動して、索引に入ったことを確かめる
3. Furler を終了し、`a.txt` を削除して、Furler を起動する
4. 差分走査が終わった後、`a.txt` が検索結果に出ないことを確かめる

管理者の権限がない環境では、仮想ディスクを作れないことがある。 その場合は、空の USB メモリを使う。


### WATCH-01: 起動直後の変更

1. 監視の対象に、多数（数千）のサブフォルダーを持つフォルダーを含める。 スナップショットが保存された後、Furler を終了する
2. 終了中に、対象のフォルダーに、`b.txt` を追加する
3. Furler を起動した直後（1 秒以内）に、走査の終わりに近いフォルダーで、`c.txt` を追加する
4. 起動の走査が終わった後、`b.txt` と `c.txt` が検索結果に出ることを確かめる

発生する頻度が低く、毎回は再現しない。 出ない場合は、修正の前の版（`0.1`）でも出るかを、比べる。


### ACT-09: 診断ツールの DLL の探索先

自動の確認は `tests\gui\verify_tools_dll_search.ps1`（区分 `tools_dll_search`、ID `TD-*`）で行う。 手作業は要らない。

```
powershell -ExecutionPolicy Bypass -File tests\gui\verify_tools_dll_search.ps1
python3 scripts\check_gui_evidence.py dist\verify\tools_dll_search\<日時>
```

`furler.exe` の確認は、従来どおり `verify_dll_search.ps1`（区分 `dll_search`）である。


### UIC-05: 古い Windows での透過の設定

Windows 10、または Windows 11 21H2（build 22621 未満）の環境がある場合だけ行う。

1. 設定に `[ui.backdrop] type = "transparent"` を書き、Furler を起動する
2. 状態の行に、背景が使えない旨の警告（`ui.backdrop_unsupported`）が出ないことと、透過が有効なことを確かめる
3. `[ui.backdrop] type = "layered"` と `window_opacity = 50` でも、同じように確かめる


### UIR-15: IME の変換の取り消し

1. 日本語の IME で、`a` を入力して候補を出し、候補の下の方（先頭でない行）を、方向キーで選ぶ
2. 変換を始め（かなを入力）、`Esc` で変換を取り消す。 選択の行が、先頭へ戻らないことを確かめる
3. `ime_live = true` で、確定したとき、検索が 1 回だけ走る（一覧が、確定の直後に、ちらつかない）ことを確かめる
4. `close_on_blur = false` で、変換の途中に、別のウィンドウへフォーカスを移し、戻して、入力を続けても、検索が止まらないことを確かめる（`WM_KILLFOCUS` の挙動は、未確認。 止まるときは、知らせる）


### ACT-06、KEY-13: External Launcher と引数入力モードの遷移

1. 検索語 `foo` を入力し、`Ctrl+Tab`（External Launcher）に入る。 入力欄に `x` を足し、`Tab`（引数入力モード）に入り、`Esc` で戻る。 入力欄が `foo` に戻り、一覧も `foo` の結果であることを確かめる
2. `foo` で `Ctrl+Tab` に入り、`F5` で設定を再読み込みする。 入力欄の `foo` が、消えないことを確かめる
3. 実行ファイル A を `Insert` で選び、`Tab` で引数入力モードに入る。 別の行 B に移動し、`Tab` を押す。 対象が B に替わる（ラベルの名前が B になる）ことを確かめる


### WATCH-08、WATCH-12、KEY-11、WIN-13: 再現できない失敗の経路

自動でも、通常の実機でも、再現できない。 コードの確認と、型検査（`cargo clippy --target x86_64-pc-windows-gnu`）だけで、実機では確認しない。 結果は、`RM4-MANUAL-WATCH08`、`RM4-MANUAL-WATCH12`、`RM4-MANUAL-KEY11`、`RM4-MANUAL-WIN13` に、`MANUAL` のまま残す。

- WATCH-08: 完了ポートの作成の失敗が要る
- WATCH-12: 稼働中の媒体の強制取り外しが要る。 USB メモリーの対象の監視中に、取り外して、CPU 使用率が上がり続けないことを確かめてもよい（任意）
- KEY-11: `PostThreadMessageW` の失敗が要る。 通常の操作（`hook_keys` を変える再読み込み、終了）で、固まらないことは、`verify_keys.ps1` が覆う
- WIN-13: `GetMonitorInfoW` の失敗が要る。 モニターの抜き差し（ドッキングの取り外しなど）の後に、F5 とホットキーでウィンドウが画面内に出ることを確かめてもよい（任意）


### WIN-17: トレイ メニューの表示中のホットキー

1. Furler を起動し、ウィンドウを表示する
2. 通知領域のアイコンを右クリックして、メニューを出す
3. メニューを出したまま、ホットキー（既定は `Win+Ctrl+I`）を押す。 ウィンドウが隠れないことを確かめる。 メニューを閉じる（Esc）

結果は、`RM4-MANUAL-WIN17-tray` に記録する。


### WIN-18: タイトル バーと位置の復元

1. `[ui.window]` の `title_bar = true` と `remember_position = true` を設定し、Furler を起動する
2. ウィンドウを、画面の左端の近くへ動かして閉じ、ホットキーで開き直す
3. 位置が、右へ約 7 画素ずれていく（開き直すたびに、右へ動く）ことがないことを確かめる。 ずれるときは、ずれの量を知らせる（`DWMWA_EXTENDED_FRAME_BOUNDS` の補正は、まだ入れていない）

結果は、`RM4-MANUAL-WIN18` に記録する。
