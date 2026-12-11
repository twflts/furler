# 調査と設計判断の記録（path-rules）

## Summary

- **Feature**: `path-rules`
- **Discovery Scope**: New Feature（既存コードなし。 PoC-03 の実測と公式文書が入力）
- **Key Findings**:
    - `GetLongPathNameW` は、パスを長い形に変換する。 ファイルが存在しないなどの失敗では 0 を返し、存在するが長い名前がない場合は入力をそのまま返して成功する。 要件 6.3（短い名前の展開）は、この API で満たせる
    - `regex-lite` は、構文の誤り、`\p{..}`、`size_limit`、`nest_limit` の超過を、構築のエラーとして返す。 PoC-03 で、病的な式の時間が入力に線形であることを確認した
    - 1 つの正規表現を全スレッドで共有しても速くならない。 スレッドごとに作り直すと、8 スレッドで 146〜225 ms（500 万件）になる


## Research Log

### 短い名前（8.3）の展開

- **Context**: 要件 6.3 は、短い名前で指定した対象ディレクトリを、長い名前に展開することを求める。 要件の「設計で定める事項」は、API が展開するかの確認を求めていた
- **Sources Consulted**: Microsoft Learn「GetLongPathNameW function」（https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getlongpathnamew、2026-11-14 JST 取得）
- **Findings**:
    - 原文: "Converts the specified path to its long form."
    - 原文: "If the function fails for any other reason, such as if the file does not exist, the return value is zero."
    - 原文: "If the file or directory exists but a long path is not found, GetLongPathName succeeds, having copied the string referred to by the lpszShortPath parameter to the buffer"
    - 呼び出し側は、指定したパスと親のディレクトリに、List Folder、Read Data、Read Attributes の権限が要る。 `\\?\` を付けると 32,767 文字まで扱える
    - 8.3 名が無効なボリュームでの動作は、公式文書に記述がない（不明）
- **Implications**: `RootProbe` が `GetLongPathNameW` を呼ぶ。 要件の修正は要らない。 実機の動作は V2 で確認する


### 正規表現のライブラリ

- **Sources Consulted**: パス指定の事前調査（非公開）、PoC-03
- **Findings**: `regex-lite` は、Unicode の機能と最適化を省き、サイズが小さい。 `\d`、`\s`、`\w` は ASCII のみで、Unicode の大文字小文字は区別する。 `\p{..}` は受け付けない。 最悪の計算量は `O(m * n)`
- **Implications**: 要件 1.7〜1.10 と、一致する。 ワイルドカードは、依存を増やさずに、自前で実装する


### 入れ子の上限の値

- **Context**: 要件 7.4 の入れ子の上限は、設計で定める。 提案の段階の「100 段」は、PoC の根拠が不足していた
- **Findings**: PoC-03 は、`nest_limit` 50 で、100 段の入れ子が拒否されたことを確認した。 50 段を超える入れ子の、実際の正規表現は考えにくい
- **Implications**: 50 を採る。 試験で、50 段の受理と、51 段の拒否を確認する


## Architecture Pattern Evaluation

| Option                     | Description                    | Strengths                                   | Risks / Limitations        | Notes |
| -------------------------- | ------------------------------ | ------------------------------------------- | -------------------------- | ----- |
| 判定を状態のない関数にする | `judge(path, kind, attrs)`     | 作成と反映で、同じ結果になる。 試験しやすい | 属性を、呼び出し側が渡す   | 採用  |
| 定義が列挙の状態を持つ     | 走査の途中の状態を、定義が持つ | 祖先の属性を覚えられる                      | 反映時に状態が再現できない | 却下  |


## Design Decisions

### Decision: 隠しとシステムのディレクトリは、配下ごと対象から外す

- **Context**: 要件 4.2、4.3 は、隠しファイル、システム ファイルを対象にするかを、定義ごとに選べるようにする
- **Selected Approach**: 属性が付いたディレクトリは、`SkipSubtree` にする。 反映時は、節が存在しない祖先の属性を、`Probe` で確認して判定する
- **Rationale**: ユーザ フォルダーの `AppData` のように、隠しのディレクトリの配下は、利用者が、隠れたものと見なす。 作成時と反映時の判定を一致させるため、反映時にも祖先を確認する
- **Trade-offs**: 反映時に、節が存在しない場合だけ、属性の取得が増える（稀）


### Decision: パターンの数に上限を設ける

- **Context**: 設定ファイルの上限（1 MiB）と、パターンの長さの上限（1,024 文字）だけでは、正規表現のコンパイルの大きさの合計に上限がない
- **Selected Approach**: 1 つの定義のパターンを、64 個までにする。 コンパイルの大きさの合計は、256 KiB × 64 = 16 MiB が上限
- **Rationale**: 省メモリの方針。 要件にない設計の上限だが、現実の利用で、64 個を超えるパターンは考えにくい


## Risks & Mitigations

- `GetLongPathNameW` が、親のディレクトリの権限不足で失敗する — その定義を `NotFound` として無効にし、警告する。 利用者は、長い名前で指定できる
- 隠しのディレクトリの除外が、利用者の期待と異なる — `hidden = true` が既定のため、既定では影響しない


## References

- [GetLongPathNameW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getlongpathnamew)
