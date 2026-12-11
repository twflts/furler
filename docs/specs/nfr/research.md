# 調査と設計判断の記録（nfr）

## Summary

- **Feature**: `nfr`
- **Discovery Scope**: Complex Integration（全仕様に共通の基盤と基準。既存コードはなく、PoC の実測と一次情報が根拠）
- **Key Findings**:
    - 設定の解析は、PoC-05 で `toml` クレート（1.2.1）を採る判定になっている。 読み込み前の 1 MiB の検査は、方式によらず必要である
    - Rust の `std::fs::rename` は、Windows で `MoveFileExW`（Windows 10 1607 以降は、対応するファイル システムで Unix と同じ動作）を使う。 公式文書に原子性の記述はない。 PoC-02 の Windows の実行（強制終了を繰り返す試験）で、壊れたスナップショットは 0 件だった
    - 実行ファイルは、全機能を含めても 506〜662 KB で、上限の 2 MB に対して約 3 倍の余裕がある。 読み込む DLL は、OS 標準のものだけである
    - 常駐メモリの上限（100 MiB）は、名前が短いデータ（約 55 B/件）では満たす。 名前が長い分布（`C:\Windows` 型、約 352 B/件）では、168 MiB で超える


## Research Log

### 設定ファイルの解析方式

- **Context**: 要件 5 は、構文エラーの行の表示、未知のキーの警告、項目単位の既定値への後退を求める
- **Sources Consulted**: PoC-05 の結果、`toml` 1.2.1 の `Cargo.toml`（ローカルの crates レジストリ）
- **Findings**:
    - `toml` は、22 事例のうち 21 件で期待と一致し、深い入れ子でも異常終了しなかった。 不一致の 1 件は、1.6 MB のファイルの受理（上限なし）である
    - `toml` の `Cargo.toml` に `unbounded` という機能があり、既定では再帰の上限を持つ構成と読める（確認は未了。 実装時に、深い入れ子の入力で確かめる）
    - 既定の機能は `std`、`serde`、`parse`、`display` である。 `display`（`toml_writer`）は、設定ファイルを書き出さないため不要である
    - ライセンスは `MIT OR Apache-2.0`（`toml_parser`）、`MIT`（`winnow`）で、MIT 互換である
- **Implications**: `toml` を採り、`display` を外す。 値の木（`toml::Table`）を、各仕様の読み取りが走査する。 未知のキーは、走査で使われなかったキーとして検出する。 行番号は、構文エラーにだけ付ける（要件 5.4）


### 原子的な保存

- **Context**: 要件 4.6 は、保存の途中で終了しても、直前に完了した内容を復元することを求める
- **Sources Consulted**: Rust 標準ライブラリ `std::fs::rename` の文書（https://doc.rust-lang.org/std/fs/fn.rename.html、2026-11-14 JST 取得）、PoC-02 の結果（A07）
- **Findings**:
    - 文書の原文: 「`MoveFileExW` with a fallback to `SetFileInformationByHandle` on Windows」「On Windows 10 version 1607 and above, the behavior is the same as Unix if the filesystem supports `FileRenameInfoEx`」。 原子性の記述はない
    - PoC の `write_atomic` は、同じフォルダーの一時ファイルへ書き、`sync_all` し、`rename` で置き換える。 Windows で、保存を繰り返す子プロセスを強制終了する試験を行い、壊れたスナップショットが残らなかった
    - FAT32、exFAT、ReFS では、動作を保証しない（要件 10.3）
- **Implications**: 同じ手順を採る。 原子性は、NTFS での実測に基づく。 読み込み側の検証（チェックサム）を、二重の防御として残す


### 長いパス

- **Context**: 要件 7.3 は、260 文字を超えるパスの索引と実行を求める
- **Sources Consulted**: PoC-07（A25）の結果
- **Findings**: `LongPathsEnabled` が 0 の環境では、通常の表記の 325 文字のパスは、列挙もフォルダーを開くこともできない（エラー 3）。 `\\?\` を付けると開ける。 `longPathAware` のマニフェストだけには頼れない
- **Implications**: Win32 層の、パスを受け取るファイル システムの呼び出しは、絶対パスに `\\?\` を付けて行う。 マニフェストにも `longPathAware` を指定する。 シェル（`ShellExecuteExW`）での長いパスの扱いは未確認で、`actions` の設計で確認する


### 実行ファイルの大きさと読み込む DLL

- **Context**: 要件 3.1 は、2 MB 以下を求める
- **Sources Consulted**: PoC-10 の結果（`dist/bin/poc/footprint/poc-results/poc10_*.md`）
- **Findings**: 全機能（正規表現、`memchr`、`ruzstd`、`toml`）を含めて、`release`（`opt-level = 3`）が 662,016 B、サイズ重視の静的な構成が 505,856 B。 読み込む DLL は、`msvcrt.dll`、`bcryptprimitives.dll`、`user32.dll` などの OS 標準だけで、`libwinpthread` などは現れない。 起動からウィンドウ表示まで 33〜47 ms。 起動直後のプライベート使用量は約 1.6 MB
- **Implications**: サイズ重視の設定は要らない。 速度重視の `opt-level = 3` を保つ。 配布物の検査で、取り込む DLL が OS 標準だけであることを確認する


### 常駐メモリ

- **Context**: 要件 3.2 は、50 万件で 100 MiB 以下を求める
- **Sources Consulted**: PoC-01（A01、A17）、PoC-09 のモック
- **Findings**: 索引（構成 B）の大きさは、合成データで 26.1 MiB（54.8 B/件）、`C:\Windows` 型の分布で 168.1 MiB（352.5 B/件）。 構成 B は、名前の複製（ASCII を小文字にしたもの）を持つため、名前の長さの約 2 倍になる。 100 万件の索引を含むモックの常駐は 68〜70 MiB
- **Implications**: 名前が長い分布では、要件の値を超える。 改善の手段（複製の廃止、名前の重複の排除）は `index` の設計で扱う。 本仕様の設計は、予算の配分と測定の条件を定める


### 未確認の事項

- `SHGetKnownFolderPath` による `%APPDATA%`・`%LOCALAPPDATA%` の解決（フラグ、戻り値の解放）: 実装時に Microsoft Learn で確認する
- `toml` の再帰の上限の実際の値: 実装時に、深い入れ子の入力で確認する
- HDD でのスナップショットの読み込み時間: PoC は SSD のみ。 要件 3.4 の値は SSD を前提とする


## Architecture Pattern Evaluation

| Option                                  | Description                                                   | Strengths                                       | Risks / Limitations                                               | Notes                              |
|-----------------------------------------|---------------------------------------------------------------|-------------------------------------------------|-------------------------------------------------------------------|------------------------------------|
| 共通基盤を core の 1 モジュール群にする | 上限・診断・設定の読み取り・保存・ログを `furler-core` に置く | 全仕様が同じ型を使う。 Linux で自動テストできる | 各仕様が `common` に依存する                                      | 採用                               |
| 共通基盤を独立した crate にする         | `furler-common` を新設する                                    | 依存の方向が明確                                | crate が増える。 `repository_layout.md` の 3 crate 構成から外れる | 却下。 core の内部で分ければ足りる |
| 各仕様が個別に実装する                  | 設定の読み取りやログを、機能ごとに持つ                        | 仕様間の結合がない                              | 要件 5、6 の規則が機能ごとにずれる                                | 却下                               |


## Design Decisions

### Decision: 診断の型

- **Context**: 要件 5、6、4 の警告を、利用者への表示とログの両方に、同じ内容で渡す。 要件 6.3 は、検索語やファイル名をログに入れないことを求める
- **Alternatives Considered**:
    1. 中央の列挙型 `DiagCode` に、全仕様のコードを集める
    2. 各仕様が列挙型を持ち、特性（trait）`DiagKind` で共通の運搬型 `Diag` に渡す
    3. 文字列で警告を組み立てる
- **Selected Approach**: 案 2。 `Diag` の詳細は、閉じた列挙型 `Detail` とし、自由な文字列を受け取らない。 設定ファイル由来の文字列だけを `SafeText`（制御文字の除去と長さの上限）で受ける
- **Rationale**: 案 1 は、全仕様が 1 つの列挙型を編集し、所有が共有になる。 案 3 は、ファイル名などが混入しても型で防げない
- **Trade-offs**: 型の数が増える。 `SafeText` に渡す文字列の出所は、型では保証できず、呼び出し箇所の確認（V3）で補う
- **Follow-up**: `SafeText::from_config` の呼び出し箇所を一覧にして、設定ファイル由来であることを、実装の完了時に照合する


### Decision: パニックの扱い

- **Context**: 要件 7 は、不正な入力で異常終了しないことを求める
- **Alternatives Considered**:
    1. `panic = "unwind"`、スレッドの境界で `catch_unwind` し、継続する
    2. `panic = "abort"`、パニックを起こさない実装を規則と試験で担保し、最後の手段としてログに書いて終了する
- **Selected Approach**: 案 2。 コアに `unwrap`・`expect`・添字アクセスの lint を課す
- **Rationale**: ウィンドウ プロシージャは `extern "system"` で、巻き戻しが境界を越えられない。 中断した処理の後の状態を保証できない。 実行ファイルも小さくなる
- **Trade-offs**: バグによるパニックは、プロセスの終了になる。 回復の手段はない
- **Follow-up**: 外部入力の境界の試験（要件 7.1、7.2）を、V1 で十分に用意する


### Decision: ログの時刻

- **Context**: 要件 6.1 は、時刻をログに記録することを求める
- **Alternatives Considered**:
    1. 現地時間（Win32 の API で取得）
    2. UTC（`std::time::SystemTime` から計算）
- **Selected Approach**: 案 2。 ISO 8601 の `YYYY-MM-DDThh:mm:ssZ` 形式にする
- **Rationale**: コアが OS の API を呼ばずに時刻を整形でき、試験で時刻を注入できる。 夏時間などの曖昧さがない
- **Trade-offs**: 利用者が現地時間に換算する


### Decision: 性能の計測手段

- **Context**: 要件 3.3〜3.5 は V2 の検証で、実機で時間を測る必要がある。 外部の道具で、ホットキーから表示までと、1 文字ごとの更新を測るのは難しい
- **Alternatives Considered**:
    1. 設定項目で、計測の記録を有効にする（配布物に含まれる）
    2. Cargo の機能 `timing-trace` で、計測の記録を持つ版をビルドする
    3. 外部の道具（ETW、UI オートメーション）で測る
- **Selected Approach**: 案 2。 配布物には含めない。 記録は、時刻と経過時間だけで、検索語とファイル名を含まない
- **Rationale**: 配布物のサイズと常駐の資源を増やさない（省資源の方針）。 設定項目を増やさない
- **Trade-offs**: 測定する版と配布する版が、記録の処理だけ異なる。 サイズ（要件 3.1）は、配布する版で測る


### Decision: 依存の検査

- **Context**: 要件 9.3、9.4 は、ライセンスと既知の脆弱性の検査を求める。 Claude のコンテナにインストールできるプログラムは、Rust と gcc に限る
- **Alternatives Considered**:
    1. `cargo-deny`・`cargo-audit` を Claude のコンテナに導入する
    2. ライセンスは、`cargo metadata` を読む Python のスクリプトで検査する。 脆弱性は、Podman のビルド環境で `cargo-deny` を実行する
- **Selected Approach**: 案 2
- **Rationale**: 利用者への確認なしに導入できるものだけで、ライセンスの検査を日常的に行える。 脆弱性のデータベースの取得は、ネットワークが要るため、利用者が実行する環境に置く
- **Trade-offs**: 脆弱性の検査は、利用者の実行が要る（V3 の確認の頻度が下がる）


## Risks & Mitigations

- 名前が長い分布で、常駐メモリが 100 MiB を超える — 予算の配分を定め、`index` の設計で複製の廃止などを検討する。 要件の例外（保証の対象外）の要否は、利用者に確認する
- `toml` の再帰の上限が、想定と異なる — 1 MiB の上限と、深い入れ子の試験を併用する
- 原子的な置き換えが、NTFS 以外で成立しない — 要件 10.3 で保証の対象外とし、読み込み側の検証で、破損を検出する
- 配布物に未署名の実行ファイルを含める — README に、警告の対処を書く（要件 10.3）


## References

- [std::fs::rename](https://doc.rust-lang.org/std/fs/fn.rename.html) — Windows での置き換えの動作
- `docs/technical_research_report.md` — 技術調査の全体
