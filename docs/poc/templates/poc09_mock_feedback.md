# PoC-09 評価シート（操作モック）

通常は、`poc\tests\manual_quick.ps1`（約 15 分、記入不要）を使う。 本書は、項目を網羅するための詳細版で、必要な項目だけを参照する（`docs/poc/poc_manual_quick.md`）。


記入して `dist/verify/poc/<日時>_poc09_feedback.md` に置く。 評価は 1（不満）〜5（満足）。 `poc-results\poc09_latency.csv` も同じ場所に置く。


## 実行するコマンド

プロジェクトのルート（`Cargo.toml` のあるフォルダー）で、管理者権限のない通常の PowerShell を開いて実行する。 先に `build\poc_run.ps1 -SkipTests` でビルド済みであること（成果物は `dist\bin\poc`）。

```powershell
# スタート メニューと攻撃の事例を索引にして起動する
powershell -ExecutionPolicy Bypass -File poc\tests\poc09_mock.ps1 -Source startmenu,evil

# 自分のフォルダーを索引にする
powershell -ExecutionPolicy Bypass -File poc\tests\poc09_mock.ps1 -Source "<フォルダーのパス>"

# 100 万件（登録の上限）の合成データで起動する
powershell -ExecutionPolicy Bypass -File poc\tests\poc09_mock.ps1 -Source synthetic:1000000

# 設定ファイルを変えて起動する（mock.toml を複製して編集したもの）
powershell -ExecutionPolicy Bypass -File poc\tests\poc09_mock.ps1 -Source startmenu -Settings "<設定ファイルのパス>"
```

- 「攻撃の事例」（`evil`）を使うには、先に `poc\tests\poc08_exec.ps1` を実行して、`dist\bin\poc\poc-evil` を作る
- 終了は、通知領域のアイコンのメニューから行う。 応答時間は、`dist\bin\poc\poc-results\poc09_latency.csv` に記録される
- 操作キー: Enter 実行、Ctrl+Enter 外部アプリケーション、Esc 閉じる、F2 検索モード、F3 インデックス、F4 実行モード、F5 設定の再読み込み、F6 履歴の消去


## 環境

- 実施日時:
- Windows の版、モニター、IME:
- `mock.toml` の内容（変更した値）:
- データ（`--source` の指定）:


## シナリオの評価

各シナリオに、評価と、気付いたことを書く。

1. 起動と呼び出し（位置、大きさ、速さ）: 評価 / メモ:
2. 数文字で起動（操作の回数と速さ）:
3. 日本語の入力（`ime_live` の on / off の比較、選好 A=on B=off）:
4. 検索モードの切り替え（現在のモードの分かりやすさ）:
5. 正規表現の AND（`\x20` の許容）:
6. インデックスの切り替え（待ち時間、分かりやすさ）:
7. 複数選択と実行（選択の表示と操作）:
8. 実行モード（コマンドと URL）:
9. 攻撃の事例の識別（`ext_emphasis`: bold / color / underline のどれが良いか。`control_char_style`: code / name）:
10. 表示形式の比較（`path_style`: inline / second_line / right。`icons`: on / off）:
11. 閉じる動作（`close_on_blur`、`clear_on_show` の選好）:
12. 大量の件数の体感（100 万件の入力の応答）:
13. 通知領域のアイコン（クリックとメニュー）:
14. エラーの表示（不正な正規表現）:
15. フォントと色（`mock.toml` の `font_face`、`font_pt`、`color_*` を変更して F5。OS の既定との比較、ダーク配色の例、使いたい書体と色）:
16. 全体の印象（10 分の操作）:


## 決めたい項目の選好

要件の草案の推奨案に対して、変更したいものに印を付ける。

1. 表示行数の既定 10 → 変更案:
2. ウィンドウの位置（上端から 20%）→ 変更案:
3. 毎回、入力欄を空にする → 変更案:
4. 他のウィンドウのアクティブ化で閉じる → 変更案:
5. 検索語が空のとき、すべての項目を表示 → 変更案:
6. 並び順（履歴、ファイル名）→ 変更案:
7. 既定のキー割り当て → 変更案:
8. マウス操作の要否:
9. 通知領域のアイコンのメニュー項目 → 変更案:


## 足りない機能と不要な機能

- 足りない機能:
- 不要と感じた機能:


## モックの不具合

仕様の不具合と区別して書く。

- 現象と再現の手順:
