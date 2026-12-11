# ロードマップ

## 概要

Furler の開発を、機能単位の 9 仕様に分ける。 各仕様は `docs/specs/<仕様名>/` に置き、依存の順に、要件 → 設計 → タスクを、段階ごとの利用者の承認を得て進める。
実装は、全仕様のタスクが承認された後に、タスク単位で行う。


## 方針の決定

- 採用: 利用者が観測できる機能の単位で、9 仕様に分ける。 非機能の基準と、複数の仕様にまたがる共通の規則は、独立した `nfr` 仕様に置く
- 理由: 要件は利用者が観測できる挙動で書き、検証区分（V1 / V2 / V3）を割り当てるため、機能単位が合う。 crate の単位（コア、Win32 層、バイナリ）は、設計で扱う
- 却下: 1 つの仕様にまとめる案。 タスク数が 20 を超え、承認の単位が大きすぎる
- 却下: crate ごとに仕様を分ける案。 1 つの機能の要件が複数の仕様に分かれ、受け入れ基準の追跡が難しくなる


## 範囲

- 含む: `docs/steering/product.md` の「中核となる機能」と「プログラムの責務」
- 含まない: `docs/steering/product.md` の「範囲外」（Migemo、フォルダへの展開、外部からの操作、ネットワーク ドライブ、NTFS 固有の最適化、ARM64 のバイナリの配布、Windows 10 以前）


## 制約

製品全体の制約は、`docs/steering/product.md` と `docs/steering/tech.md` に従う。 仕様の作成で特に影響するものを挙げる。

- 管理者権限を要求しない。 対象は Windows 11 以降の 64bit（x86_64）。 ARM64 はビルドできる状態を保つ
- コア（`furler-core`）は OS に依存せず、`unsafe` を使わない。 Win32 の呼び出しは `furler-win` に集約する
- 照合で文字を正規化しない。 大文字小文字は ASCII の範囲で無視する。 AND の区切りは半角スペースのみ
- 実機で未確認の挙動（Microsoft IME、HDD での大規模な走査、強制モードの Smart App Control）は、要件に「未確認」と書き、代替の挙動を先に書く。 前面化と標準ユーザでの監視は、PoC で確認した。
- 受け入れ基準は、日本語の EARS で書き、末尾に検証区分を付ける。 区分は、V1（コアの自動テスト）、V2（Windows 実機の確認）、V3（文書とコードの照合）である


## 境界の方針

### 分割の理由

機能ごとに、利用者が設定できる項目と、観測できる挙動が異なる。 仕様を機能単位にすると、要件の ID（`<仕様名>/<N.M>`）と、テストおよびタスクの対応が 1 か所で追える。


### 重なりやすい境界

1. パターンの構文: `path-rules` が定義する。 `search` のワイルドカードと正規表現のモードは、同じ構文を使い、`path-rules` を参照する
2. 変更イベントの型: `index` が定義する。 `watcher-scanner` は、その型で出力する
3. 設定ファイル: 書式、保存先、誤りの扱いなどの共通の規則は `nfr` が定義する。 各仕様は、自分の設定項目だけを定義する
4. 安全性: 原則と測定できる基準は `nfr` が定義する。 表示の挙動は `ui`、起動の挙動は `actions`、パスの正準化は `path-rules`、正規表現の上限は `path-rules`（要件 7.4）が、それぞれ要件にする
5. モード: 切り替えの操作と状態は `keybindings-modes` が持つ。 各検索モードの意味は `search` が持つ
6. 履歴: 保存と順位への反映は `history-ranking` が持つ。 実行の通知は `actions` が行う


## Specs (dependency order)

見出しは cc-sdd のスキルが読み取るため、英語のままにする。

- [ ] nfr -- 製品全体の非機能の基準と、設定・データの保存先などの共通の規則。 Dependencies: none
- [ ] path-rules -- インデックスの対象と除外のパターンの構文、照合、設定の誤りの扱い。 Dependencies: nfr
- [ ] index -- インデックスの定義と作成、複数の保持、変更の反映、スナップショット。 Dependencies: nfr, path-rules
- [ ] watcher-scanner -- 変更の検知、ディレクトリの列挙、起動時の差分走査、回復。 Dependencies: index, path-rules
- [ ] search -- 絞り込み、検索モード（部分一致、ワイルドカード、正規表現）、AND、対象の範囲。 Dependencies: index, path-rules
- [ ] actions -- 対象と対象リストの選択、OS の関連付けによる実行、外部アプリへの受け渡し、実行モード。 Dependencies: search, nfr
- [ ] history-ranking -- 実行履歴による順位付け。 Dependencies: search, actions
- [ ] keybindings-modes -- キー割り当てのカスタマイズ、呼び出しキー、モードの切り替え。 Dependencies: index, search, actions
- [ ] ui -- ウィンドウ、入力、候補の表示、アイコン、制御文字の可視化、警告の表示。 Dependencies: search, actions, history-ranking, keybindings-modes
