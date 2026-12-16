# 文字の装飾の実機の確認手順

Windows 実機で、候補の行とラベルの文字の装飾（太字、斜体、下線、取り消し線、色）を確かめる。
対象は、仕様 `ui` の要件 4.4、8.3、14（タスク 13.16）である。
利用者が実行し、結果を `dist/verify/` に記録する。


## 前提

- ビルド: `dist\bin\furler.exe` が、要件 14 の実装を含むこと（`powershell -ExecutionPolicy Bypass -File build\build_run.ps1 -Step Release,TestTools`）
- 試験データ: `%TEMP%\furler-v2\ui\kinds`（スクリプトが、なければ作る）。 ファイル `furler_k_a1.txt` などと、フォルダー `furler_k_b2` などと、フォルダーへのジャンクション `furler_k_appli_junction` が、名前の順に並ぶ
- Furler を終了しておく（通知領域のアイコンから「Quit」）
- 実行中は、マウスとキーボードに触れない


## 自動で確かめる項目

次のコマンドを、プロジェクトのルートで、PowerShell で実行する（約 1 分）。

```
powershell -ExecutionPolicy Bypass -File tests\gui\verify_ui_decor.ps1
```

実行したら、Claude に伝える。 Claude が、`dist/verify/ui_decor/<日時>/` を読み、`scripts/check_gui_evidence.py` で判定する。

| ID        | 確かめること                                                                                       | 判定                     |
|-----------|----------------------------------------------------------------------------------------------------|--------------------------|
| DC-B-diff | 規則（設定 b）で、一覧が基準から変わる                                                             | `diff_list`              |
| DC-R-same | 基準（設定 a）に戻して再読み込みすると、一覧が、最初と同じになる                                   | `same_list`              |
| DC-N-same | `default_decoration = false` でも、補いで拡張子の下線が付き、一覧が基準と同じになる                | `same_list`              |
| DC-N-log  | その間、警告 `ui.ext_plain_restored` が、再読み込みごとに 1 回出る                                 | `checks.csv`（ログ）     |
| DC-P-diff | `allow_plain_extension = true` で補わず、拡張子の下線がなくなる                                    | `diff_list`              |
| DC-P-log  | その間、警告 `ui.ext_plain_restored` が出ない                                                      | `checks.csv`（ログ）     |
| DC-H-diff | 検索語に一致した部分の規則（設定 e）で、一覧が変わる                                               | `diff_list`              |
| DC-L-diff | ラベル `Run:` の装飾（設定 f）で、入力欄が変わる                                                   | `diff_input`             |
| DC-I-same | 斜体の名前の後ろに空白を足しても、一覧が同じになる（斜体の右端が欠けない）                         | `same_list`              |
| DC-ARGS   | `F3` で Apps に切り替え、`Tab` の引数入力で、ラベル `Args:` の装飾（設定 f。斜体）が、入力欄に出る | `diff_input`             |
| DC-HC     | 通常: 色の指定の有無で一覧が変わる。 ハイ コントラスト: 同じになる（OS の色を使う）                | `diff_list`、`same_list` |


## ハイ コントラストの確認

DC-HC は、実行したときの Windows の状態で、判定が変わる。 ハイ コントラストが無効なら、「色の指定で一覧が変わる」ことを判定し、有効なら、「同じになる」ことを判定する。 後者を確かめるには、Windows の設定でハイ コントラストを有効にしてから、`-Label hc` を付けて、もう一度実行する（スクリプトは、設定を変えない）。 確認の後、ハイ コントラストを元に戻す。

```
powershell -ExecutionPolicy Bypass -File tests\gui\verify_ui_decor.ps1 -Label hc
```


## 見て判断する項目

設定は、`tests\gui\configs\config_decor_{a..f}.toml` を、`%APPDATA%\Furler\config.toml` に置き、ウィンドウで F5 を押して再読み込みする。 検索語は `furler_k` を入力する。

- DC-LOOK: 設定 b。 `.txt` が太字の青、フォルダー（`furler_k_b2` など）が斜体、ジャンクションが取り消し線で表示される。 文字が読める。 撮るもの: `dc_look.png`
- DC-SEL: 設定 b。 現在の行（選択した行）が、ファイルのとき、`.txt` の色が青でなく、選択の文字色になる。 太字は反映される。 撮るもの: `dc_sel.png`
- DC-WIDTH: 設定 b と e。 太字と斜体にしても、文字が重ならない。 日本語の名前が斜体のとき、字形が合成で表示される。 背景の素材（`[ui.backdrop] type = "mica"`）を指定したとき、取り消し線と下線が見える。 撮るもの: `dc_width.png`


## 記録

`dist\verify\<日時>_ui_decor.md`（`tests\gui\verify_template.md` を複製）に、項目ごとの合格、不合格、未実施を書く。 見つけた不具合は、再現の手順と画像を添える。
