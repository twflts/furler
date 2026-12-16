# 調査の記録（config-redesign）

## 要約

設計の根拠は、次の 5 つのメモにある。 本仕様の設計は、これらの結論を使い、要件に合わせて具体化した。 外部の資料（WebSearch、WebFetch）は、使っていない。 本設計が使う `toml` クレートの機能（`parse`）は、既存の依存の範囲である。

- 案 B の審査: `.claude/memo/issue/T20261216-1_config_redesign_review/memo.md`、`review_index_keys.md`、`review_launch.md`、`review_ui.md`
- 現行コードの棚卸し: 同ディレクトリの `inventory_core.md`、`inventory_ui.md`
- 元の提案: `bug_reports/20261212/03_config_design.md`


## 設計の決定

- 旧キーの検出は、`LEGACY_KEYS` の表を 1 か所に置き、`furler-core` で行う。 変換は `furler-tools` に置く。 理由: `toml` の `display` を `furler-core` に足すと、`furler.exe` の大きさ（上限 2 MB）に影響し、ワークスペース全体のビルドで機能が統合されるため
- 変換の出力は、自前の書き出しで作る。 理由: `toml` の `display` を有効にしないため。 代替案（`display` を `furler-tools` だけに有効にする）は、`cargo build --workspace` で `furler.exe` にも機能が入る恐れがあり、却下した
- `layer_dark` を 2 つの入力に分ける。 理由: `classic` の既定の層を 50、30 にすると、選択行の追従の判定（`modern` と `transparent` に限る）が、層の有無と一致しなくなるため
- `{N:quote}` は、定義を無効にする。 理由: 外部アプリケーションへ誤った文字列を渡さないため。 代替案（要素だけを無効にする）は、引数の数が黙って変わるため、却下した
- 要件 10 の旧 6 番（`classic` と `transparent` の選択行の追従を禁じる）は、削除した。 根拠: `ui/16.13` は `modern` の記述で、`ui/17.2` は `transparent` が `classic` でも同じ層を使うと定め、`style.rs` の試験が、この挙動を固定している


## 不明点

- 0.1 のタグが、背景色による不透明化の挙動を含むか（git の履歴を未確認。 変換は旧設定の見た目を保つため、結果に影響しない）
- 設定の全文の解析を 1 回にしたときの、読み込み時間の削減量（未計測）
