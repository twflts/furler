# Windows の色への追従の実機の確認手順

Windows 実機で、選択した行の色を Windows のアクセント カラーに合わせる設定（`windows_accent` など）、色を薄める割合、文字の色の自動の選択、選択した行の左端の棒（要件 15）と、`modern` の既定の見た目（要件 16。 薄い選択の塗り、ポインタの下の行の塗り、丸い角、入力ボックスの線、素材の上の層、余白）を、確かめる。
対象は、仕様 `ui` の要件 15、16 とタスク 14.8、15.8 である。 利用者が実行し、結果を `dist/verify/` に記録する。


## 前提

- ビルド: `dist\bin\furler.exe` が、この機能の実装（タスク 14.1〜14.7）を含むこと
- 設定の切り替え: `tests\gui\configs\config_wincolor_<記号>.toml` を `%APPDATA%\Furler\config.toml` に複製し、ウィンドウで F5 を押して再読み込みする
- Windows の設定は、このスクリプトが変えない。 項目の指示に合わせて、利用者が設定アプリで変える。 変えた設定は、終わりに、元へ戻す
- 画素の値は、96 DPI（表示倍率 100 %）の値である


## 設定

| 記号 | 内容                                                                              |
|------|-----------------------------------------------------------------------------------|
| a    | ライト、`[ui.list.selection] background = "windows_accent"`（割合の既定 20）      |
| b    | ライト、`windows_accent`、割合 100（文字は、対比が 4.5 未満のため、自動で変わる） |
| c    | ダーク、`windows_accent`（割合の既定 20）                                         |
| d    | ライト、`"#000000"` を割合 4、棒（`windows_accent_base`、幅 4）                   |
| e    | ライト、指定なし（`modern` の既定。 選択した行は、背景に黒を 4 % 混ぜた色）       |
| f    | ライト、`[ui.input.colors] focus = "#FF00FF"`（入力ボックスの下端の線の色）       |
| g    | `classic`、ライト、指定なし（従来の配色と寸法。 選択した行は `COLOR_HIGHLIGHT`）  |


## 自動の撮影と判定

`tests\gui\verify_ui_wincolor.ps1` が、設定の差し替え、起動と表示、検索語の入力、F5 の再読み込み、撮影、選択した行の色の判定を、ケース a〜o について自動で行う（h〜k は背景の素材 mica、l〜o はポインタの下の行。 ポインタは、スクリプトが動かす）。 Windows の設定は変えない。

1. 通知領域のアイコンから Furler を終了する。 Windows のモード（ライト、ダーク）は、どちらでもよい（設定が、Furler のテーマを固定する）
2. プロジェクトのルートで、次を実行する。 実行中（約 2 分）は、マウスとキーボードに触れない

    ```
    powershell -ExecutionPolicy Bypass -File tests\gui\verify_ui_wincolor.ps1
    ```

3. 判定する

    ```
    python3 scripts\check_gui_evidence.py dist\verify\ui_wincolor\<日時>
    ```

判定する項目（`checks.csv`）:

| ID           | 内容                                                                                                                 |
|--------------|----------------------------------------------------------------------------------------------------------------------|
| WC-A-ROW     | a の選択した行が、一覧の背景に `AccentDark1` を 20 % 混ぜた色である                                                  |
| WC-A-LOG     | `ui.windows_color_unavailable` の警告がない                                                                          |
| WC-B-ROW     | b の選択した行が、`AccentDark1` そのものである                                                                       |
| WC-C-ROW     | c の選択した行が、ダークの背景に `AccentLight2` を 20 % 混ぜた色である                                               |
| WC-D-ROW     | d の選択した行が、黒を割合 4 で混ぜた色である                                                                        |
| WC-D-BAR     | d の棒が、`SystemAccentColor` である                                                                                 |
| WC-E-ROW     | e の選択した行が、背景に黒を 4 % 混ぜた色（`modern` の既定）である                                                   |
| WC-E-BAR     | e の棒と入力ボックスの線が、`AccentDark1`（`modern` の既定）である                                                   |
| WC-F-FOCUS   | f の入力ボックスの下端の線が、指定の色（`#FF00FF`）である                                                            |
| WC-G-ROW     | g の選択した行が、`COLOR_HIGHLIGHT`（従来の配色）である                                                              |
| WC-C-LOG     | ダークの背景と文字を OS から取れた（ログ `ui.dark_colors_source` が `[name: os]`。 要件 16.12）                      |
| WC-H-OPACITY | h（`modern`、mica、`background_opacity = 25`）の選択した行が半透明である（要件 16.13。 素材を使えないときは MANUAL） |
| WC-I-OPACITY | i（h に `[ui.list.selection] background_opacity = 100`）の選択した行が不透明である（指定が既定に勝つ）               |
| WC-J-OPACITY | j（`modern`、mica、`background_opacity` なし）の選択した行が不透明である                                             |
| WC-K-OPACITY | k（`classic`、mica、25）の選択した行が不透明である（`classic` は引き継がない）                                       |
| WC-L-HOVER   | l のポインタの下の行が、指定の色（`#00FF00`）で塗られる（要件 16.4）                                                 |
| WC-M-HOVER   | m（`hover = false`）で、ポインタの下の行を塗らない                                                                   |
| WC-N-HOVER   | n（`classic`）の既定は、ポインタの下の行を塗らない                                                                   |
| WC-O-HOVER   | o（`classic`、`hover = true`）は、ポインタの下の行を塗る                                                             |
| WC-LOOK      | 見て判断する項目（下の手作業）。 MANUAL                                                                              |


## 手作業の項目

撮影（`dist\verify\ui_wincolor\<日時>\*.png`）を見て、次を確かめる。

1. M1（要件 15.4、15.6）: `01_a` で、選択した行が、背景より、わずかに色づいて見え、文字が読める。 `02_b` で、選択した行がアクセント カラーで塗られ、文字が、黒または白で、読める
2. M2（要件 15.7）: `04_d` で、選択した行の左端に、棒が見える。 棒は、行の上下の中央にあり、行の高さの約 2/3 で、文字とアイコンの位置が、棒のない場合と同じである
3. M3（要件 15.8）: Furler を表示したまま、設定アプリの「個人用設定 > 色」で、アクセント カラーを別の色（赤など）に変える。 設定 a で、数秒以内に（または、F5 で）、選択した行の色が、新しいアクセント カラーに変わる
4. M4（要件 15.8）: M3 の後、`%LOCALAPPDATA%\Furler\furler.log` に、`ui.color_change_received` の行が出る。 行の `[name: ...]` が、どの通知で届いたかを示す（`WM_SETTINGCHANGE ImmersiveColorSet`、`WM_DWMCOLORIZATIONCOLORCHANGED`、またはない）。 結果を知らせる（設計の「実機で未確認の事項」）
5. M5（要件 15.10）: ハイ コントラスト（設定アプリのコントラスト テーマ）を有効にして、設定 a と d で、選択した行が、システムの色（`COLOR_HIGHLIGHT`）で塗られ、棒（d）が、選択した行の文字の色になる。 色の指定と割合が使われない
6. M6（要件 15.1）: 設定 c（ダーク）で、選択した行が、明るい派生色（`AccentLight2`）を薄めた色で、ダークの背景になじむ
7. M7（要件 16.2）: 設定 e で、選択した行が、背景より、わずかに暗く（ライト）見え、文字の色が通常の文字と同じで、左端にアクセント カラーの棒（端が丸い）がある。 `classic`（`[ui] style = "classic"`）では、従来の選択の色で、棒がない
8. M8（要件 16.4）: 設定 e で、ポインタを一覧の選択していない行の上に置くと、その行が薄く塗られる（選択した行の塗りと同じ色。 棒はない）。 ポインタを動かすと、塗りが追従し、ウィンドウの外へ出すと消える。 `[ui.list] hover = false` で、塗られない。 `[ui.list.colors] hover_background = "#FFE0E0"` を書いて F5 で、その色で塗られる
9. M9（要件 16.5）: 設定 e で、選択した行、ポインタの下の行、入力ボックスの角が、丸い（半径は、96 DPI で 4 画素。 `[ui.window] corner = "square"` で、直角）。 GDI の丸みは、平滑化されない。 縁のぎざぎざが気になる場合は知らせる
10. M10（要件 16.6）: 設定 e で、入力ボックスの下端に、アクセント カラーの線（太さ 2 画素）がある。 設定 f で、線が `#FF00FF` になる。 `[ui.input] focus_line = false` で、線がない
11. M11（要件 16.7）: `[ui.backdrop] type = "mica"` で、一覧と状態の背景に、素材の上の薄い層（ライトは白に近い 50 %、ダークは 30 %）があり、文字が読める。 壁紙の色が強い場合に、読めるかを確かめる。 `[ui.backdrop] background_opacity = 0` で、層がなくなり、素材だけになる
12. M12（要件 16.8）: `[ui.backdrop] type = "acrylic"` で、一覧の強調（`accent`）と入力ボックスのラベルが、通常の文字の色で描かれる。 `[ui.colors] accent = "#005FB8"` を書くと、その色で描かれる
13. M13（要件 16.9）: 設定 e で、外周の余白、領域の間隔が、これまでより広い（外周 12、間隔 8、入力ボックスの上下の余白 8、状態の行間 8）。 見た目が詰まらず、過剰に広くない。 `[ui.window] padding = 10`、`gap = 6` で、従来の余白に戻る
14. M14（要件 16.1）: ライトの薄い文字（パス）が、背景に対して読める（背景と文字から求めた色。 白と黒なら `#737373`）

15. M15（要件 16 は、素材を使わない `classic` の見た目を変えない）: 設定 g で、選択した行が、`COLOR_HIGHLIGHT` で塗られ、左端の棒、ポインタの下の行の塗り、丸い角、入力ボックスの下端の線がなく、余白が従来（外周 8、間隔 4、入力ボックスの上下 6）と同じである。 `[ui.backdrop] type = "mica"` を足すと、一覧と状態の背景に、`modern` と同じ素材の上の薄い層（ライトは 50 %、ダークは 30 %）が付く（要件 16.7）。 選択した行は、不透明のままである（`classic` は、一覧の不透明度に合わせない）
16. M16（要件 16.12）: ダーク（設定 c など。 `theme = "dark"`）で、`%LOCALAPPDATA%\Furler\furler.log` に `ui.dark_colors_source` の行が出る。 `[name: os]` なら、`DarkMode_Explorer::TaskDialog` から取れている（背景は `#202020` で、固定値と区別できない）。 `[name: fixed]` なら、固定値で、取れていない。 どちらかを知らせる


## 記録

結果は、`tests/gui/verify_template.md` を複製して書く。 M1〜M16 は、合格、不合格、未実施を書く。
