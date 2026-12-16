# Windows 11 のデザイン ガイドと Furler の外観の照合

作成日: 2026-12-11 01:04 JST / 最終更新日: 2026-12-11 01:24 JST / 依頼: `backdrop = "mica"` など Windows 11 のスタイルにした場合に、UI がデザイン ガイドに合致するか、改善できる箇所があるかの確認 / 経過: 作業用の記録（リポジトリに含めない）の `log.md`


## 結論

- 書体、角（ウィンドウ）、Mica の透過の扱い、ハイ コントラスト、ダーク モードは、ガイドに合致する。 `modern` の既定は、Mica を使わない（`backdrop = "none"`）
- ガイドから見て、改善の候補は 9 件ある。 根拠が強いのは、次の 3 件である: 薄い文字の対比（4.5:1 を下回る）、素材の選び方（Furler は、一時的に表示するポップアップで、ガイドは Acrylic を勧める）、間隔の 4 epx の単位
- ガイドに値の記述がない項目（行の高さ、ホバー、選択の色、Mica の代替）は、WinUI のソースの値を参考にするしかない。 ソースは、ガイドではなく、実装である
- ランチャや、一覧付きの入力のデザインを定めた記述は、取得した範囲にない
- 実機の見た目（Mica の上の文字、影、枠）は、未確認である。 判断は、V2 の撮影の後にする


## 背景・調査依頼

- 知りたいこと: Furler の `modern` と、`backdrop` に Mica などを指定した外観が、Windows 11 のデザイン ガイドに合うか。 改善できる箇所
- 範囲: Microsoft Learn のデザイン ガイド（取得できた 11 ページと、前回までの 14 ページ）、WinUI のソース（保存済みの 3 ファイル）、Furler のソースと要件。 Windows 実機の撮影と、実装は、していない
- 引用の保存先: 作業用の記録（リポジトリに含めない）の `guidelines3/`（56 件。 照合の道具で全件一致）。 前回までの取得は、同じディレクトリの `guidelines2/`（63 件）、`microsoft_learn/`、`winui_source/`


## 確認できたこと

### 合致している項目

| 項目                | ガイド                                                                                                             | Furler                                                                                                             |
|---------------------|--------------------------------------------------------------------------------------------------------------------|--------------------------------------------------------------------------------------------------------------------|
| 書体                | 既定は Segoe UI Variable（T5）。 最小は 14px Semibold か 12px Regular（T3）。 日本語は Yu Gothic UI（T9）          | `modern` は Segoe UI Variable Text と Yu Gothic UI。 入力と一覧は 10.5 pt（96 DPI で 14 px）、状態は 9 pt（12 px） |
| ウィンドウの角      | トップ レベルは 8px（G2）。 Win32 は DWM の API で選ぶ（G7）                                                       | `modern` の既定は `round`（DWM に求める）                                                                          |
| Mica の透過         | "Do set the background to transparent for all layers where you want to see Mica so the Mica shows through."（Q2d） | 背景の素材を使う間、一覧と状態の背景の不透明度の既定は 0 %                                                         |
| ハイ コントラスト   | 通常の背景を、Mica の代わりに表示する（Q3d）                                                                       | 素材を表示しない（要件 13.10）                                                                                     |
| ダークとライト      | Mica はモードに追従する（M4）。 タイトル バーは、モードで切り替える（B3）                                          | ダークのとき、Windows にダーク モードを求める（要件 13.11）                                                        |
| Mica の非アクティブ | 非アクティブでは、単色の代替になる（Q3f）                                                                          | OS が行う。 `close_on_blur` の既定は `false`（隠さない）ため、非アクティブでも表示は残る                           |


### 改善の候補

各候補に、根拠の強さを付ける。 強: ガイドの原文に基づく。 中: ガイドに方針があり、値は WinUI のソースによる。 弱: ガイドに記述がなく、実装の慣習による。

1. 薄い文字の対比（強）: 通常の文字は 4.5:1 以上（Q4a）。 `modern` のライトの `dim`（`#707070`）は、背景 `#F3F3F3` に対して 4.46 で、わずかに下回る（計算）。 選択した行では、文字は、すべて選択の文字の色で描くため（`effective_color`）、`dim` と `mark` は、選択した行の上に載らない（当初の計算の 3.77、3.02、4.32、4.18 は、該当しない）。 WinUI の `TextFillColorSecondary` は、ライトで 6.03、ダークで 10.15 である（計算）。 `#6B6B6B` なら、背景に対して 4.80、`#CCE4F7` に対して 4.06 である。 対応の案: ライトの `dim` を `#6B6B6B` にする（実装済み。 要件 `ui/16.1`）
2. 素材の選び方（強）: "Mica is an opaque, dynamic material that incorporates theme and desktop wallpaper to paint the background of long-lived windows such as apps and settings."（q3a）。 "Acrylic is used only for transient, light-dismiss surfaces such as flyouts and context menus."（M2）。 Furler は、呼び出して使い、閉じるポップアップである。 ガイドの用途に近い素材は、Acrylic である。 Furler の設定は、どちらも選べる。 設定の例と README に、用途の違いを書く案がある。 既定は変えない
3. アクセント色の文字と Acrylic（強）: "Don't place accent-colored text over acrylic surfaces."（q3h）。 `modern` は、入力ボックスのラベルと、一覧の強調に `accent` の文字を使う。 `backdrop = "acrylic"` で、一覧の背景が透明のとき、この組み合わせになる。 対応の案: 背景の素材が Acrylic のとき、領域の背景が透明な間は、`accent` を文字の色にしない
4. 間隔の単位（強）: "all dimensions, margins, and padding should be in increments of 4 epx"（S5）。 `modern` の既定は、外周の余白 10、領域の間隔 6、入力欄の上下の余白 7、状態の行間 6 で、4 の倍数でない。 8、4、1 は、4 の倍数または枠線である。 値の由来（PoC-16 の配色を土台にした案）は、調べていない。 変える場合は、見た目が変わるため、V2 の撮影を要する
5. 内容の層（中）: Mica の上の内容の層は、"LayerFillColorDefaultBrush, a low-opacity solid color"（q3b）である。 値はガイドになく、WinUI のソースにある（ライト `#80FFFFFF`、ダーク `#4C3A3A3A`）。 `modern` の既定は、一覧と状態を 0 %（素材だけ）にし、入力ボックスを 100 % にする。 文字が、壁紙の色合いを帯びた素材の上に直接載る。 対応の案: 素材を使う間の一覧と状態の既定を、層の色の低い不透明度にする。 見た目の確認は、V2 を要する
6. 選択した行（中）: WinUI は、背景に 2.4〜5.9 % の薄い塗りを使い、アクセント色の指標を左端に置く（取得済み）。 `modern` の既定は、固定色 `#CCE4F7`（ライト）と `#264F78`（ダーク）で、指標がない。 要件 15 で、同じ見た目を設定で作れるようにした（設計書の「Windows 11 の一覧に近い見た目」）。 対応の案: その設定を、`modern` の既定にする。 既定の見た目が変わるため、利用者の判断を要する
7. 内側の要素の角（中）: "In-page elements such as buttons and list backplates" は 4px（G3）。 TextBox と ListView も 4px（G5）。 Furler の選択した行と入力ボックスは、直角である。 対応の案: 4px の丸みで描く。 GDI の描画と、不透明度の合成（素材を透かす面）の変更を伴い、変更が大きい
8. ホバー（弱）: Furler の一覧は、マウスの移動に反応しない（`WM_MOUSEMOVE` を、入力欄だけが処理する）。 WinUI は、ホバーの行に薄い塗りを使う。 Learn のページに、ホバーの色の記述はない。 キーボード中心のランチャで、必要かは、利用者の判断である
9. 入力ボックスのフォーカス（弱）: WinUI の `TextBox` は、フォーカス時の枠の色と太さの別の定義を持つ（ソースにキーがある。 値は読んでいない）。 Furler の入力ボックスは、固定の 1 px の枠である。 入力ボックスは、常にフォーカスを持つため、効果は小さい


### 確認できなかった項目

- ウィンドウの影と 1 px の枠: ガイドは、Window の高さ 128 と、線の幅 1 を定める（L2）。 Furler の既定は、枠を自分で描かず（`border_width = 0`）、DWM に任せる。 `WS_POPUP` のウィンドウに、DWM が影と枠を描くかは、未確認である
- 行の高さ: WinUI の `ListViewItemMinHeight` は 40 である（ソース）。 Learn のページに、数値はない。 Furler の自動の高さの実寸は、測っていない
- 選択の指標の寸法: WinUI の角の半径は 1.5 である（ソース）。 幅と高さの既定は、取得したソースにない。 Furler の棒は、幅 3、行の 2/3 の高さ、直角である
- Mica Alt の用途と、Mica が使えない状況の代替の指針: 取得した「materials」のページにない
- 候補が 0 件のときの表示: AutoSuggestBox は、1 行の "No results" を表示する（A2）。 Furler は、0 件のときに "No matches" の状態を持つ（`listmodel.rs`）。 画面の表示は、未確認である
- 候補の一覧の最大の高さ、選択の見え方（AutoSuggestBox のページ）、ホバーの色: Learn に記述がない
- Windows 11 のスタート メニューの検索など、ランチャに近い画面の指針: 取得していない


## 不明点

- 候補 1〜9 のうち、実機の見た目で判断するもの（5、6、7）は、撮影が要る。 `backdrop = "mica"` と `"acrylic"` で、一覧の文字が読めるかは、未撮影である
- `dim` を `#6B6B6B` にした場合に、Mica の上で、実際に何 :1 になるかは、壁紙によって変わり、計算できない
- `modern` の既定の寸法（10、6、7）の由来


## 実装の状態

- 全 9 候補を、要件 `ui/16` として、`modern` の既定にした（実装済み。 タスク `ui` 15）。 候補 1 は、選択した行の `dim` と `mark` が該当しないことが分かり、ライトの `dim` の色だけを直した
- 実機の確認は、`tests/gui/verify_ui_wincolor.ps1` で行った（PASS 19、MANUAL 1）。 丸い角の縁、Mica と Acrylic の上の文字、ポインタの塗りの残りは、実機でだけ確かめられる


## 推奨・次のアクション

1. 候補 1（薄い文字の対比）と 2（README の素材の説明）は、見た目の変化が小さく、根拠が強い。 先に直す案とする
2. 候補 3、4、5、6 は、既定の見た目が変わる。 `probe_system_colors.ps1` の結果と、Mica と Acrylic の撮影（`backdrop = "mica"`、`"acrylic"` の 2 枚）の後に、まとめて設計する
3. 候補 7、8、9 は、価値が小さいか、変更が大きい。 利用者の要望があるときに、検討する


## 参考文献

前回までの原文は、作業用の記録（リポジトリに含めない）の `evidence/microsoft_learn/quotes.json`、`evidence/guidelines2/quotes.json`、`evidence/winui_source/quotes.json` にある。 今回の原文は、作業用の記録（リポジトリに含めない）の `evidence/guidelines3/quotes.json`（id は括弧内）にある。 URL の接頭辞は、`https://learn.microsoft.com/en-us/windows/apps/` である。

- Microsoft, "Geometry in Windows 11"（`design/signature-experiences/geometry`。 G2〜G7）
- Microsoft, "Layering and elevation in Windows apps"（`design/signature-experiences/layering`。 L1〜L5）
- Microsoft, "Materials in Windows 11"（`design/signature-experiences/materials`。 M1〜M4）
- Microsoft, "Typography in Windows"（`design/signature-experiences/typography`。 T3〜T9）
- Microsoft, "Alignment, margin, and padding"（`design/layout/alignment-margin-padding`。 S5、S6）、"Content design basics"（`design/basics/content-basics`。 S1〜S4）
- Microsoft, "Title bar design"（`design/basics/titlebar-design`。 B1〜B6）
- Microsoft, "Auto-suggest box"（`develop/ui/controls/auto-suggest-box`。 A1〜A6）
- Microsoft, "Mica material"（`design/style/mica`。 q3a〜q3d は `microsoft_learn`、Q2d、Q3c〜Q3f は `guidelines2`）、"Acrylic material"（`design/style/acrylic`。 q3h）
- Microsoft, "Accessible text requirements"（`design/accessibility/accessible-text-requirements`。 Q4a。 `guidelines2`）
- Microsoft, WinUI 3 のソース（`microsoft/microsoft-ui-xaml` の `controls/dev/CommonStyles/`。 `winui_source`）
