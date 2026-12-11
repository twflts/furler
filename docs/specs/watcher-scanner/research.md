# 調査と設計判断の記録（watcher-scanner）

## Summary

- **Feature**: `watcher-scanner`
- **Discovery Scope**: Complex Integration（Win32 の監視と列挙。 PoC-07 の実測と公式文書の照合が入力）
- **Key Findings**:
    - 公式文書は、`ReadDirectoryChangesW` の非同期の完了通知として、`GetOverlappedResult`、完了ポート、完了ルーチンを挙げる。 完了ポートなら、1 本のスレッドで、複数のディレクトリを扱え、待機中の起床がない
    - 溢れは、0 バイトの成功、または `ERROR_NOTIFY_ENUM_DIR` で現れる。 溢れたバッファの通知は、個別に失われ、溢れの通知だけが届く（PoC-07 の A22b）。 再走査で回復する
    - フォルダーをまたぐ移動は、削除と追加の対で届く（PoC-07 の A21）。 名前変更の対応づけは、同じディレクトリの中に限られる
    - 列挙は、`FindExInfoBasic` と `FIND_FIRST_EX_LARGE_FETCH` が、標準の情報レベルの約 2 倍速い（22 万ファイルと 16 万フォルダーで 6.4 秒、2 回目）


## Research Log

### 監視の方式

- **Context**: 要件 1 は、管理者権限なしで、1 秒以内の反映を求める
- **Sources Consulted**: 変更の検知と、標準ユーザの列挙の事前調査（非公開。 Microsoft Learn の `ReadDirectoryChangesW` を照合済み）、PoC-07
- **Findings**: ディレクトリのハンドルは `FILE_LIST_DIRECTORY` で開く。 管理者権限を要求する記述はなく、PoC で標準ユーザの動作を確認した。 サブツリーの監視は、1 つのハンドルで足りる。 ネットワーク越しでは、バッファが 64 KB を超えると失敗する。 対象のディレクトリ自体の変更は報告されない
- **Implications**: 64 KiB のバッファ、サブツリーつきの監視を採る。 対象のディレクトリの消失は、存在の確認で検出する


### 通知の拡張版

- **Context**: `ReadDirectoryChangesExW`（Windows 10 1709 以降、NTFS のみ）は、ファイル ID と親のファイル ID を返す
- **Findings**: 名前変更の対応づけの精度が上がり得るが、構造体のページは未照合で、NTFS 以外で失敗する。 PoC は標準版で、必要な動作を確認した
- **Implications**: 標準版を採る。 拡張版は採らない


### 溢れの検出

- **Findings**: 4 KB のバッファで、読み取りを 50 ms 遅らせた 20,000 件の作成は、欠落 19,958 件に対し、溢れの検出が 42 回だった。 検出されない欠落は 0。 64 KB 以上では、同じ条件で欠落が 0
- **Implications**: 溢れを、失敗でなく回復の入力にする。 再走査は、間隔を空ける（継続する大量の変更で列挙が連続しないため）


## Architecture Pattern Evaluation

| Option                 | Description                              | Strengths                                                               | Risks / Limitations                                | Notes          |
| ---------------------- | ---------------------------------------- | ----------------------------------------------------------------------- | -------------------------------------------------- | -------------- |
| 完了ポート 1 本        | 1 つのスレッドが、全ハンドルの完了を待つ | スレッドが 1 本。 待機中の起床がない。 タイマーを待機の時間切れで兼ねる | 完了の処理が長いと、他の通知が遅れる               | 採用           |
| 対象ごとにスレッド     | 対象ごとに、同期の読み取り               | 実装が単純                                                              | スレッドが、対象の数だけ増える（スタックのメモリ） | 却下（省資源） |
| 待機オブジェクトの配列 | `WaitForMultipleObjects`                 | 単純                                                                    | 1 度に 64 まで                                     | 却下           |


## Design Decisions

### Decision: 監視の状態を純粋な状態遷移にする

- **Context**: 要件 2 の回復は、状態と入力の組が多い。 実機でしか確認できないと、網羅できない
- **Selected Approach**: `health::step(state, input, now) -> (state, actions)` を、OS に触れない関数にし、V1 で網羅する。 エラーの番号は、対象の存在の確認と組み合わせて分類する
- **Rationale**: 対象の削除時に返るエラーの番号が未確認で、番号だけに依存できない
- **Trade-offs**: 存在の確認の呼び出しが、エラーのたびに 1 回増える（エラーは稀）


### Decision: 差分走査は、ディレクトリごとの比較にする

- **Context**: 50 万件の索引の全パスを集合にすると、一時的にメモリが大きくなる
- **Selected Approach**: ディレクトリを 1 つ列挙するたびに、索引の直下の名前（`children_of`）と比べる。 一時的な使用量は、1 ディレクトリ分である
- **Rationale**: 省メモリの方針。 PoC-07 の A27（枝刈りでの見逃し 0 件）と同じ走査の形である
- **Follow-up**: イベントを出す直前に存在を再確認する（並行する通知との食い違いを防ぐ）


## Risks & Mitigations

- HDD での走査が 30 秒を超える — 走査中も、復元した項目で検索できる（要件 3.5）。 報告を受けて、列挙の方式を見直す
- 除外対象の通知が多い（ブラウザーのキャッシュなど） — 除外されたフォルダーの配下の通知は、復号の段階で捨てる
- 低優先度のスレッドが、他のディスクの負荷で遅くなる — 実装後に測定する


## References

- [ReadDirectoryChangesW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-readdirectorychangesw) — 溢れ、バッファ、非同期の完了通知
- [FindFirstFileExW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-findfirstfileexw) — 列挙の情報レベルと `FIND_FIRST_EX_LARGE_FETCH`
