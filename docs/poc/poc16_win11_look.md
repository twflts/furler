# PoC-16 Windows 11 の見た目（角丸、ダーク モード、背景の素材）

## 目的

Win32 のまま、DWM の属性で、Furler のウィンドウを Windows 11 の見た目に近づけられるかを確かめる。 対象は、角丸、ダーク モードのタイトル バー、背景の素材（Mica、Acrylic）である。 背景の素材を見せるには、クライアント領域を透かす必要があり、GDI の自前描画との組み合わせが分からない。 描画の方法ごとの見た目と、描画の時間を比べる。


## 検証する要件と未決事項

- 要件: `ui/9.1`（外観の設定）、`ui/9.5`（色）、`nfr/4.3`（100 ms 以内に表示）
- 未決事項:
    - 枠のないポップアップ（`WS_POPUP`、`WS_EX_TOOLWINDOW`）で、`DWMWA_WINDOW_CORNER_PREFERENCE` の角丸が効くか（Learn は「ヒントで、保証しない」と書く）
    - 枠のないポップアップで、`DWMWA_SYSTEMBACKDROP_TYPE` の背景の素材が見えるか（Learn の Mica の記事は Windows App SDK を要ると書き、DWM の参照は 22621 以降で提供する。 2 つの記述が食い違う）
    - GDI の文字を、透かしたクライアント領域に描くと、どう見えるか。 テーマの描画（`DrawThemeTextEx` の `DTT_COMPOSITED`）で、正しく描けるか
    - 入力欄（`EDIT`）が、透かした領域でどう見えるか。 見えない場合に、対策（下記の入力欄の描き方）で見えるようになるか
    - ウィンドウが非アクティブのときに、背景の素材がどう見えるか
    - タイトル バーを表示したとき（製品と同じ `WS_CAPTION | WS_SYSMENU`）、modern の既定（角 `round`、入力欄の帯 `band`）と背景の素材で、タイトル、閉じるボタン、入力ボックス、候補が正しく表示されるか


## 比べる組み合わせ

| 項目          | 値                                                                                     |
|---------------|----------------------------------------------------------------------------------------|
| 角            | `default`、`round`、`roundsmall`、`donotround`（`DWMWA_WINDOW_CORNER_PREFERENCE`）     |
| テーマ        | `light`、`dark`（`DWMWA_USE_IMMERSIVE_DARK_MODE` と、描画の配色）                      |
| 背景の素材    | `none`、`mica`、`acrylic`、`tabbed`（`DWMWA_SYSTEMBACKDROP_TYPE`）                     |
| 描画の方法    | `opaque`、`glass_gdi`、`glass_theme`（下記）                                           |
| タイトル バー | `popup`（製品の既定。 `WS_POPUP`）、`caption`（`[ui.window] title_bar = true` に相当） |
| 入力欄        | `plain`、`buffered`、`band`（下記。 透かす描画の方法でだけ効く）                       |

描画の方法:

- `opaque`: 製品と同じ。 クライアント領域を、背景の色で塗り、GDI で文字を描く。 背景の素材は、クライアント領域では見えない見込み
- `glass_gdi`: `DwmExtendFrameIntoClientArea`（すべての辺を -1）で、フレームをクライアント領域の全体に広げ、黒で塗り、GDI で文字を描く。 GDI はアルファを書かないため、文字が透ける見込み
- `glass_theme`: `glass_gdi` と同じく広げ、`BeginBufferedPaint` の中で、`DrawThemeTextEx`（`DTT_COMPOSITED`）で文字を描く。 選択の行は、`BufferedPaintSetAlpha` で不透明の面にする

入力欄の描き方:

- `plain`: 対策なし。 EDIT の既定の描画
- `buffered`: EDIT をサブクラス化し、`WM_PAINT` を横取りする。 `BeginBufferedPaint` のバッファーに、`WM_PRINTCLIENT` で EDIT 自身に描かせ、`BufferedPaintSetAlpha` で全体を不透明にする。 EDIT は、入力のたびに `WM_PAINT` を経ずに直接描くため、入力・カーソルの移動・IME の変換の後に、描き直しを求める
- `band`: 入力欄を含む上の帯を、透かす領域から外す。 `DwmExtendFrameIntoClientArea` で、下の辺からだけ、帯の下までを広げる。 帯は、背景の色で塗る


## 対象と前提

- ツール: `poc-win11look.exe`（`poc/crates/poc-win/src/win11look.rs`）
- ウィンドウ: 製品と同じ形（`WS_POPUP | WS_CLIPCHILDREN`、`WS_EX_TOOLWINDOW`。 レイヤード ウィンドウにしない）。 入力欄（`EDIT`）、候補 8 行（名前とパス。 2 行目を選択の行にする）、状態の行
- DPI: Per-Monitor v2 で動く
- OS: Windows 11 22621 以降（背景の素材の対応の下限）。 22000 では、背景の素材の指定が失敗する見込み


## 手順

1. PoC をビルドする: `powershell -ExecutionPolicy Bypass -File build\poc_run.ps1 -SkipTests`
2. 壁紙を、色や模様のはっきりした画像にする（背景の素材が、壁紙の色を拾うため）。 Furler を終了する
3. プロジェクトのルートで、自動の撮影を実行する。 表示倍率 100 % と 150 %、Windows のテーマのライトとダークで、出力先を分ける

    ```
    dist\bin\poc\poc-win11look.exe --auto
    ```

    - 出力先は、表示倍率と Windows のテーマ（アプリ）から、自動で `dist\verify\poc\poc16_<倍率>_<light|dark>` になる。 `--out DIR` で指定もできる
    - ウィンドウが、40 の組み合わせを順に切り替え、46 枚を撮る（約 40 秒）。 撮影の間は、マウスとキーボードを操作しない。 ウィンドウの上に、ほかのウィンドウを重ねない
    - 入力欄には、`note` の後に、`WM_CHAR` で `pad` を送る（キー入力と同じ経路で、入力した文字が見えるかを確かめる）
    - 背景の素材があり、`glass_theme` で入力欄が `plain` の 6 つの組み合わせは、画面の右下の隅に置いた小さいウィンドウを前面にして、非アクティブの見え方も撮る（ファイル名の末尾が `_inactive`）。 撮影の時点で前面にあるウィンドウを、`shots.csv` の `foreground` 列（`self`、`decoy`、`other`、`none`）に記録する。 非アクティブの撮影で `decoy` でなければ、切り替えが効いていない
4. 手動の確認: 引数なしで実行し、キーで切り替えて、見え方を確かめる。 気になった組み合わせを、`Win+Shift+S` で撮る

| キー | 動作                            |
|------|---------------------------------|
| F1   | 角を切り替える                  |
| F2   | テーマを切り替える              |
| F3   | 背景の素材を切り替える          |
| F4   | 描画の方法を切り替える          |
| F5   | タイトル バーの有無を切り替える |
| F6   | 入力欄の描き方を切り替える      |
| Esc  | 終了する                        |

5. 「実行した」と Claude に知らせる。 Claude は、`summary.txt`、`shots.csv`、BMP を読み、比較をまとめる


## 測定項目

- 見た目（撮影の BMP。 ウィンドウの周り 16 画素を含めて撮る）: 角の丸み、背景の素材の見え方、文字の読みやすさ、文字の縁、入力欄の見え方、選択の行の見え方
- 属性の指定の結果（`shots.csv`）: 各組み合わせの `DwmSetWindowAttribute` と `DwmExtendFrameIntoClientArea` の HRESULT
- 描画の時間（`shots.csv`）: 描画の方法ごとの `WM_PAINT` の時間（マイクロ秒。 中央値）
- 環境（`summary.txt`）: OS のビルド番号、DPI、Windows のテーマ（アプリのライトとダーク）、透明効果の設定

撮影は、画面の 1 部分を `BitBlt` で写す。 DWM が合成した後の画面を写す想定であり、背景の素材が写らない場合は、手動の確認で見え方を確かめる。


## 判定の基準（案）

- 角丸: `round` で、枠のないポップアップの角が丸くなれば、製品に、角の設定を加える
- 背景の素材:
    - `glass_theme` で、背景の素材が見え、文字と選択の行が読みやすければ、製品に、背景の素材の設定を加える。 描画は、テーマの描画に変える
    - `opaque` 以外で読みやすくならなければ、背景の素材は採らない。 角丸とダーク モードだけを採る
- 入力欄: `buffered` か `band` で、ライトのテーマでも、入力した文字（`notepad`）とカーソルが見えること。 手動の確認で、日本語の入力（IME の変換中の文字）と、文字の選択が見えること
- 非アクティブ: 背景の素材が単色に変わっても、文字が読めること
- タイトル バー: 背景の素材が `none`、`mica`、`acrylic` のそれぞれで、ライトとダークのテーマで、タイトルの文字と閉じるボタンが読めること。 タイトル バーと入力ボックスの間に、透けた隙間や黒い帯が出ないこと。 中身の寸法が、タイトル バーのないときと同じであること。 手動の確認で、閉じるボタンにマウスを重ねたときの色の変化と、タイトル バーのドラッグでの移動ができること
- 描画の時間: `glass_theme` の `WM_PAINT` が 2 ミリ秒以下（10 行）。 超える場合は、表示の要件（`nfr/4.3`）への影響を確かめる


## 結果の反映先

- `docs/specs/ui/requirements.md` と `design.md`（外観の設定の要件 9 の節に、角と背景の素材を加える案）
