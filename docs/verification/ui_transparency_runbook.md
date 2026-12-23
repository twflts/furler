# ウィンドウの透過の実機の確認手順

Windows 実機で、ウィンドウの透過（`[ui.backdrop] type = "transparent"`、`"layered"`）を確かめる手順である。 対象は、仕様 `ui` の要件 17 とタスク 15.12、15.13、および `classic` と素材（`mica`）、`layered` の組み合わせである。 利用者が実行し、結果を `dist/verify/` に記録する。 根拠の比較（PoC-20）は `docs/poc/poc20_window_transparency.md` にある。


## 前提

- ビルド: `dist\bin\furler.exe` が、要件 17 の実装（タスク 15.11、15.12）を含むこと
- 設定の切り替え: `tests\gui\configs\config_transparency_<記号>.toml` を `%APPDATA%\Furler\config.toml` に複製し、ウィンドウで F5 を押して反映する
- Windows の設定は、このスクリプトが変えない


## 設定

| 記号 | 内容                                                                    |
|------|-------------------------------------------------------------------------|
| a    | `modern`、ライト、`transparent`、背景の不透明度 0 %                     |
| b    | `modern`、ライト、`transparent`、50 %                                   |
| d    | `modern`、ライト、`transparent`、指定なし（層の既定 50 %）              |
| f    | `classic`、ライト、`transparent`、指定なし（`classic` も層の既定 50 %） |
| c    | `modern`、ライト、`layered`、`window_opacity = 50`                      |
| e    | `modern`、ライト、指定なし（`layered` から戻す）                        |
| g    | `classic`、ライト、指定なし（スクロールバーの基準の撮影）               |
| h    | `classic`、ライト、`mica`、指定なし（層の既定 50 %）                    |
| i    | `classic`、ライト、`mica`、背景の不透明度 0 %                           |
| j    | `classic`、ライト、`layered`、`window_opacity = 50`                     |
| k    | `classic`、ダーク、`mica`                                               |


## 自動の撮影と判定

`tests\gui\verify_ui_transparency.ps1` が、赤、緑、青の縞の補助のウィンドウ（枠なし）を、Furler のウィンドウの内側に、背後に重ねて置き、設定の差し替え、F5 の再読み込み、撮影、色の判定、クリックの確認を、自動で行う。 Windows の設定は変えない。

1. 通知領域のアイコンから Furler を終了する
2. プロジェクトのルートで、次を実行する。 実行中（約 2 分）は、マウスとキーボードに触れない

    ```
    powershell -ExecutionPolicy Bypass -File tests\gui\verify_ui_transparency.ps1
    ```

3. 判定する

    ```
    python3 scripts\check_gui_evidence.py dist\verify\ui_transparency\<日時>
    ```

判定する項目（`checks.csv`）:

| ID                | 内容                                                                       |
|-------------------|----------------------------------------------------------------------------|
| TR-A-SEE          | a: 不透明度 0 % で、縞の 3 色が、そのまま見える                            |
| TR-A-CLICK        | a: 透けた部分のクリックを、Furler が受け、後ろの補助のウィンドウは受けない |
| TR-A-HALF         | b: 縞の 3 色が、背景と 50 % で混ざって見える                               |
| TR-A-TEXT         | b: 文字が不透明である（黒に近い画素が多い）                                |
| TR-A-DEFAULT      | d: 指定なしで、層の既定 50 % になる（`modern`）                            |
| TR-A-CLASSIC      | f: `classic` でも、層の既定 50 % になる                                    |
| TR-B-SEE          | c: `layered` で、縞の 3 色が、背景と 50 % で混ざって見える                 |
| TR-B-TEXT         | c: `layered` で、文字も薄い（黒に近い画素がほぼない）                      |
| TR-R-NONE         | e: `layered` から戻したとき、縞の色が見えない                              |
| TR-LOG            | 透過の指定が失敗していない（`ui.backdrop_unsupported` が 0 件）            |
| TR-LOOK           | 見て判断する項目（下の手作業）。 MANUAL                                    |
| TR-C-BAR-REF      | g: スクロールバーが出る                                                    |
| TR-C-BAR-HOLE     | g: スクロールバーの範囲に、描き残し（背後の縞が写る画素）がない            |
| TR-C-MICA-OPAQUE  | h: 後ろの縞が透けない                                                      |
| TR-C-MICA-TEXT    | h: 文字が不透明である                                                      |
| TR-C-MICA-SELECT  | h: 選択した行が、不透明の選択の色である                                    |
| TR-C-MICA-BAR     | h: スクロールバーが、素材なし（g）と同じに見える                           |
| TR-C-MICA-SEEN    | i: 背景に素材が見える（背景の色の画素が、g の 50 % 未満）                  |
| TR-C-MICA-TEXT0   | i: 素材だけの背景でも、文字が不透明である                                  |
| TR-C-LAYERED-SEE  | j: 縞の 3 色が、背景と 50 % で混ざって見える                               |
| TR-C-LAYERED-TEXT | j: 文字も薄い                                                              |
| TR-C-LAYERED-BAR  | j: スクロールバーが、同じ割合で透けて見える                                |
| TR-C-DARK-OPAQUE  | k: 後ろの縞が透けない                                                      |
| TR-C-DARK-BAR     | k: スクロールバーが、素材なし（g）と同じに見える                           |
| TR-C-LOG          | 描画の資源の失敗がない（`ui.resource_failed` が 0 件）                     |
| TR-C-LOOK         | `classic` の見た目（下の手作業の 8）。 MANUAL                              |

期待する色は、`mix(縞の色, COLOR_WINDOW, 50)`（各成分 ±4）である。 `classic` のライトの背景も `COLOR_WINDOW` と仮定している。


## 手作業の項目

撮影（`dist\verify\ui_transparency\<日時>\*.png`）を見て、次を確かめる。

1. 壁紙の上での読みやすさ（`modern` の層の既定。 ライト 50 %、ダーク 30 %）。 壁紙の模様が強い場合に、文字が読めるか。 読めない場合は、`background_opacity` を上げて確かめる
2. `transparent` で、角の指定（`corner = "round"`、`"square"`）と、ダーク（`theme = "dark"`）が反映される
3. `transparent` と `layered` で、タイトルバー（`title_bar = true`）を表示し、表示を切り替えても、透過が保たれる
4. `layered` の入力欄の文字、変換中の文字、IME の候補の一覧が見える（文字は薄い）
5. `layered` と `transparent` を、F5 で行き来しても、表示が崩れない。 `none` に戻したとき、不透明になる
6. 透けた部分をクリックしても、後ろのウィンドウが前面に来ない
7. Windows の設定の「透明効果」をオフにしても、同じ見え方である（PoC-20 では、同じだった）
8. `classic` の撮影（`*_g.png`〜`*_k.png`）で、枠の線、入力欄、状態の行、選択した行、スクロールバーに、欠けや透け残りがない。 ダーク（k）では、OS のスクロールバーが明るい色のままになるため、許容できるかを判断する
