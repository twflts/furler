# Research & Design Decisions

## Summary

- **Feature**: `window-placement`
- **Discovery Scope**: Extension（既存のウィンドウの配置の計算に、設定の入力を足す）。 軽い調査（`design-discovery-light`）を行った
- **Key Findings**:
    - 幅と位置の計算は、`window.rs` の `plan_placement` に集まっており、表示の開始、設定の再読み込み（`apply_reloaded_look`）、DPI の変更（`WM_DPICHANGED`）のすべてが、この関数を通る。 入口が 1 つのため、設定の反映は、この関数の変更で済む
    - 候補の行数は、`settings.ui.rows` を 5 か所が直接読んでいる（`app.rs` の 2 か所、`effects.rs`、`paint.rs`、`window.rs`）。 `height` を画素で指定すると、行数が実行中に変わるため、5 か所を共通の値（実効の行数）に切り替える必要がある
    - 設定の読み込みの補助（`Section`）に、「自動、整数、割合」の 3 つ組を読むものがない。 `get_auto_or_int` は、自動と整数だけを読む
    - `furler-inspect.exe` は、DPI 非対応の実行ファイルである。 モニターの画素の大きさと DPI を正しく得るには、`--monitors` の実行の初めに、プロセスの DPI 対応を指定する必要がある。 `furler.exe` は、マニフェストで対応している（`furler.manifest`）。 この指定は、コードからは未確認であり、実機（`--monitors` の出力と、設定アプリの値の比較）で確かめる


## Research Log

### 既存の配置の計算

- `layout.rs`: `window_width`（幅。 作業領域の 50 %、96 DPI で 640〜1,100 画素）、`place_window`（水平方向は中央、上端は作業領域の高さの 20 %。 `work.height() / 5`）、`compute_layout`（高さは `rows × row_h` を含む和）。 `place_window` の既定は、`top = 20 %` と同じ式（`h * 20 / 100` と `h / 5` は、整数で常に一致する）で表せる
- `winpos.rs`: 保存した位置（`remember_position`）の読み書きと、`clamp_to_work`（作業領域に収める補正）、`refit_height`
- `placement.rs`（`furler-win`）: `monitor_of`（前面のウィンドウのあるモニター）、`monitor_data`（作業領域、DPI、識別子）
- 幅は、設定に依存しない。 そのため、設定の再読み込みで、幅を計算し直す処理はない。 `relayout` は、`a.layout.width` を使い続ける。 `width` を設定にするため、再読み込みでは、`plan_placement` を通す必要がある。 現状の `apply_reloaded_look` は、表示中に `plan_placement(KeepClamped)` を呼ぶため、この要件を満たす


### 設定の読み込み

- `ConfigDoc` は、読んだキーを記録し、読まれなかったキーを `report_unknown` が警告する。 そのため、`[ui.window.placement]` の読み込みに `Section` の補助を使えば、未知のキーの警告（要件 2.3）は、追加の処理なしで得られる
- 型または範囲の誤りは、`Section::invalid` が `config.invalid_value` を出す（要件 2.1）。 `invalid` と `get` は、モジュール内の非公開の関数である。 新しい形式（自動、整数、割合）の項目を、`config_read.rs` の外から読むため、解釈を呼び出し側の関数に渡す公開の補助を 1 つ足す


### モニターの番号

- `MONITORINFOEXW.szDevice` は、`\\.\DISPLAYn` の形の表示デバイスの名前である（既存の `monitor_data` が、識別子の代わりに読んでいる）。 `n` が、設定アプリの「識別」の番号と一致するか、番号 1 が主モニターかは、未確認である（`tests/gui/probe_monitors.ps1` で確かめる）
- 実測（2026-12-17。 `tests/gui/probe_monitors.ps1`。 開発者の機材。 記録は `dist/verify/monitors/20261217_004213/`）: `\\.\DISPLAY1` は副モニター（2560×1440。 位置 −2560、247）、`\\.\DISPLAY2` は主モニター（3840×2160。 位置 0、0。 作業領域の幅 3768 で、72 画素の縦のタスクバーがある）。 列挙の順は、番号の順と同じだった。 番号 1 が主モニターとは限らない。 設定アプリの「識別」の番号は、左のモニターが 1、右のモニター（主）が 2 で、`DISPLAYn` の `n` と一致した（スクリプトを直して再実行し、利用者が目視で確認）。 モニターが 3 台以上の構成は、未確認
- 仮想のディスプレイ（リモート デスクトップなど）の名前は、`\\.\DISPLAYV1` の形になり得る。 番号を持たない（`None`）として扱い、`monitor = N` で選べない


### 外部の依存

- 新しい依存の追加はない。 Win32 の関数は、`windows-sys` の既存の機能（`Win32_Graphics_Gdi`、`Win32_UI_HiDpi`、`Win32_UI_WindowsAndMessaging`）にある。 `furler-inspect.exe` は、`furler-win` の関数を通して、`user32`、`gdi32`、`shcore` を静的にインポートするようになる。 これらは、`furler.exe` が既に使っている DLL で、`scripts/check_release.py dlls` の許可の一覧に含まれる（実行して確かめる）


## Design Decisions

### Decision: 設定の型を、幅と位置で別にする

- **Context**: 幅と高さは、「自動、画素、割合」。 位置は、「中央、画素、割合」。 3 つ組の形は同じだが、先頭の語の意味が違う
- **Alternatives**: 1 つの型 `Auto|Center` を共用する案。 語の意味を型で区別できず、`width = "center"` を受け付けないための検証が、別に要る
- **Selected**: `Extent`（`Auto`、`Px`、`Percent`）と `Offset`（`Center`、`Px`、`Percent`）の 2 つの型にする
- **Rationale**: 型で、不正な組み合わせを表せなくする。 読み込みの補助は、受け付ける語を引数に取る 1 つの関数にまとめる


### Decision: 実効の行数を、アプリケーションの状態に持つ

- **Context**: `height` が自動でないとき、行数は、モニターの DPI と作業領域に依存し、表示のたびに変わり得る
- **Selected**: `App` に、実効の行数（`rows_shown`）を持つ。 `plan_placement` が、配置を求める前に更新し、一覧のモデル（`ListModel::set_rows`）にも反映する。 行数を読む 5 か所は、設定でなく、この値を読む
- **Rationale**: 設定（`settings.ui.rows`）は、利用者の指定であり、実行中に書き換えない。 実効の値を分けることで、「`height` が自動のとき `rows` を使う」（要件 4.3）と、「自動でないとき `rows` を使わない」（要件 4.4）が、同じ経路になる


### Decision: 番号に該当するモニターがない警告の抑止を、フラグで行う

- **Context**: 要件 3.4 は、同じ警告を、設定の再読み込みまで繰り返さない
- **Selected**: `App` に、警告を出したことを示す真偽値を持ち、`apply_reloaded_look`（既存の「1 回だけの警告」の解除の場所）で偽に戻す
- **Rationale**: 既存の `first_per_id` は、1 回の診断の一覧の中での重複を除くため、表示のたびに呼ばれるこの場合には使えない


### Decision: モニターの一覧の取得を、`furler-win` の 1 つの関数にまとめる

- **Context**: `monitor = N` の選択と、`furler-inspect --monitors` の表示は、同じ番号の定義（要件 8.2）を使う
- **Selected**: `furler-win` に、モニターの一覧を返す関数（`monitors::enumerate`）を置き、両方がこれを使う。 番号の解釈と整形は、`furler-core` の純粋な関数にする
- **Rationale**: 番号の定義を 1 か所にし、選択と表示が食い違わないようにする（共通値の正本）


## Synthesis

- **Generalization**: 幅と高さ、左端と上端は、「指定 → 画素」の同じ形である。 `Extent` と `Offset` の換算を、1 つの関数にまとめ、軸ごとに呼ぶ
- **Build vs Adopt**: 外部のライブラリを使わない。 割合の文字列は、`<数字>%` だけで、正規表現を要さない
- **Simplification**: `monitor = "primary"`、モニターごとの大きさ、大きさの保存は、要件にないため設計しない。 `place_window` は、新しい関数に置き換えて削除する（同じ計算を 2 か所に残さない）


## Risks & Mitigations

- 番号が設定アプリの番号と一致しない（未確認）: 番号の定義は、表示デバイスの名前の番号で固定し、`furler-inspect --monitors` で、利用者が、番号を確かめられるようにする。 README に、番号の意味を書く
- `furler-inspect.exe` の DPI 対応の指定が効かない: `--monitors` の出力の DPI と画素の値が、設定アプリの値と食い違う。 実機の確認（V2）で確かめ、食い違う場合は、`furler-inspect` にマニフェストを足す（別のタスク）
- 行数の実効値の切り替えの漏れ: `settings.ui.rows` を直接読む箇所が残ると、`height` の指定が一部の描画に効かない。 `rows` を読む 5 か所を、タスクの完了条件に明記し、完了の検査で `grep` する
