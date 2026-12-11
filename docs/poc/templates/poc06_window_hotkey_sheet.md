# PoC-06 チェックシート（ウィンドウ、ホットキー、IME）

記入して `dist/verify/poc/<日時>_poc06_sheet.md` に置く。 該当しない項目は「未実施」と書く。


## 実行するコマンド

プロジェクトのルート（`Cargo.toml` のあるフォルダー）で、管理者権限のない通常の PowerShell を開いて実行する。 先に `build\poc_run.ps1 -SkipTests` でビルド済みであること（成果物は `dist\bin\poc`）。

```powershell
# 方式 1（既定）。呼び出しキーは Win+Ctrl+I
powershell -ExecutionPolicy Bypass -File poc\tests\poc06_window.ps1 -Hotkey Win+Ctrl+I -Activate 1

# 前面化の方式 2〜4 を、-Activate を変えて、順に試す
powershell -ExecutionPolicy Bypass -File poc\tests\poc06_window.ps1 -Hotkey Win+Ctrl+I -Activate 2
powershell -ExecutionPolicy Bypass -File poc\tests\poc06_window.ps1 -Hotkey Win+Ctrl+I -Activate 3
powershell -ExecutionPolicy Bypass -File poc\tests\poc06_window.ps1 -Hotkey Win+Ctrl+I -Activate 4

# 呼び出しキーの候補を変えて、登録の成否を確かめる（Win+Space、Alt+Space、F13 など）
powershell -ExecutionPolicy Bypass -File poc\tests\poc06_window.ps1 -Hotkey Alt+Space

# OS の色・フォント・テーマの設定を表示する（フォントと色のカスタマイズの設計のための調査）
cd dist\bin\poc
.\poc-window.exe --sysinfo
cd ..\..\..

# フォーカスを失っても閉じない / IME の変換中の文字列で検索する
powershell -ExecutionPolicy Bypass -File poc\tests\poc06_window.ps1 -CloseOnBlur off
powershell -ExecutionPolicy Bypass -File poc\tests\poc06_window.ps1 -ImeLive on
```

- 実行すると確認項目が表示される。 Enter を押すと `poc-window.exe` が起動する。 終了は、通知領域のアイコンのメニューから行う
- 実行ごとのログは、`dist\bin\poc\poc-results\poc06.log` に追記される。 実行の終了後に、`dist\verify\poc\<日時>_<Tag>_poc06\poc-results\` にも複製される
- 方式を変えるたびに、下の表の「方式」の欄に、使った `-Activate` の値を書く


## 環境

- 実施日時:
- Windows の版（`winver`）:
- 実行ユーザの権限（標準ユーザ / 管理者）:
- モニター（枚数、解像度、拡大率）:
- IME（Microsoft IME / その他）:
- `poc-window.exe` のビルドの日時:


## 呼び出しキー

各キーを `--hotkey` で指定して実行する。 「本来の動作」は、そのキーの通常の機能（`Win+Space` なら入力言語の切り替え）が使えるか。 `Ctrl+Alt+Space` は、別のアプリケーションが使用しているため試験の対象から外した。

1. Win+Ctrl+I: 登録（成功 / 失敗: コード）、本来の動作（Windows の機能が残る / 失われる）、メモ:
2. CapsLock: 利用者の環境で無効化されているため未実施。 他の環境で確かめる場合のみ記入する:
3. Alt+Space: 登録、本来の動作、メモ:
4. Win+Space: 登録、本来の動作、メモ:
5. F13: 登録（キーがない場合は未実施）:
6. 他のアプリが同じキーを使用中の場合の挙動:


## 前面化

方式 1〜4 ごとに、呼び出しキーを 20 回押し、最前面になり入力できた回数を書く。

1. メモ帳の前面から: 方式 1 / 方式 2 / 方式 3 / 方式 4:
2. ブラウザーの前面から:
3. エクスプローラーの前面から:
4. 全画面の動画の前面から:
5. ストア アプリの前面から:
6. 管理者権限のアプリの前面から（ホットキーが届くか、前面化できるか）:
7. リモート デスクトップ内から:
8. 前面化に失敗したときの通知領域のアイコンの点滅（確認できた / できない）:


## 入力（IME）

1. 変換中の通知（`poc06.log` の該当行の番号と順序）:
2. 変換中の Enter で、誤って実行されたか（はい / いいえ）:
3. 変換候補のウィンドウの位置（入力欄の下に出る / ずれる）:
4. 半角英数の直接入力で、1 文字ごとに更新されたか:
5. メモ:


## 表示と閉じる動作

1. DPI が異なるモニター間の移動で、文字がぼやけるか:
2. ウィンドウの位置（上端から 20%）の印象:
3. 他のウィンドウのクリックで閉じる（正常 / IME の候補ウィンドウで誤って閉じた）:
4. 起動済みでの再起動で、既存のウィンドウが表示されたか:
5. 呼び出しから入力できるまでの時間（`poc06.log` の値の中央値）:
6. 常駐 10 分の CPU 使用率とメモリ:


## 総合

- 既定の呼び出しキーの推奨:
- 採用する前面化の方式:
- 変換中の検索の更新（する / しない）:
- 気付いたこと:
