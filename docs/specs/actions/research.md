# 調査と設計判断の記録（actions）

## Summary

- **Feature**: `actions`
- **Discovery Scope**: Complex Integration（Win32 のシェル、クリップボード、引数の引用。 PoC-08 の実測と公式文書が入力）
- **Key Findings**:
    - `ShellExecuteExW` は、実行ファイル、関連付け、フォルダー、URL を、同じ関数で開く。 昇格を要求する実行ファイルでは、OS が確認を出し、取り消されると `ERROR_CANCELLED` が返る（公式文書のエラー一覧）。 PoC で、取り消しは `hInstApp` 5、エラー 1223 だった
    - 引数の引用は、Microsoft の C ランタイムの分割の規則に従う実装で、PoC の 39 事例が、4 経路で一致した。 `cmd /c` 経由は、8 件が不一致だった
    - `cmd` の公式文書は、`&`、`|`、`( )` を、`^` か引用符で保護することを求め、引用符を残す条件に `& < > ( ) @ ^ |` を挙げる。 変数展開（`%`）と遅延展開（`!`）は、引用符の内側でも作用し得る


## Research Log

### cmd.exe のメタ文字

- **Context**: 要件 3.8 は、`.bat` と `.cmd` の外部アプリケーションに、メタ文字を含むパスを渡さないことを求める。 一覧は、設計で、公式文書を確認して決める
- **Sources Consulted**: Microsoft Learn「cmd」（https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/cmd、2026-11-14 JST 取得）
- **Findings**:
    - 原文: "The ampersand `&`, pipe `|`, and parentheses `( )` are special characters that must be preceded by the escape character `^` or quotation marks when you pass them as arguments."
    - 原文: "You must use quotation marks around the following special characters: & < > [ ] | { } ^ = ; ! ' + , ` ~ [white space]."
    - 原文: 引用符が保たれる条件に、"You don't use any special characters within the quotation marks, for example: & < > ( ) @ ^ |."
    - 原文: "To substitute variable values in the command line or scripts, enclose the variable name in percent signs (%VariableName%)."
    - 遅延展開（`/v:on`）では、"you can use the exclamation point character (`!`) to substitute the value of an environment variable at run time."
- **Implications**: 拒否する文字は、`& | < > ^ ( ) % ! @ "` とする。 `[ ] { } = ; ' + , ` ~` は、常に二重引用符で囲む（`force`）ことで扱う。 公式文書は、引用符の内側での `%` と `!` の扱いを、明示していない（不明）ため、保守的に、拒否に含める


### 引数の分割の規則

- **Sources Consulted**: Microsoft Learn「Parsing C command-line arguments」（https://learn.microsoft.com/en-us/cpp/c-language/parsing-c-command-line-arguments?view=msvc-170、2026-11-14 JST 取得）
- **Findings**: 原文: "If an even number of backslashes is followed by a double quote mark, then one backslash is placed in the argv array for every pair of backslashes, and the double quote mark is interpreted as a string delimiter." 同様に、奇数個の場合は、リテラルの `"` になる。 `^` は、エスケープにも区切りにもならない
- **Implications**: PoC の `argv_quote` は、この規則と一致する。 C ランタイム以外の方式で引数を分割するアプリ（一部のシェルスクリプトなど）は、保証の対象外である


### ShellExecuteExW の呼び出しの条件

- **Sources Consulted**: Microsoft Learn「ShellExecuteExW function」（https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shellexecuteexw、2026-11-14 JST 取得）
- **Findings**: 原文: "COM should be initialized before ShellExecuteEx is called. Some Shell extensions require the COM single-threaded apartment (STA) type." 失敗の `GetLastError` に、`ERROR_FILE_NOT_FOUND`、`ERROR_PATH_NOT_FOUND`、`ERROR_NO_ASSOCIATION`、`ERROR_ACCESS_DENIED`、`ERROR_DLL_NOT_FOUND`、`ERROR_CANCELLED`、`ERROR_SHARING_VIOLATION` がある。 `MAX_PATH` と、`lpParameters` の長さの上限に関する記述はない
- **Implications**: 長いパスの実行と、引数の長さの上限は、実機で確認する。 `SEE_MASK_NOASYNC` の要否は、公式文書にない


## Architecture Pattern Evaluation

| Option                          | Description                        | Strengths                              | Risks / Limitations                                                    | Notes |
|---------------------------------|------------------------------------|----------------------------------------|------------------------------------------------------------------------|-------|
| すべて `ShellExecuteExW`        | 実行ファイルも関連付けも、同じ関数 | 昇格の確認を OS が出す。 実装が 1 経路 | 引数の分割が、対象の側の規則による                                     | 採用  |
| 実行ファイルは `CreateProcessW` | 引数を正確に制御できる             | 経路が明確                             | 昇格を要求する実行ファイルで失敗する（エラー 740）。 経路が 2 つになる | 却下  |
| `cmd /c start` 経由             | 単純                               | 実装が短い                             | `cmd.exe` のメタ文字で、引数が壊れる（PoC で 8 件の不一致）            | 却下  |


## Design Decisions

### Decision: 引数入力は、実行ファイルだけを対象にする

- **Context**: 要件 6.4 は、実行ファイルでない対象に、引数を渡せないことを示す。 設計で、種類ごとの可否を定める
- **Selected Approach**: 拡張子が `.exe` または `.com` の対象だけが、引数を受け取る。 `.lnk`、`.bat`、`.cmd`、`.ps1`、文書、フォルダーは、受け取らない
- **Rationale**: `.bat` と `.cmd` は、`cmd.exe` が解釈するため、利用者が入力した引数のメタ文字を安全に扱えない。 `.lnk` への引数の受け渡しは、公式文書で確認できていない。 `.ps1` は、関連付けが、実行でなく編集であることが多い
- **Trade-offs**: `.lnk` の引数が使えない。 必要なら、実機で確認して、対象を広げる


### Decision: 引数の書式は、文字列の配列にする

- **Context**: 外部アプリケーションの引数の書式を、1 つの文字列にすると、引用の解釈が曖昧になる
- **Selected Approach**: 文字列の配列（要素が 1 つの引数）。 `{paths}` は、要素の全体のときだけ、複数の引数に展開する
- **Rationale**: 引用符と空白を、利用者が意識せず、パスの扱いを実装が決める（要件 3.5）


### Decision: 実行モードの入力は、履歴に通知しない

- **Context**: 要件 5.6 は、対象を渡す呼び出しの成功で、対象を履歴に通知することを求める。 実行モードの入力は、索引の項目でない
- **Selected Approach**: 実行モードの実行は、通知しない
- **Rationale**: 履歴は、検索結果の順位に使う（`history-ranking`）。 索引にないコマンドや URL は、順位に使えない。 履歴に、利用者が入力した文字列を残さない方針（`history-ranking/1.5`）とも整合する


## Risks & Mitigations

- 260 文字を超えるパスを、`ShellExecuteExW` が扱えない — `\\?\` の再試行を試し、扱えなければ、要件 `nfr/7.3` の修正を利用者に確認する
- `.bat` のメタ文字の拒否が、正当なパス（`%` を含むなど）を実行できなくする — 拒否の理由を示し、`.exe` の外部アプリケーションへ渡す方法を示す
- 引数の分割が、C ランタイムの規則と異なるアプリ — 保証の対象外とする。 README に注意を書く


## References

- [cmd](https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/cmd)
- [Parsing C command-line arguments](https://learn.microsoft.com/en-us/cpp/c-language/parsing-c-command-line-arguments?view=msvc-170)
- [ShellExecuteExW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shellexecuteexw)
