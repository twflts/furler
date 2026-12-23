# Research & Design Decisions

## Summary

- **Feature**: `list-scrollbar`
- **Discovery Scope**: Extension（既存の一覧の描画とマウス処理に、スクロールバーを足す）。 軽い調査と、OS の部品の調査を行った
- **Key Findings**:
    - Windows 11 風の細いバーを、Win32 の標準部品で得る公式の手段は、見つからなかった。 `comctl32` のフラット スクロール バーの関数は、コモン コントロール 6.00 以上（Furler が使う版）で、使えない。 Mozilla は、Windows 11 のバーを、自前で描いて実現した。 [^1] [^2] そのため、`modern` のバーは、Furler が描く
    - 標準のスクロールバー（`SCROLLBAR` 子ウィンドウ）は、`SetScrollInfo` で範囲、1 ページの大きさ、位置を設定し、`WM_VSCROLL` で操作を受ける。 つまみのドラッグの間の 32 ビットの位置は、`GetScrollInfo` の `SIF_TRACKPOS` で得る（`WM_VSCROLL` の位置は 16 ビットで、65,535 が上限）。 [^3] [^4]
    - ダークのスクロールバーは、`SetWindowTheme(hwnd, L"DarkMode_Explorer", NULL)` で得られるという報告が多いが、Microsoft の文書にない。 [^5] そのため、`classic` のバーは、OS の標準の見た目のまま使い、この指定を使わない
    - 一覧は、オーナー描画（GDI）で、行の矩形を `Layout.list` から求め、クリックの判定も同じ矩形を使う。 スクロールの状態は、`ListModel`（先頭の行 `top`、表示の行数 `rows`、件数 `ids.len()`）が持ち、`scroll_by` は、現在の候補を変えない


## Research Log

### 既存のコード

- `layout.rs`: `Layout.list` が一覧の矩形。 幅は、ウィンドウの内幅である。 `is_drag_area` が、移動の領域（枠、余白、部品の間）を判定する
- `paint.rs`: 行を `l.list.left` から `l.list.right` まで塗る。 行の数は、設定の行数（`window-placement` の実装後は、実効の行数）
- `window.rs`: `WM_LBUTTONDOWN` と `WM_LBUTTONDBLCLK` が `on_mouse` に入る。 `WM_MOUSEWHEEL` は、3 行ずつ、`scroll_by` する。 `WM_NCHITTEST` が、移動の領域を `HTCAPTION` にする
- `listmodel.rs`: 件数と先頭の行の位置は、取り出す関数がない（`visible` が範囲を返すだけ）。 先頭の行を直接指定する関数もない
- 方法の一覧（External Launcher）は、別の `ListModel`（`method_choice.list`）である。 バーは、表示中の一覧のモデルに従う


### 外部の依存

- 新しい依存と、`windows-sys` の新しい機能の追加はない。 `SetScrollInfo`、`GetScrollInfo`、`SCROLLBAR` の `CreateWindowExW`、`GetSystemMetricsForDpi` は、`Win32_UI_WindowsAndMessaging` にある（実装時に、使う版のソースで、関数と引数を確かめる）


## Design Decisions

### Decision: `classic` は OS の標準のスクロールバー、`modern` は自前の描画

- **Context**: 利用者は、OS の部品でドラッグ、クリック、ホイールを実現できるなら、そうしてほしいと求めた。 `modern` は、細いバーを求めた
- **Alternatives**: 両方を自前で描き、`classic` の見た目は、テーマの部品の描画関数（`DrawThemeBackground`）で得る案。 操作の実装が 1 つになり、純粋な計算だけで試験できる。 一方、利用者の「OS の部品を使う」という希望から外れ、矢印の長押しの繰り返しなど、OS の標準の挙動を、自分で作り直す
- **Selected**: `classic` は `SCROLLBAR` 子ウィンドウ。 `modern` は自前の描画と、マウスの処理。 つまみの長さと位置の計算、位置から先頭の行への逆算は、純粋な関数にして、両方の方式で共有する
- **Rationale**: `classic` は、OS の標準の挙動と見た目を、追加の実装なしに得る。 `modern` は、OS の部品で得る手段がないため、自前にする。 両方の方式が、同じ計算と同じ「一覧のモデルの先頭の行を動かす」入口を使い、挙動の食い違いを避ける


### Decision: バーを表示している間、行の領域をバーの幅だけ狭める

- **Selected**: `Layout` に、バーの矩形と、行の領域（一覧の矩形からバーの矩形を除いたもの）を持たせ、行の描画とクリックの判定は、行の領域を使う
- **Rationale**: 要件 2.3（文字とアイコンをバーに重ねない）。 バーを出さない間は、行の領域が一覧の矩形と同じになり、要件 1.2（従来と同じ）を満たす


### Decision: つまみの操作の入口を、一覧のモデルの `scroll_to` にする

- **Selected**: `ListModel` に、先頭の行を直接指定する関数（範囲に収め、現在の候補を変えない）と、件数と先頭の行の取得関数を足す。 ホイール、キー、ドラッグ、クリックは、すべてこの入口と既存の `scroll_by` を通る
- **Rationale**: 現在の候補を変えない規則（要件 3.4）を、1 か所で守る


## Synthesis

- **Generalization**: つまみの位置と長さ、位置から先頭の行への逆算、空き部分の判定は、`classic` と `modern` で同じ計算である。 純粋な関数にまとめる
- **Build vs Adopt**: `classic` は OS の部品を採用する。 `modern` は、公式の手段がないため、構築する
- **Simplification**: 矢印の長押しの繰り返し、バーの自動の隠れ方、ホバーでの幅の変化は、要件にないため設計しない。 `modern` の色の変化（ホバー、ドラッグ）は、色だけにする


## Risks & Mitigations

- `classic` の子ウィンドウが、クリックでフォーカスを取り、入力欄が入力を受けなくなる: バーの操作の終了（`SB_ENDSCROLL`）で、フォーカスを入力欄に戻す。 実機で、操作の直後の入力を確かめる（V2）
- `classic` のバーが、ダークの配色のウィンドウで、明るいまま浮く: OS の標準の見た目のまま使う（要件 4.4）。 `SetWindowTheme` の未公開のテーマ名は使わない。 実機で見た目を確かめ、違和感が大きい場合は、利用者に相談する
- `classic` の子ウィンドウと背景の素材（実機、2026-12-23）: `mica` の上では、子ウィンドウがほぼ見えない（ライト）か、一部だけが白く出る（ダーク）。 OS の部品の描画にアルファがないためと推定する（未確認）。 `layered` の上では、ほかの部分と同じ割合で透けて見え、問題ない。 対処として、子ウィンドウを `WS_EX_LAYERED`（アルファ 255）にした。 対処の後は、`mica`（ライトとダーク）の上で素材なしと同じに描かれ、矢印、空き部分、つまみ、ホイールの操作も効く（実機、2026-12-23）。 `transparent`、`acrylic`、`mica_alt` との組み合わせは確かめていない
- `classic` の子ウィンドウの描き残し（実機、2026-12-23。 2026-12-17 の撮影にも写る）: 144 DPI のモニターで、矢印ボタンがバーの幅より狭く描かれ、ボタンの右側と下端に、背後の画面が写る。 背景の素材の有無によらない。 原因は未確認。 対処として、描画の前に全体を塗るようにした。 対処の後は、背後の画面が写らず、ボタンの右側は背景の色になる（実機、2026-12-23。 144 DPI）
- `window-placement` の実効の行数との整合: バーの 1 ページの大きさは、一覧のモデルの表示の行数（`ListModel::rows`）から読む。 `window-placement` の `rows_shown` の導入（タスク 2.2）の後に実装する

[^1]: Mozilla. "Use system scrollbars or update scrollbar to Windows 11 style". https://bugzilla.mozilla.org/show_bug.cgi?id=1719427 （アクセス日 2026-12-17。 検索結果の要約であり、原文の照合は未実施）
[^2]: Microsoft. "Flat Scroll Bars". https://learn.microsoft.com/windows/win32/controls/flat-scroll-bars （アクセス日 2026-12-17。 検索結果の要約であり、原文の照合は未実施）
[^3]: Microsoft. "GetScrollInfo function (winuser.h)". https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getscrollinfo （アクセス日 2026-12-17。 検索結果の要約であり、原文の照合は未実施）
[^4]: Microsoft. "WM_VSCROLL message". https://learn.microsoft.com/da-dk/windows/win32/controls/wm-vscroll （アクセス日 2026-12-17。 検索結果の要約であり、原文の照合は未実施）
[^5]: 複数のコミュニティの投稿（Total Commander の掲示板、Microsoft Q&A、AutoHotkey の掲示板、`ysc3839/win32-darkmode`）。 Microsoft の公式の文書ではない。 アクセス日 2026-12-17。 未検証
