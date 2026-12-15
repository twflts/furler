# 全体レビューの修正の実機の確認手順

Windows 実機で、2026-12-12 の全体レビュー（`bug_reports/20261212`。 非公開）の High の修正のうち、自動の確認（`tests\gui\verify_review_ui.ps1`、`verify_actions_args.ps1`）が覆えないものを確認する手順である。
利用者が実行し、Claude が記録を読んで、結果を `dist/verify/` に記録する。


## 自動の確認

- WIN-01: Mica とカーソル色の指定で、表示と再読み込みを繰り返しても終了しない。 `verify_review_ui.ps1` の `RV-WIN01-alive`、`RV-WIN01-input`
- WIN-02: 実体のない候補を表示したまま待つ間、CPU 時間が増え続けない。 `verify_review_ui.ps1` の `RV-WIN02-cpu`
- ACT-01: Tab が効かない対象で、理由の行が出る。 `verify_actions_args.ps1` の `AR-REASON-*`
- UIR-03: 名前が長い対象でも、入力欄が、ウィンドウの内側に残る。 `verify_actions_args.ps1` の `AR-LONG-LABEL`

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

1. `dist\bin\furler-report.exe` と `furler-inspect.exe` を、空のフォルダー（`%TEMP%` の下）に複製する
2. `furler.exe` の DLL の確認（`tests\gui\verify_dll_search.ps1`）と同じ手順で、System32 にある DLL の名前（例: `version.dll`）の本物のファイルを、同じフォルダーに複製する
3. 各ツールを、`--help` つきで起動し、読み込まれた DLL の読み込み元が、System32 であることを確かめる（Process Explorer の DLL の一覧、または `Get-Process` の `Modules`。 終了が速いため、`Start-Sleep` を入れた起動の補助を使う）

自動の確認（`verify_dll_search.ps1`）は、`furler.exe` だけが対象である。
