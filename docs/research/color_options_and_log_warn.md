# 色の設定の整合性と、ログの WARN の原因の調査

作成日: 2026-12-10 22:37 JST / 最終更新日: 2026-12-11 00:54 JST / 依頼: `tmp/current` の config.toml とログの WARN の原因の確認、リスト行の選択色を Windows の色に合わせる案、色の設定の整合性の確認 / 経過: 作業用の記録（リポジトリに含めない）の `log.md`


## 結論

- 現在の config.toml は、現行のコードで読むと診断が 0 件である。 設定ファイル側の誤りはない
- 直近の起動（2026-12-10 22:18 JST）で出る WARN は `scan.access_denied`（読めないフォルダー 3 件）だけである。 原因は、`paths` の `C:\Program Files\*.exe` が再帰して、標準ユーザで読めないフォルダーに入ることである。 利用者の環境と、設定の内容の組が原因である。 フォルダー名は、ログにも画面にも出ないため、3 件の特定は未了である
- 既定の設定ファイル（Start Menu のみ）は、設定の読み取りで WARN を出さない（試験で確認）。 走査の WARN は、既定の設定で実機の確認をしていない
- 選択行の色を Windows の色に合わせる設定は、現在ない。 `style = "modern"`（既定）の配色は固定値で、Windows のアクセントカラーも `COLOR_HIGHLIGHT` も使わない。 Windows の色を使うのは、`classic` のライトと、ハイ コントラストだけである
- Microsoft の既定（WinUI 3 のソース）は、選択行の背景に、アクセントを塗らない。 白（ダーク）または黒（ライト）の 2.4〜5.9 % の半透明を塗り、アクセントは左端の指標だけに使う。 文字の色は、変えない
- 色を薄める計算に、Microsoft の指針はない。 混ぜる計算は、WinUI の薄い塗り（半透明の合成）と同じ種類の演算である。 薄さの目安は、Microsoft の塗りの、背景との対比が 1.09〜1.18 である
- アクセントの取得元は、レジストリの `AccentPalette` にした（2 つのアクセントで、`UISettings` と一致）。 `DwmGetColorizationColor` は、一致しない近似値で、`COLOR_HIGHLIGHT` は、アクセントに連動しない


## 背景・調査依頼

- 知りたいこと: 現在の config.toml とログの WARN の原因（環境か設定か）。 既定の設定でも出る WARN の有無
- 知りたいこと: 選択行の色を、Windows のアクセントカラー、または文字の選択色に合わせられるか。 合わせる設定の整合性
- 範囲: ソースの読み取りと、現行コードでの設定の読み取り（Linux のコンテナ）。 Windows 実機での取得値の確認と、実装は、していない


## 確認できたこと

### 現在の config.toml

- `tmp/current/config.toml` は、2026-12-10 22:22 JST の更新である。 ログの最終の起動（22:18 JST）より後である
- コンテナで、現行の `furler-core` の `settings_from_load` に読ませた結果は、診断 0 件である。 `hook_keys = ["W-a"]` は `Win+A` のフック、`win_tap_guard = "swallow"` は `Swallow` として読まれた
- この読み取りは、存在の確認（`D:\app` など）を省いた。 パスの存在の WARN（`rules.paths_missing`）は、実機の起動でだけ確認できる


### ログの WARN の分類

検証用の設定は、`tests/gui/configs/` にある（例: `config_keys_d.toml` が `keys.*` の WARN を出す）。

| ID                                                                                                                                                         | 原因                                                                       | 判定                                          |
|------------------------------------------------------------------------------------------------------------------------------------------------------------|----------------------------------------------------------------------------|-----------------------------------------------|
| `scan.access_denied`（3 件）                                                                                                                               | `C:\Program Files\*.exe` の再帰が、読めないフォルダーに入る                | 環境と設定の組。 既定の設定では起きない見込み |
| `hotkey.register_failed`（Win+A、2026-11-21）                                                                                                              | Windows が Win+A を使う（エラー 1409）                                     | 環境。 現在の `hook_keys` で解消済み          |
| `hotkey.register_failed`（`C-W-i`、2026-12-03 から 2026-12-08 の 4 回）                                                                                    | `verify_keys.ps1` が、先に同じキーを登録して失敗させる試験（`KY-REGFAIL`） | 検証の意図どおり                              |
| `keys.*`、`config.invalid_value`、`rules.*`、`ui.height_raised`、`ui.opacity_ignored`、`ui.backdrop_hidden`、`ui.ext_plain_restored`、`hotkey.hook_*` など | 検証用の不正な設定を読ませた試験                                           | 検証の意図どおり                              |
| `ui.resource_failed`（`OpenThemeData`、2026-12-08 13:55 JST の 1 回）                                                                                      | 不明                                                                       | 未特定。 以後の起動で再現していない           |

- `internal.panic` は、2026-12-03 12:22 UTC の 1 件が最後である。 2026-12-04 以降は 0 件である。 `launch.not_found`（ERROR）は 2026-12-08 まで、`launch.clipboard_failed`（ERROR）は 2026-12-03 に出ている。 原因は未特定である


### 走査の WARN の仕組み

- 読めなかったフォルダーの数は、インデックスごとの最新の走査の合計である。 数が変わったときだけ、警告を出す（`watch/skipped.rs`）
- 警告の文は、フォルダー名を含まない（`nfr/1.5`）。 どのフォルダーが読めないかを、利用者が知る手段がない
- 抑止の手段は、`index_exclude` に除外するパスを書くことと、`[ui] unreadable_warning = false`（ログだけにする）である。 どちらも既定の設定ファイルに説明がある


### 色の設定の一覧

| 設定                 | 指定できる色の項目                                                                                                            |
|----------------------|-------------------------------------------------------------------------------------------------------------------------------|
| `[ui.colors]`        | `background`、`foreground`、`selected_background`、`selected_foreground`、`dim`、`accent`、`mark`、`border`                   |
| `[ui.input.colors]`  | `background`、`foreground`、`border`、`label`、`caret`                                                                        |
| `[ui.list.colors]`   | `[ui.colors]` と同じ（`border` を除く）                                                                                       |
| `[ui.status.colors]` | `background`、`foreground`、`dim`、`accent`、`mark`。 `selected_*` は、状態の行に選択がないため、読まない（未知のキーの警告） |
| 文字の装飾の `color` | `dim`、`accent`、`#RRGGBB`（規則の解除は `default`）                                                                          |
| 不透明度             | `background_opacity`、`margin_opacity`、`selected_background_opacity`（0 から 100）                                           |
| `[ui]`               | `style`（`modern`、`classic`）、`theme`（`system`、`light`、`dark`）                                                          |

- 色の書式は `#RRGGBB` だけである。 `#RGB`、色の名前、Windows の色を指す指定はない
- 継承の順は、領域、全体の `[ui.colors]`、スタイルとテーマ、システムの色である


### 配色の決まり方

| 条件                  | 配色の出どころ                                                                           |
|-----------------------|------------------------------------------------------------------------------------------|
| ハイ コントラスト     | `GetSysColor` の値だけ（利用者の指定を無視）                                             |
| `modern` のライト     | 固定値（背景 `#F3F3F3`、選択 `#CCE4F7`、アクセント `#005FB8`）                           |
| `modern` のダーク     | 固定値（背景 `#202020`、選択 `#264F78`、アクセント `#60CDFF`）                           |
| `classic` で `light`  | `GetSysColor`（`COLOR_WINDOW`、`COLOR_HIGHLIGHT` など）。 アクセントも `COLOR_HIGHLIGHT` |
| `classic` で `dark`   | 組み込みのダーク                                                                         |
| `classic` で `system` | OS のアプリのテーマ（`AppsUseLightTheme`）に従い、上の 2 行のどちらか                    |

- 実行の既定は `modern` である。 現在の config.toml は、`style` と `theme` を書いていないため、`modern` で、OS のアプリのテーマに従う。 選択行の色は、固定値である
- ソースの根拠: `ui/theme.rs` の `resolve_palette`、`ui/style.rs` の `style_palette`


### 整合性の所見

- `modern` の説明は "close to the Windows 11 look" だが、配色は固定値で、Windows の個人設定のアクセントに連動しない。 Windows の色を選べる設定が、`classic` の選択に隠れている
- Furler の `accent` は、入力ボックスのラベルと強調の色である。 Windows の「アクセントカラー」と名前が同じで、別の概念である。 Windows のアクセントを取り込む指定を作るときは、別の名前にする必要がある
- 状態の行の `selected_*` は、読まれて使われなかった（診断も出なかった）。 2026-12-11 に、読まずに未知のキーとして警告する形へ直した（`settings.rs` の `ColorKeys`）。 既定の設定ファイルの説明と一致する


### 実機の色の記録（`probe_system_colors.ps1`）

記録は、`dist/verify/colors/` の 6 件である。 Windows 11 のビルド 26300（26H2）、Windows PowerShell 5.1 で取得した。 1 回目の 3 件（22:58。 アクセント `#4A5459`）は、内容が同一だった。 2 回目の 3 件（23:06〜23:07。 アクセントを `#E81123` の赤に変更した後。 すべて `b_accent_changed` の名前）は、`DWM\ColorPrevalence` だけが、1、0、1 と変わった。

| 取得元                                 | アクセント `#4A5459` の状態 | アクセント `#E81123` の状態 | 判定                                  |
|----------------------------------------|-----------------------------|-----------------------------|---------------------------------------|
| `UISettings` の `Accent`               | `#4A5459`                   | `#E81123`                   | 基準                                  |
| `AccentPalette[3]`（レジストリ）       | `#4A5459`                   | `#E81123`                   | 一致。 派生色も `UISettings` と一致   |
| `DwmGetColorizationColor`              | `#444D52`（`0xE3444D52`）   | `#D41020`（`0xE3D41020`）   | 追従するが、一致しない。 近似の混合色 |
| `COLOR_HIGHLIGHT`                      | `#0078D4`                   | `#0078D4`                   | 連動しない                            |
| `DWM\AccentColor`、`ColorizationColor` | 存在しない                  | 存在しない                  | 使えない                              |

- `AccentPalette` の並びは、2 つの状態で、`UISettings` と一致した: `[3]` が `Accent`、`[2]`〜`[0]` が `AccentLight1`〜`3`、`[4]`〜`[6]` が `AccentDark1`〜`3`。 `[7]` の意味は不明で、値が変わる（`#00B7C3`、`#69797E`）
- `DwmGetColorizationColor` は、`DWM\ColorPrevalence`（タイトル バーのアクセント）の切り替えで、値が変わらなかった
- 環境の設定: `AppsUseLightTheme` が 1、`Personalize\ColorPrevalence` が 0、`EnableTransparency` が 1。 ダーク モードの記録は、ない
- アクセントの変更の通知（`WM_SETTINGCHANGE` など）は、この記録では、確かめていない


### Microsoft の指針

原文は、作業用の記録（リポジトリに含めない）の `evidence/microsoft_learn/quotes.json`（37 件。 `verify_quotes.py` で全件一致）にある。 URL は、参考文献に示す。

- 選択した行の背景の色を定める規範は、取得した文書にない。 `ListView` の既定の説明は、ホバーが薄い灰色、選択が薄い青である [^4]
- 選択の指標（左端の縦線）の記述は、取得した文書にない。 WinUI のソースにある（次節）
- アクセントの派生色（Light1〜3、Dark1〜3）は、シェルが生成し、アプリは `UISettings.GetColorValue` で使える。 "Accent color values are generated automatically and optimized for contrast in both light and dark modes." [^5]
- アクセントの変種を背景に使うとき、色つきの文字には、元のアクセントの変種を使う。 "If you apply variations of the accent color to the background, you should use a variation of the original accent color to optimize the contrast of colored text on a colored background." [^6]
- Mica の上の内容層は、低不透明度の単色を背景にする。 "The content layer should pick up the material behind it, Mica, using the LayerFillColorDefaultBrush, a low-opacity solid color, as its background." [^7]
- Acrylic の上に、アクセント色の文字を置くことは、勧めない [^8]
- コントラストは、通常の文字が 4.5:1、大きい文字が 3:1 である。 [^9] UI の部品の 3:1 は、ウィジェット向けの文書に、WCAG の引用としてだけ出る
- アクセントを背景に混ぜて薄める設計への、肯定と否定の記述は、ない。 派生色を自前で計算してはならない、との記述も、ない


### WinUI 3 の既定の値

原文は、作業用の記録（リポジトリに含めない）の `evidence/winui_source/quotes.json`（71 件。 全件一致）にある。 取得元は `microsoft/microsoft-ui-xaml` の `controls/dev/CommonStyles/`（辞書名: Default がダーク、Light がライト）である。 [^10]

| 項目                                                   | ライト                   | ダーク                    |
|--------------------------------------------------------|--------------------------|---------------------------|
| `SubtleFillColorSecondary`（選択、ホバーの背景）       | `#09000000`（黒、3.5 %） | `#0FFFFFFF`（白、5.9 %）  |
| `SubtleFillColorTertiary`（選択かつホバー、押下）      | `#06000000`（黒、2.4 %） | `#0AFFFFFF`（白、3.9 %）  |
| `AccentFillColorDefault`（塗りのアクセント）           | `SystemAccentColorDark1` | `SystemAccentColorLight2` |
| `TextOnAccentFillColorPrimary`（アクセントの上の文字） | `#FFFFFF`                | `#000000`                 |
| 文字の選択の背景（`TextBox`）                          | `SystemAccentColor`      | `SystemAccentColor`       |
| 文字の選択の文字                                       | `#FFFFFF`                | `#FFFFFF`                 |

- `ListViewItem` の選択の背景は、`SubtleFillColorSecondary`、選択かつホバーは `SubtleFillColorTertiary` である。 文字の色は、通常と同じ `TextFillColorPrimary` である。 選択の指標（`SelectionIndicator`）の色が、`AccentFillColorDefault` である
- ハイ コントラストでは、選択の背景が `SystemColorHighlightColor`、文字が `SystemColorHighlightTextColor` である
- 上の薄い塗りを、`#F3F3F3`（ライト）と `#202020`（ダーク）に合成すると、背景との対比は、1.09 と 1.18 である（計算）。 Furler の現在の `modern` の選択の色は、1.18（ライト）と 1.92（ダーク）である（計算）


### 混ぜる割合と対比（計算）

アクセント `#4A5459`（この環境の値）を、`#F3F3F3`（ライト）、`#202020`（ダーク）に、割合 p で混ぜた色の、背景との対比と、通常の文字との対比である。

| テーマ | 混ぜる色                                      | 10 %        | 20 %        | 35 %       | 50 %       | 100 %      |
|--------|-----------------------------------------------|-------------|-------------|------------|------------|------------|
| ライト | `Accent`（背景との対比 / 文字との対比）       | 1.16 / 13.5 | 1.35 / 11.6 | 1.74 / 9.0 | 2.27 / 6.9 | 7.00 / 2.2 |
| ダーク | `AccentLight2`（背景との対比 / 文字との対比） | 1.20 / 11.7 | 1.46 / 9.6  | 2.02 / 7.0 | 2.78 / 5.1 | 6.90 / 2.0 |

- 100 % では、通常の文字との対比が 2.2 と 2.0 で、4.5 未満になる。 文字の色を変える必要がある
- 20 % 前後が、Microsoft の薄い塗りと、Furler の現在の配色に近い。 35 % は、それより目立つ


### Windows の色の取得の仕様

原文は、Microsoft Learn のページを、サブエージェントが読んだ報告である（生の本文との照合は、していない）。

- `COLOR_HIGHLIGHT` は、"Item(s) selected in a control. The associated foreground color is COLOR_HIGHLIGHTTEXT." である。 ページに、個人用設定のアクセントカラーに連動する記述はない [^1]
- `DwmGetColorizationColor` は、`HRESULT DwmGetColorizationColor([out] DWORD *pcrColorization, [out] BOOL *pfOpaqueBlend);` である。 "The color format of the value is 0xAARRGGBB." で、`COLORREF`（`0x00BBGGRR`）と並びが異なる。 Windows Vista 以降（デスクトップアプリ）である。 変更は `WM_DWMCOLORIZATIONCOLORCHANGED` で受け取れる [^2]
- `UISettings.GetColorValue` のページに、`Accent` の取得の記述はなく、デスクトップアプリから使えるかの記述もない [^3]


### 実装の案

| 部分               | 内容                                                                                                       | 検証       |
|--------------------|------------------------------------------------------------------------------------------------------------|------------|
| 混色と文字色の選択 | アクセントを背景に混ぜる比率（彩度と濃度を落とす）と、前景を白と黒から選ぶ計算を、純粋な関数にする         | V1         |
| アクセントの取得   | レジストリ `AccentPalette` を読む（`UISettings` と一致。 Win32 だけで読める）                              | V2         |
| 変更の追従         | 既存の `WM_SETTINGCHANGE`（`ImmersiveColorSet`）の経路で、配色を再計算する                                 | V2         |
| 設定の書式         | 色の項目に、Windows の色を指す指定を足す（例: `selected_background = "windows_accent"`、混色の比率の項目） | 設計の判断 |

- 現在の設定で近づける方法: `selected_background_opacity` を下げ、`selected_background` に固定のアクセント色を書くと、背景の素材（Mica）が透けて、色が薄まる。 Windows の設定には連動しない


### 設計の選択肢

| 案  | 内容                                                                                                               | 欠点                                            |
|-----|--------------------------------------------------------------------------------------------------------------------|-------------------------------------------------|
| A   | 既存の色の項目に、キーワードの値を足す（`"windows_accent"`、`"windows_highlight"`）。 混色は、比率の項目で指定する | 色の項目の型が、色とキーワードの 2 種類になる   |
| B   | `[ui]` に、選択行の色の出どころを選ぶ 1 項目を足す（`selection = "style"`、`"accent"`、`"highlight"`）             | 領域ごとの上書きと、`accent` への適用ができない |

- 推奨は A である。 理由: 既存の継承（領域、全体、スタイル）に載り、`selected_foreground` と `accent` にも同じ指定を使える


### 決め打ちの色

ソースの読み取りによる（Windows 実機では未確認）。 Win32 層（`furler-win`）の見た目の色は、`GetSysColor` の読み取りだけで、固定値はない。 `window.rs` の黒と白は、入力欄の半透明の描画の内部処理で、見た目の色ではない。

| 場所                                      | 固定値                                                                                                                   | OS の色を使うか |
|-------------------------------------------|--------------------------------------------------------------------------------------------------------------------------|-----------------|
| `style.rs` の `modern` のライト           | 背景 `#F3F3F3`、文字 `#1A1A1A`、選択 `#CCE4F7`、アクセント `#005FB8`、記号 `#C42B1C`、枠 `#D0D0D0`、入力の背景 `#FFFFFF` | 使わない        |
| `style.rs` の `modern` のダーク           | 背景 `#202020`、文字 `#EEEEEE`、選択 `#264F78`、アクセント `#60CDFF`、記号 `#FF99A4`、枠 `#3A3A3A`、入力の背景 `#2B2B2B` | 使わない        |
| `theme.rs` の `dark_palette`（`classic`） | 背景 `#202020`、文字 `#E0E0E0`、選択 `#264F78`、アクセント `#4FC1FF`、記号 `#FFB454`                                     | 使わない        |
| `theme.rs` の `system_palette`            | 背景、文字、選択、`dim` は `GetSysColor`。 記号だけ `#B45F06`                                                            | 記号以外は使う  |

- 既定（`modern`、`theme = "system"`）は、OS のアプリのテーマ（ライトかダーク）だけを見て、固定値を選ぶ。 アクセントにも、`GetSysColor` にも、追従しない
- `classic` のライトも、選択は `COLOR_HIGHLIGHT` で、この環境では `#0078D4` 固定である。 個人設定のアクセントに追従しない
- Windows が、ダークの配色を、公式の API で渡すかは、未確認である。 取得元の候補は、`UISettings` の `Background`、`Foreground`、uxtheme のダーク用のクラス（`DarkMode_Explorer` など）である。 実機の確認用に、`probe_system_colors.ps1` を拡張した
- WinUI の定義値（`SolidBackgroundFillColorBase`: ライト `#F3F3F3`、ダーク `#202020`。 `SystemFillColorCritical`: ライト `#C42B1C`、ダーク `#FF99A4`）は、`modern` の固定値と一致する。 Furler の `modern` は、WinUI の定義値を写した固定値である


### Mica と UI の指針が定める色

原文は、作業用の記録（リポジトリに含めない）の `evidence/guidelines2/quotes.json`（60 件。 `verify_quotes.py` で全件一致）にある。 URL の接頭辞は `https://learn.microsoft.com/en-us/windows/` である。

- ダークの判定: `UISettings.GetColorValue(UIColorType.Foreground)` が明るければ、ダークである。 "Dark mode is defined as a dark background with a contrasting light foreground." `apps/desktop/modernize/ui/apply-windows-themes`（Q1b）。 変更は `ColorValuesChanged` で検出できる
- ダークの配色: そのページは、"It does not cover specifics of how to repaint and render your app UI using a Dark mode color set." と書く（Q1f）。 ダークの配色を返す公式の API の記述は、取得したページにない
- `DWMWA_USE_IMMERSIVE_DARK_MODE`: 対象はウィンドウの枠だけである。 "all windows default to light mode regardless of the system setting"（Q1h。 `win32/api/dwmapi/ne-dwmapi-dwmwindowattribute`）
- Mica の上の層: "The content layer should pick up the material behind it, Mica, using the LayerFillColorDefaultBrush, a low-opacity solid color"（Q3c。 `apps/design/style/mica`）。 値の記述はない。 値は、WinUI のソースだけにある
- 固定値の扱い: Win32 のガイドは、"Prefer to derive the color from a theme or system color over hardwiring its value."（Q6a）、"Choose colors based on their purpose."（Q3k）と書く。 `win32/uxguide/vis-color` は、Windows 7 時代のガイドで、"has not been updated for newer versions of Windows" と注記があり、根拠としては弱い
- アクセントからの導出: "You can use the accent color palette for color theming in your app."（Q6e。 `apps/develop/ui/theming`）。 導出を否定する記述は、ない
- 文字の対比: 通常の文字は 4.5:1（Q4a。 `apps/design/accessibility/accessible-text-requirements`）。 3:1 は、デスクトップの色の指針のページにない
- 薄い文字、枠、警告の色: Learn と Fluent 2 に、値の記述はない。 警告は、赤が問題、黄が注意の意味づけだけである。 値は WinUI のソースにある（`TextFillColorSecondary`、`SurfaceStrokeColorDefault`、`SystemFillColorCritical`）
- ハイ コントラスト: `COLOR_WINDOW` と `COLOR_WINDOWTEXT`、`COLOR_GRAYTEXT`（無効な内容だけ）、`COLOR_HIGHLIGHT` と `COLOR_HIGHLIGHTTEXT`、`COLOR_BTNTEXT` と `COLOR_3DFACE`、`COLOR_HOTLIGHT`（リンク）の対応表がある。 組み合わせて使い、混ぜない。 "Do not use SystemColorGrayTextColor for secondary body text or hint text. Reserve it for disabled content."（Q5h。 `apps/design/accessibility/high-contrast-themes`）
- `GetSysColor` のページ: 値の表は、Windows 11 の Aquatic コントラスト テーマの値で、多くの項目に "Windows 10 or greater: This value is not supported."（Q1j、Q1k）の記述がある。 ライトとダークの切り替えへの追従の記述は、ない
- Win32 の Mica: Windows App SDK の `MicaController` を使う。 ライトとダークに自動で追従し、`FallbackColor`、`LuminosityOpacity`、`TintColor`、`TintOpacity` で上書きできる。 アプリが Mica の上に描く色の記述は、ない

- Windows 11 の設計原則（`apps/design/design-principles`。 最終更新 2025-12-18）: 色の方針は、"Windows 11 uses color to provide a calming foundation, subtly enhancing user interactions and emphasizing significant items only when necessary."（D1）である。 個人設定への追従は、"Windows 11 adapts seamlessly to the way I use my device."（D3）と、原則の 1 つに挙がる。 色の値、色の導出、ダークの配色の記述は、ない。 方針としての根拠（アクセントを控えめに使う、個人設定に合わせる）に使える

Microsoft の指針の結論は、次のとおりである。 既定の色の値を、アプリに定める文書はない。 値は WinUI のソースだけにある。 Win32 では、システムの色から導出する方針と、ダークの判定を `UISettings` で行う手順がある。 ダークの配色を取る API は、文書にない。


## 不明点

- 走査で読めない 3 つのフォルダーの名前（`C:\Program Files\WindowsApps` などが候補だが、未確認）
- 既定の設定ファイルでの、実機の走査の WARN の有無
- `ui.resource_failed`（`OpenThemeData`）の原因。 1 回だけで、再現していない
- `DwmGetColorizationColor` の値が、設定アプリの個人用設定のアクセントと一致するか。 `COLOR_HIGHLIGHT` が、通常のテーマで何を返すか。 実機で、読み取りだけの試験（Windows の設定を変えない）で確かめる必要がある
- アクセントの変更が、`WM_SETTINGCHANGE`、`WM_DWMCOLORIZATIONCOLORCHANGED` のどちらで届くか
- `AccentPalette` が、Windows の更新後も、同じ形式か（文書のない値）
- ダーク モードでの値と、アクセントの自動選択（壁紙から選ぶ設定）の記録
- `AccentPalette[7]` の意味
- WinUI の選択の指標（左端の縦線）の寸法と、Windows 11 のエクスプローラーの選択の見た目（取得していない）
- ComboBox の選択した文字の背景（ファイルを取得していない）


## 推奨・次のアクション

状態（2026-12-10 23:35 JST）:

- 読めなかったフォルダーのパスのログ: 実装した（要件 `watcher-scanner/4.5`）。 実機の確認は、色の実装の後に、まとめて行う（利用者の判断）
- 色の設計（要件 `ui/15`、12 件）: 承認され、実装した（タスク `ui` 14.1〜14.9）。 `furler-core` に `ui/wincolor.rs`、`theme.rs`、`settings.rs`、`layout.rs` の変更、`furler-win` に `AccentPalette` の取得、再計算、棒の描画を足した。 単体試験は 1,121 件が成功し、変異試験は、変更した 4 ファイルで 298 件中、検出 273、生存 0、無効 25 だった
- 実機の確認スクリプト `tests/gui/verify_ui_wincolor.ps1` と、手順書 `docs/verification/ui_windows_colors_runbook.md` を作った。 PowerShell は、このコンテナにないため、未実行である

次のアクション:

1. 利用者が、Release をビルドし、`verify_ui_wincolor.ps1` と手順書の手作業（M1〜M7）を実行する。 M4 の結果（どの通知でアクセントの変更が届くか）を知らせる
2. 利用者が、ログのパス（`scan.skipped_folder`）を確かめる
3. 状態の行の `selected_*`（読まれて使われない）の扱いを決める


## 参考文献

[^1]: Microsoft, "GetSysColor function (winuser.h)", Microsoft Learn, https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getsyscolor, アクセス日 2026-12-10（サブエージェントの報告）
[^2]: Microsoft, "DwmGetColorizationColor function (dwmapi.h)", Microsoft Learn, https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/nf-dwmapi-dwmgetcolorizationcolor, ページ更新日 2025-07-01, アクセス日 2026-12-10（サブエージェントの報告）
[^3]: Microsoft, "UISettings.GetColorValue(UIColorType) Method", Microsoft Learn, https://learn.microsoft.com/en-us/uwp/api/windows.ui.viewmanagement.uisettings.getcolorvalue, ページ更新日 2025-11-21, アクセス日 2026-12-10（サブエージェントの報告）
[^4]: Microsoft, "Item containers and templates", Microsoft Learn, https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/item-containers-templates, アクセス日 2026-12-10
[^5]: Microsoft, "Color in Windows", Microsoft Learn, https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/color, アクセス日 2026-12-10
[^6]: Microsoft, "Windows app theming", Microsoft Learn, https://learn.microsoft.com/en-us/windows/apps/develop/ui/theming, アクセス日 2026-12-10
[^7]: Microsoft, "Mica material", Microsoft Learn, https://learn.microsoft.com/en-us/windows/apps/design/style/mica, アクセス日 2026-12-10
[^8]: Microsoft, "Acrylic material", Microsoft Learn, https://learn.microsoft.com/en-us/windows/apps/design/style/acrylic, アクセス日 2026-12-10
[^9]: Microsoft, "Accessibility in Windows apps", Microsoft Learn, https://learn.microsoft.com/en-us/windows/apps/develop/accessibility, アクセス日 2026-12-10
[^10]: Microsoft, "microsoft-ui-xaml", GitHub, https://github.com/microsoft/microsoft-ui-xaml （`Common_themeresources_any.xaml`、`ListViewItem_themeresources.xaml`、`TextBox_themeresources.xaml`。 main ブランチ）, アクセス日 2026-12-10
