# WinUI 3 対応の調査

作成日: 2026-11-29 JST / 最終更新日: 2026-11-29 JST / 依頼: WinUI 3 の概要、対応の方法、現在の Furler を改修する場合の方法 / 経過: [log.md](log.md)


## 結論

- WinUI 3 は、Windows App SDK の一部の UI フレームワークで、公式の対応言語は C# と C++ である。 Rust からは、microsoft/windows-rs の `windows-reactor`（preview。 2026-05-28 に取り込み）で使える
- 現在の Furler の制約（単体の exe、2 MB 以下、DLL の探索先を `system32` に限る、MIT 互換の依存だけ、`x86_64-pc-windows-gnu` と Linux からのクロスビルド）と、WinUI 3 の配布の条件は、すべての組み合わせで両立しない。 どの配布の形態でも、exe 1 本の配布にならず、ランタイムは MIT 互換でない Microsoft のライセンスである
- 同一のバイナリで `[ui] base = "native" | "winui3"` を切り替える形は、技術的には作れる（推定）。 ただし、WinUI 3 を使わない利用者にも、ビルドの道具、DLL、ライセンスの条件が及ぶ
- Windows 11 の見た目に近づけるだけなら、Win32 のまま DWM の属性（角丸、ダーク モード、Mica の背景）で行える。 既存の制約を変えずに済む
- WinUI 3 を採用する場合は、同じワークスペースの別のバイナリ（別のプロダクト ライン）にし、`furler-core` と Win32 の UI 以外の部分を共有する形が、既存の製品への影響が最も小さい（推定）


## 背景・調査依頼

- 知りたいこと: WinUI 3 とは何か、対応の方法、現在の Furler を改修する場合の方法。 理想は、同一のバイナリで、設定 `[ui] base = "native"` と `"winui3"` を切り替える形。 現在のコードの大きな変更の危険を避けるため、別のプロダクト ラインも候補
- 前提（Furler の決定と要件）:
    - 決定記録 D4: Win32 API を直接使い、GUI フレームワークを使わない（実行ファイルの小ささを優先）
    - 決定記録 D7: OS 非依存の `furler-core` と、Win32 層の `furler-win` を分ける
    - 決定記録 D12: Windows 11 以降。 リリースは x86_64 だけ
    - 決定記録 D21: ターゲットは `x86_64-pc-windows-gnu`。 Linux のコンテナからクロスビルドする
    - `nfr` の要件 2.7: DLL の既定の探索先を `%windir%\system32` だけに限る
    - `nfr` の要件 4.1: 実行ファイルを 2 MB 以下にする
    - `nfr` の要件 4.3: 呼び出しキーから 100 ms 以内に、入力できる状態で表示する
    - `nfr` の要件 9.1: zip を展開したフォルダーから、インストールなしで起動する
    - プロジェクトの規則: 依存は MIT 互換のライセンス（MIT・Apache-2.0・BSD・ISC・Zlib・Unlicense）だけ
- 範囲: 一次情報（Microsoft Learn、公式の GitHub、crates.io の API）の文書の調査。 実機の試作と計測は行っていない


## 確認できたこと

引用は、取得した本文と `verify_quotes.py` で照合した（A: 60 件、B: 100 件、すべて一致）。 引用の一覧は [quotes_a.json](quotes_a.json) と [quotes_b.json](quotes_b.json) にある。 「推定」は、引用から導いた判断である。


### WinUI 3 と Windows App SDK

- WinUI 3 は、Windows App SDK の一部として配布される、Windows のアプリのための UI フレームワークである。 Windows 10 1809（build 17763）以降で動く。 [^1] [^2]
    - 原文: "The modern native UI (user interface) framework for Windows apps, supporting both .NET (C#) and C++ projects." [^1]
- 最新の安定版は 2.7.0（2026-11-17 公開）である。 2.0 系は Current（サービスの終了は 2027-04-29）、1.8 系は Maintenance である。 [^3]


### 配布の形態とライセンス

- 非パッケージ（MSIX にしない）の配布には、2 つの形態がある
    - framework-dependent: 利用者の PC に、Windows App Runtime の導入が要る。 アプリは、Bootstrapper API（`MddBootstrapInitialize` など）で、ランタイムを自分のプロセスに加える。 Bootstrapper は小さな DLL で、アプリと一緒に配る必要がある。 Visual C++ の再頒布可能パッケージも要る。 [^4] [^5]
        - 原文: "That library is a small DLL that you must distribute with your app; it's not part of the framework package itself" [^5]
    - self-contained: Windows App SDK の DLL 群を、exe の隣に置く。 公式は、framework-dependent より、読み込みが遅く、メモリを多く使うと書いている。 [^6] [^7]
        - 原文: "Slower to load, and uses more memory since code pages aren't shared with other apps." [^6]
- 大きさの目安（`windows-reactor` の作者の記述）: framework-dependent は約 2.67 MB、self-contained は約 55.8 MB。 [^8]
    - 原文: "This results in a larger footprint (~55.8MB), but has no other dependencies." [^8]
- ライセンス:
    - リポジトリ（microsoft/WindowsAppSDK、microsoft/microsoft-ui-xaml）は MIT である。 [^9]
    - ランタイム（NuGet の Microsoft.WindowsAppSDK 2.7.0）は Microsoft Software License Terms である。 同梱されるファイルの再頒布は許可される。 [^10]
    - 再頒布の条件には、利用者に Microsoft を保護する条項へ同意させることと、Microsoft の免責・補償が含まれる。 [^10]
        - 原文: "require distributors and external end users to agree to terms that protect it and Microsoft at least as much as this agreement; and ... indemnify, defend, and hold harmless Microsoft from any claims" [^10]


### Rust からの利用

- 公式の対応言語は C# と C++ である。 [^2]
- microsoft/windows-app-rs（Windows App SDK の Rust 向けの試作）は、2022-08-24 を最後にアーカイブされた。 [^11]
    - 原文: "the Windows App SDK in its current form is too heavily tied to .NET and Visual Studio to be practically usable with other languages and toolchains." [^11]
- windows-rs は、2022〜2024 年には、XAML を対応しないとしていた。 [^12]
    - 原文: "There are no plans to support UWP XAML or WinUI XAML at this time." [^12]
- 2026-05-28 に、windows-rs に `windows-reactor` が取り込まれた。 [^13] [^14] [^15]
    - preview である。 Rust のコードで UI を宣言的に組む（XAML のファイルを使わない）
    - 既定では、導入済みのランタイム（2.6.4）を使う
    - crates.io の最新版は 0.100.0（2026-09-03、MIT OR Apache-2.0）
    - 原文: "Reactor is a preview; public APIs may change." [^14]
- `windows-reactor` の self-contained の配布の準備（`windows-reactor-setup`）は、MSVC のリンカーか、対応した LLVM の GNU のリンカーを要する。 初回のビルドには、ネットワークと、Windows の `curl.exe` と `tar.exe` が要る。 exe だけを複製しても、self-contained にならない。 [^16]
    - 原文: "Use a supported Windows target with the MSVC linker or supported LLVM GNU linker." [^16]
    - 推定: Furler の現在のビルド（mingw-w64 の GNU のリンカー、Linux のコンテナ）は、この条件に当たらない
- `windows-reactor` は、`Application::Start` で、自分のメッセージ ループを持つ。 `IXamlMetadataProvider` の実装と、`XamlControlsResources` の追加を、内部で行う。 [^17]
- コミュニティのクレート: `winio-winui3`（MIT、alpha）、`naui-windows`（MIT OR Apache-2.0、2026-11-25 公開）がある。 `winui-rs` は 2023-11 から更新がない。 [^18]


### 常駐ランチャに影響する制約

- `windows-reactor` には、「作ったが表示していない」段階がない。 非表示にして再表示する `hide_window` は、提案中で未解決である（Issue #5401、open）。 [^19]
    - 原文: "I'd also like a `hide_window`, so a tray app can hide and reshow the same window instead of tearing it down" [^19]
- WinUI 3 のウィンドウは、表示してから最初の描画まで、約 130 ms の間、中が空の面になるという報告がある（Issue #10259、open。 実装者 1 台の測定）。 [^20]
    - 推定: `nfr` の要件 4.3（100 ms 以内に入力できる状態で表示）を満たせない恐れがある。 ウィンドウを作ったまま隠して再表示する方法が使えない間は、特に影響が大きい
- 公式の起動時間・メモリの絶対値はない。 WinUI のチームは、File Explorer の起動の WinUI の部分で、時間を 25 % 減らしたと報告している（2026-05-11）。 [^21]
- 低水準キーボード フックは、時間切れで、通知なしに外される。 フックを設置したスレッドは、メッセージ ループを持つ必要がある。 [^22]
    - Furler のフックは、専用のスレッドで設置している（`crates/furler-win/src/hook.rs` の 222 行）。 UI のスレッドの負荷の影響を受けない


### 既存の Win32 のウィンドウに WinUI 3 を載せる方法（XAML Islands）

- `DesktopWindowXamlSource` は、HWND に WinUI のコントロールを載せる API で、Win32 から使える。 [^23]
- 1.4 で正式な機能になった。 その時点では、検証は C++ のアプリだけである。 [^24]
    - 原文: "Currently XAML Islands are only tested for use in C++ apps." [^24]
- メッセージ ループには、`DispatcherQueue.RunEventLoop` を使うか、`ContentPreTranslateMessage` を `TranslateMessage` の前に呼ぶ。 UIElement を作る前に、`WindowsXamlManager.InitializeForCurrentThread` を呼ぶ。 [^23] [^25]
- `windows-reactor` は、メニューの内部で `DesktopWindowXamlSource` を使っている。 [^26]


### Win32 のまま Windows 11 の見た目に近づける方法

- `DwmSetWindowAttribute` で、次を指定できる。 [^27] [^28]
    - `DWMWA_USE_IMMERSIVE_DARK_MODE`（20。 Windows 11 build 22000 以降）
    - `DWMWA_WINDOW_CORNER_PREFERENCE`（33。 角丸。 22000 以降）
    - `DWMWA_SYSTEMBACKDROP_TYPE`（背景の素材。 22621 以降）。 値は、Mica（`DWMSBT_MAINWINDOW`）、Desktop Acrylic（`DWMSBT_TRANSIENTWINDOW`）、Mica Alt（`DWMSBT_TABBEDWINDOW`）
- ポップアップ（`WS_POPUP`）は、既定では角丸にならないが、属性で角丸を求められる。 この指定はヒントで、保証はない。 ピクセルごとのアルファを使うレイヤード ウィンドウと、ウィンドウ リージョンは、角丸にならない。 [^29]
- Learn の「Win32 のアプリに Mica を適用する」の記事は、Windows App SDK（`MicaController`）が要ると書いている。 一方で、DWM の参照は `DWMWA_SYSTEMBACKDROP_TYPE` を 22621 以降で提供している。 2 つの記述は食い違う。 [^27] [^30]
    - 原文: "To apply Mica to a Win32 app for Windows 11, you need to use the Windows App SDK." [^30]
- 日本語の UI の書体は Yu Gothic UI、英語は Segoe UI Variable である。 [^31]
- Rust のクレートの `window-vibrancy`（Apache-2.0 OR MIT）は、Windows 11 で Mica を適用する。 [^32]


### PoC-16 の結果（Win32 のまま Windows 11 の見た目に近づける方法）

計画は `docs/poc/poc16_win11_look.md`、記録は `dist/verify/poc/poc16_100_light/`（1 回目。 名前は 100 % だが、実際は 150 %。 BMP 30 枚）と、入力欄の対策と非アクティブの撮影を加えた後の `dist/verify/poc/poc16_{150_light,150_dark,100_light,100_dark}/`（各 BMP 40 枚）にある。 実行の環境は、Windows 11 26H2（build 26300.9974）、表示倍率 150 %（DPI 144）と 100 %（DPI 96）、Windows のテーマはライトとダーク、透明効果は有効である。 PoC のビルドは release である。


#### 角丸と属性の指定

- 属性の指定: 30 の組み合わせで、`DWMWA_WINDOW_CORNER_PREFERENCE`、`DWMWA_USE_IMMERSIVE_DARK_MODE`、`DWMWA_SYSTEMBACKDROP_TYPE`、`DwmExtendFrameIntoClientArea` の HRESULT は、すべて 0（成功）だった
- 角丸: 枠のないポップアップ（`WS_POPUP`、`WS_EX_TOOLWINDOW`）でも効いた。 `default` と `donotround` は角が直角、`round` は大きい丸みと薄い枠と影、`roundsmall` は小さい丸みになった
    - 角丸、その枠と影は、Windows のウィンドウ マネージャー（DWM）が描く。 アプリは、属性で丸めるかどうかと丸みの大きさを指定するだけで、形を自前で描かない。 Learn は、角を丸めるかを DWM の観点で分類し、システムが描く枠と影（"system-drawn border and shadow"）と書く（原文の照合: `quotes_c.json` の C1〜C3）。 [^29]
    - このため、丸みの半径・枠の色・影は、OS の版と設定で変わる。 半径を、アプリから数値で指定する方法はない（指定できるのは `round` と `roundsmall` の 2 種類）


#### 背景の素材と文字

- 背景の素材: クライアント領域を塗る方法（`opaque`）では、どの素材も見えなかった。 フレームをクライアント領域に広げる方法（`glass_gdi`、`glass_theme`）で、Mica、Acrylic、Mica Alt が見えた。 素材なしで広げると、壁紙がそのまま透けた
- 文字の描画:
    - `glass_theme`（`DrawThemeTextEx` の `DTT_COMPOSITED`）は、どの素材とテーマでも、一覧の文字が読めた。 Acrylic では、目立たせない色（パス）の文字のコントラストが低かった
    - `glass_gdi`（GDI のまま）は、ライトのテーマで文字がかすれ、読めない行が多かった。 ダークのテーマでは読めた
    - 推定: GDI はアルファを 0 のまま書くため、明るい色は加算されて残り、暗い色は消える。 ダークのテーマ（明るい文字）では読め、ライトのテーマ（暗い文字）では読めない、という結果と合う


#### 入力欄

- 入力欄（`EDIT`）: フレームを広げた方法では、ライトのテーマで、入力した文字が見えなかった（白い面だけになった）。 ダークのテーマでは見えた。 原因は、上の GDI のアルファと同じと推定する
    - 対策の `buffered`（EDIT の描画を横取りし、バッファーに `WM_PRINTCLIENT` で描かせ、不透明にする）と `band`（入力欄の帯を透かす領域から外す）は、どちらも、ライトとダークのテーマで、`WM_CHAR` で入力した文字（`notepad`）が見えた
    - 見た目の差: `band` は、入力欄の帯の全体が単色になる。 `buffered` は、入力欄の外の余白に、背景の素材が残る
    - 手動の確認（Windows のテーマはライト、背景の素材は Mica）で、`buffered` と `band` の両方で、カーソルの点滅、入力と削除、文字の選択（Shift+Home、マウスのドラッグ）、IME の変換中の文字と候補の一覧と確定が、いずれも正しく見えた。 古い文字やカーソルの跡は残らなかった


#### その他の観察と未実施

- タイトル バー（`caption`）: Mica がタイトル バーにも描かれ、ダーク モードの属性がタイトル バーに効いた
- タイトル バーと modern の組み合わせ（製品と同じ `WS_CAPTION | WS_SYSMENU`、角 `round`、入力欄の帯 `band`、背景の素材は `none`、`mica`、`acrylic`、ライトとダーク。 150 %）: 6 件とも、タイトル、閉じるボタン、入力ボックス、候補が表示され、タイトル バーと入力ボックスの間に隙間や黒い帯は出なかった。 HRESULT はすべて 0、前面の不一致は 0 件。 手動の確認（閉じるボタンの色の変化、タイトル バーのドラッグ、表示）も合格した
    - 撮影では、閉じるボタンが、6 件とも赤く写った（マウスを重ねたときの色）。 撮影の間のマウス ポインタの位置によると推定するが、確かめていない。 手動の確認では、正常だった
- 描画の時間（`WM_PAINT` の中央値。 8 行と状態の行。 150 %）: `opaque` は約 1.4〜1.7 ミリ秒、`glass_theme` は約 1.85〜2.03 ミリ秒だった。 表示の要件（`nfr/4.3` の 100 ミリ秒）への影響は小さい
- 書体: Yu Gothic UI は、`\` を `¥` の字形で描いた（パスの区切りと、要素 `kind` の既定の文字列 `\` が `¥` に見える）
- 非アクティブ: 背景の素材ごとに、見え方が分かれた
    - Mica は、ほかのアプリが前面にあるときも、アクティブのときと画素が完全に一致した（`poc16_100_light` の撮影 9 件目以降と `poc16_100_dark` の比較）
    - Acrylic と Mica Alt（`tabbed`）は、ほかのアプリが前面にあるときに、ぼかしと色のない灰色の単色（R=G=B、分散 0）になった。 文字は読めた
    - 同じプロセスの補助のウィンドウを前面にした撮影（`foreground` が `decoy`）では、どの素材も、アクティブのときと画素が一致した。 この方法では、非アクティブの見え方を撮れない。 理由は未確認である
    - 比較の 2 つの撮影は、Windows のテーマ（アプリ）がライトとダークで異なる。 アクティブのときの Acrylic は、両方のテーマでぼかしが出ていた（`poc16_150_light`、`poc16_150_dark`）ため、灰色の単色の原因は、テーマではなく非アクティブと推定する
    - 製品は、既定でフォーカスを失っても隠れない（`[ui] close_on_blur = false`）ため、この見え方を利用者が見る
- `poc16_100_light`: 撮影 9 件目以降、ほかのアプリが前面にあった（`foreground` が `other`。 40 件中 32 件）。 PoC は前面を取り戻せなかった。 この回のアクティブの見え方は、撮影 8 件目までだけが有効である。 PoC は、`summary.txt` に、前面が想定と違った件数（`foreground_mismatch`）を書くようにした
- 属性の指定: 4 回とも、すべての HRESULT が 0 だった
- 非アクティブの目視: 手動の確認で、ほかのウィンドウを前面にすると、Mica は変わらず、Acrylic は灰色の単色になった。 撮影の結果と一致した
- 未実施: 透明効果を無効にした環境


### PoC-17 の結果（入力ボックスの中を半透明にする描き方）

計画は `docs/poc/poc17_input_backdrop.md`、記録は `dist/verify/poc/poc17_150_light/`（150 %、BMP 66 枚、前面の不一致 0）である。 2026-12-01 に、利用者の Windows 11（build 26300.9974）で、自動の撮影を行った。


#### 文字と面

- `uniform`（入力欄の全体に同じ不透明度）: 文字も面と同じ割合で透ける。 50 % では、文字が薄く、読みにくい。 85 % では、`buffered`（不透明）に近い
- `matte`（黒と白の背景で 2 回描かせ、差から文字の不透明度を求める）: 50 %、70 %、85 % のいずれでも、文字は不透明のまま読める。 入力ボックスの面には、一覧と同じ素材の色味が透けた。 ライトとダーク、Mica、Acrylic、Mica Alt で同じだった
- 文字の縁: ダークのテーマで、ClearType の色の縁（橙と青）が出る。 不透明の `buffered` にも同じ縁があり、`matte` の縁は、わずかに濃い程度である


#### 描画の時間

入力欄の `WM_PAINT` の時間の中央値（素材とテーマの 6 件の範囲）は、`buffered` 58〜71 µs、`uniform` 92〜148 µs、`matte` 178〜246 µs だった。 いずれも、基準（16 ms）を大きく下回る。


#### 選択とカーソル

- 1 回目の自動の撮影では、選択の反転が写らなかった。 2 回目に、撮影の前に入力先を入力欄にしたところ、`buffered`、`uniform`、`matte` の 70 % のいずれでも、反転が見え、選択した文字が読めた（`uniform` は、反転の色も透ける）。 1 回目は、入力先がなかったため、`EDIT` が選択を表示しなかったと判断する
- Windows のカーソル（画面の色を反転して直接描く）は、`uniform` と `matte` の半透明の面の上で白く見え、位置が分からなかった（利用者の手動の確認）。 Windows のカーソルを隠し、入力欄の描画の中で、文字の色の不透明の縦線を描き、点滅の間隔のタイマーで点滅させる対策で、ライトとダークの両方で見えた。 末尾から先頭へ移した後、末尾に跡は残らなかった（`_caret_end`、`_caret_start`）
- IME（CorvusSKK）の変換中の文字、候補の一覧、確定と、非アクティブの見え方は、1 回目の手動の確認で、問題がなかった


#### 一覧、マージン、選択した行の半透明

記録は `dist/verify/poc/poc17list_150_light/`（28 枚、前面の不一致 0。 入力欄は `matte` の 70 %）である。

- 一覧と状態の行の面（50 %、85 %）、マージンの面（50 %）、選択した行の面（60 %）を、ウィンドウの背景の色で、アルファを掛けて塗った。 いずれも、指定の割合で素材が透けた。 ライトとダーク、Mica と Mica Alt で同じだった
- 文字の重ね方: `theme`（テーマの描画 `DrawThemeTextEx` を、半透明の面の上にそのまま重ねる）は、崩れずに重なった。 文字はグレースケールの描き方で、やや細く見える。 `matte`（黒と白の背景に GDI で描いた差から重ねる）は、文字がくっきりする一方、ClearType の色の縁（青と橙）が出て、パスの灰色の文字が青みがかって見えた


## Furler への当てはめ

### 制約との対応

| 制約                         | framework-dependent           | self-contained                 |
|------------------------------|-------------------------------|--------------------------------|
| 単体の exe（決定 D4）        | 不可（Bootstrapper の DLL）   | 不可（DLL 群とフォルダー）     |
| 2 MB 以下（`nfr` 4.1）       | exe は可。 配布物は約 2.67 MB | 不可（約 55.8 MB）             |
| zip で導入なし（`nfr` 9.1）  | 不可（ランタイムの導入）      | 可                             |
| DLL の探索先（`nfr` 2.7）    | 緩める必要がある              | 緩める必要がある               |
| MIT 互換の依存               | ランタイムは対象外            | ランタイムは対象外             |
| gnu ターゲットとクロスビルド | 未確認                        | 不可（MSVC か LLVM GNU）       |
| 100 ms の表示（`nfr` 4.3）   | 未確認（約 130 ms の報告）    | 未確認（公式は「遅い」と記述） |

表の「不可」と「緩める必要がある」は、上の引用からの推定である。 framework-dependent のビルドの道具の条件は、`windows-reactor-setup` の文書が self-contained についてだけ書いているため、未確認とした。


### 現在のコードの構成

- `furler-core` の `ui`（一覧の状態、行の書式、テーマの色、状態の行、警告、IME の判定、位置）は、OS に依存しない。 WinUI 3 の版でも使える（推定。 行の書式の配置は、文字の幅の測定を `Measure` で受け取るため、XAML の文字列の部品に置き換えられる）
- `furler-win` の UI 以外の部分（キーボード フック、ホットキー、キー入力の変換、監視と走査、実行、アイコンの添字と縮小、保存）は、そのまま使える（推定）
- `furler-win/src/ui/` の約 4,500 行は、Win32 のウィンドウに依存する。 中でも `effects.rs` は、アプリの動作（検索、実行、再読み込み）と、HWND の操作（入力欄の文字列、カーソル、再描画）が混在している


### 3 つの案

1. 案 1: Win32 のまま、DWM の属性で Windows 11 の見た目に近づける
    - 内容: 角丸、ダーク モード、背景の素材（Mica、Acrylic）を、設定で選べるようにする。 書体の既定を、Windows 11 の UI の書体にそろえる
    - 利点: 既存の要件と決定（D4、`nfr` 2.7、4.1、9.1、ライセンス、ビルド）を変えない
    - 未確認: タイトル バーのないポップアップと、GDI の自前描画で、背景の素材が見えるか。 GDI はアルファを描かないため、背景の素材を透かすには、描画の方法の変更（DirectWrite と Direct2D など）が要る可能性がある
2. 案 2: 同一のバイナリで `[ui] base` を切り替える
    - 内容: UI の層を、トレイト（入力欄の文字列とカーソル、表示と非表示、再描画、配置）で抽象化し、Win32 の実装と WinUI 3 の実装を持つ。 `winui3` のときだけ、Bootstrapper の DLL を、完全なパスで読み込む
    - 欠点: WinUI 3 を使わない利用者の配布物と、ビルドの道具（MSVC か LLVM GNU、Windows でのビルド）にも影響する。 `nfr` 2.7 の DLL の制限を緩める。 ランタイムのライセンスの条件が、製品の全体に及ぶ。 再読み込みで UI の土台を切り替えるには、ウィンドウの作り直しと、2 つのメッセージ ループの切り替えが要る
3. 案 3: 同じワークスペースに、別のバイナリ（例: `furler-winui`）を作る
    - 内容: `furler-core` と、`furler-win` の UI 以外の部分を共有し、UI の部分だけを WinUI 3 で作る。 配布物と、ビルドの道具と、ライセンスの条件を、既存の製品と分ける
    - 欠点: UI を 2 つ保守する。 共有するために、`effects.rs` から、HWND に依存しない動作を分ける改修が要る（案 2 と同じ改修の一部）


## 不明点

- self-contained の大きさの公式の数値（55.8 MB は、`windows-reactor` の作者の記述）
- `windows-reactor` と framework-dependent の構成で、`x86_64-pc-windows-gnu`（mingw-w64）のビルドとリンクができるか
- `windows-reactor` が、既存の Win32 のメッセージ ループとウィンドウと共存できるか。 隠して再表示する機能（Issue #5401）がいつ入るか
- WinUI 3 の版で、`nfr` の要件 4.3（100 ms）を満たせるか（実機の計測が要る）
- 案 1 で、タイトル バーのないポップアップに、背景の素材（Mica、Acrylic）がどう見えるか。 Learn の 2 つの記述の食い違い
- ランタイムのライセンス（Microsoft Software License Terms）を、プロジェクトの「MIT 互換の依存だけ」の方針の例外にできるか（利用者の判断）
- `winio-winui3` と `naui-windows` の Bootstrapper の扱い（ソースは読んでいない）


## 推奨・次のアクション

決定は、`docs/steering/tech.md` の「Windows 11 の見た目と WinUI 3」にある。

1. 案 1 を採る。 PoC-16（`docs/poc/poc16_win11_look.md`）で、角丸、ダーク モード、背景の素材を、現在の形のポップアップに適用し、GDI の描画のまま背景の素材がどう見えるかを確かめる
2. WinUI 3 は、現状は導入が難しいとして、TODO に残す。 `windows-reactor` が preview を抜け、隠して再表示する機能（Issue #5401）が入った時点で、再検討する
3. 案 2（同一のバイナリでの切り替え）は採らない。 WinUI 3 を使わない利用者にも、ビルド、DLL、ライセンスの条件を及ぼすためである。 ランタイムのライセンスを方針の例外にすることは可能だが、現時点では採用しない
4. WinUI 3 を将来採用する場合は、案 3（別のバイナリ）を第一候補とする。 先に `effects.rs` から HWND に依存しない動作を分ける改修が要る


## 参考文献

[^1]: Microsoft. "Windows App SDK". https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/ （アクセス日 2026-11-29）
[^2]: Microsoft. "WinUI 3". https://learn.microsoft.com/en-us/windows/apps/winui/winui3/ （アクセス日 2026-11-29）
[^3]: Microsoft. "Stable channel release notes for the Windows App SDK". https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/stable-channel （アクセス日 2026-11-29）
[^4]: Microsoft. "Windows App SDK deployment guide for framework-dependent apps packaged with external location or unpackaged". https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/deploy-unpackaged-apps （アクセス日 2026-11-29）
[^5]: Microsoft. "Use the Windows App SDK runtime for apps packaged with external location or unpackaged". https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/use-windows-app-sdk-run-time （アクセス日 2026-11-29）
[^6]: Microsoft. "Deployment overview". https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/deploy-overview （アクセス日 2026-11-29）
[^7]: Microsoft. "Windows App SDK deployment guide for self-contained apps". https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/self-contained-deploy/deploy-self-contained-apps （アクセス日 2026-11-29）
[^8]: microsoft/windows-rs. Pull request #4487. https://github.com/microsoft/windows-rs/pull/4487 （アクセス日 2026-11-29）
[^9]: microsoft/WindowsAppSDK、microsoft/microsoft-ui-xaml の LICENSE（quotes_a.json の Q23、Q24）。 https://github.com/microsoft/WindowsAppSDK 、 https://github.com/microsoft/microsoft-ui-xaml （アクセス日 2026-11-29）
[^10]: Microsoft. "Microsoft.WindowsAppSDK 2.7.0 License". https://www.nuget.org/packages/Microsoft.WindowsAppSDK/2.7.0/License （アクセス日 2026-11-29）
[^11]: microsoft/windows-app-rs. README と リポジトリの情報. https://raw.githubusercontent.com/microsoft/windows-app-rs/master/.github/readme.md 、 https://api.github.com/repos/microsoft/windows-app-rs （アクセス日 2026-11-29）
[^12]: microsoft/windows-rs. Issue #2153. https://github.com/microsoft/windows-rs/issues/2153 （アクセス日 2026-11-29）
[^13]: microsoft/windows-rs. Pull request #4479. https://github.com/microsoft/windows-rs/pull/4479 （アクセス日 2026-11-29）
[^14]: microsoft/windows-rs. "windows-reactor" readme. https://raw.githubusercontent.com/microsoft/windows-rs/master/crates/libs/reactor/readme.md （アクセス日 2026-11-29）
[^15]: crates.io. "windows-reactor". https://crates.io/crates/windows-reactor （アクセス日 2026-11-29）
[^16]: microsoft/windows-rs. "windows-reactor-setup" readme. https://raw.githubusercontent.com/microsoft/windows-rs/master/crates/libs/reactor-setup/readme.md （アクセス日 2026-11-29）
[^17]: microsoft/windows-rs. `crates/libs/reactor/src/native/app/mod.rs`、`app_shim.rs`. https://github.com/microsoft/windows-rs/tree/master/crates/libs/reactor/src/native （アクセス日 2026-11-29）
[^18]: crates.io の `winio-winui3`、`naui-windows`。 GitHub の lucalewin/winui-rs（quotes_b.json の H1、H6、H8）。 （アクセス日 2026-11-29）
[^19]: microsoft/windows-rs. Issue #5401. https://github.com/microsoft/windows-rs/issues/5401 （アクセス日 2026-11-29）
[^20]: microsoft/microsoft-ui-xaml. Issue #10259. https://github.com/microsoft/microsoft-ui-xaml/issues/10259 （アクセス日 2026-11-29）
[^21]: microsoft/microsoft-ui-xaml. Discussion #11096. https://github.com/microsoft/microsoft-ui-xaml/discussions/11096 （アクセス日 2026-11-29）
[^22]: Microsoft. "LowLevelKeyboardProc callback function". https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc （アクセス日 2026-11-29）
[^23]: Microsoft. "DesktopWindowXamlSource Class". https://learn.microsoft.com/en-us/windows/windows-app-sdk/api/winrt/microsoft.ui.xaml.hosting.desktopwindowxamlsource （アクセス日 2026-11-29）
[^24]: Microsoft. "Windows App SDK 1.4 release notes". https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/release-notes/windows-app-sdk-1-4 （アクセス日 2026-11-29）
[^25]: Microsoft. "ContentPreTranslateMessage function"、"DispatcherQueue.RunEventLoop Method". https://learn.microsoft.com/en-us/windows/windows-app-sdk/api/win32/microsoft.ui.dispatching.interop/nf-microsoft-ui-dispatching-interop-contentpretranslatemessage 、 https://learn.microsoft.com/en-us/windows/windows-app-sdk/api/winrt/microsoft.ui.dispatching.dispatcherqueue.runeventloop （アクセス日 2026-11-29）
[^26]: microsoft/windows-rs. `transient_menu.rs` と Pull request #5027. https://github.com/microsoft/windows-rs/pull/5027 （アクセス日 2026-11-29）
[^27]: Microsoft. "DWMWINDOWATTRIBUTE enumeration". https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute （アクセス日 2026-11-29）
[^28]: Microsoft. "DWM_SYSTEMBACKDROP_TYPE enumeration". https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwm_systembackdrop_type （アクセス日 2026-11-29）
[^29]: Microsoft. "Apply rounded corners in desktop apps for Windows 11". https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/ui/apply-rounded-corners （アクセス日 2026-11-29）
[^30]: Microsoft. "Apply Mica in Win32 desktop apps for Windows 11". https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/ui/apply-mica-win32 （アクセス日 2026-11-29）
[^31]: Microsoft. "Typography in Windows". https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/typography （アクセス日 2026-11-29）
[^32]: tauri-apps/window-vibrancy. README と Cargo.toml. https://github.com/tauri-apps/window-vibrancy （アクセス日 2026-11-29）
