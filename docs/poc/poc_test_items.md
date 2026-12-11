# PoC テスト項目一覧

`build\poc_run.ps1` が実行する自動項目（A 番号）と、利用者が手で行う項目（M 番号）の一覧である。 各項目の目的、判定の基準（案）、反映先の詳細は、PoC ごとのテスト設計（`poc01_*.md` など）に書いてある。 本書は、項目と実行コマンド、自動判定の条件を対応させる。


## 読み方

- ID: 自動項目は `A` と 2 桁の番号、手動項目は `M` と PoC の番号
- PoC: `docs/poc/poc0N_*.md` の番号
- 判定: 自動判定ありは、スクリプトが「合格・不合格」を出す。 なしは、実行できれば「完了」とし、数値を人が判定の基準（案）と比べる
- 規模: `Quick` / `Normal` / `Full` の順に件数などが増える。 `-` は規模に依らない
- すべての自動項目で、終了コードが 0 でなければ「失敗」になる。 制限時間を超えると「タイムアウト」になる


## 自動項目

| ID   | PoC | 内容                                    | 実行ファイル | 判定                                     |
| ---- | --- | --------------------------------------- | ------------ | ---------------------------------------- |
| A01  | 01  | 索引の構成と検索の性能                  | poc-bench    | なし                                     |
| A02  | 01  | 変更の適用の費用（名前のみ）            | poc-bench    | なし                                     |
| A03  | 01  | 変更の適用の費用（ディレクトリ表）      | poc-bench    | なし                                     |
| A04  | 01  | 500 万件の索引と検索（`Full` のみ）     | poc-bench    | なし                                     |
| A05  | 02  | スナップショットの圧縮と復元            | poc-bench    | なし                                     |
| A06  | 02  | スナップショットの破損への耐性          | poc-bench    | 「正常に読めた」と「異常終了」が 0       |
| A07  | 02  | 原子的な保存（強制終了を繰り返す）      | poc-bench    | 壊れたスナップショットが残った回数が 0   |
| A08  | 02  | 500 万件のスナップショット（`Full`）    | poc-bench    | なし                                     |
| A09  | 03  | パターンの意味（78 事例）               | poc-bench    | 不一致が 0 件                            |
| A10  | 03  | 正規表現の計算量                        | poc-bench    | なし                                     |
| A11  | 03  | パターンの走査性能                      | poc-bench    | なし                                     |
| A12  | 03  | 孤立したサロゲートの扱い                | poc-bench    | なし                                     |
| A13  | 04  | 安全な表示（31 事例）                   | poc-bench    | 拡張子の喪失と結合文字の直前での切断が 0 |
| A14  | 05  | 設定の解析方式の比較                    | poc-bench    | なし                                     |
| A15  | 05  | キー表記と割り当て                      | poc-bench    | 不一致が 0 件                            |
| A16  | 01  | 実際のファイル名の分布の集計            | poc-bench    | なし                                     |
| A17  | 01  | 実際の分布での索引と検索                | poc-bench    | なし                                     |
| A20  | 07  | 監視と列挙の可否                        | poc-watch    | なし                                     |
| A21  | 07  | 変更の通知の遅延と欠落                  | poc-watch    | 操作の種類ごとに、期待と受信が一致       |
| A22  | 07  | 大量の変更と溢れの検出                  | poc-watch    | 「検出されない欠落」の記述がない         |
| A22b | 07  | 読み取りを遅らせた溢れの検出            | poc-watch    | 「検出されない欠落」の記述がない         |
| A23  | 07  | 列挙の速度（1 回目）                    | poc-watch    | なし                                     |
| A24  | 07  | 列挙の速度（2 回目。キャッシュの影響）  | poc-watch    | なし                                     |
| A28  | 07  | 循環するジャンクションの列挙            | poc-watch    | 60 秒以内に終了                          |
| A25  | 07  | 260 文字を超えるパス                    | poc-watch    | なし                                     |
| A26  | 07  | 差分走査の準備（スナップショット保存）  | poc-watch    | なし                                     |
| A27  | 07  | 差分走査と枝刈りの見逃し                | poc-watch    | 追加と削除の見逃しが 0 件                |
| A30  | 08  | 特殊な名前のファイルの作成              | poc-exec     | なし                                     |
| A31  | 08  | 引数の引用（5 経路）                    | poc-exec     | なし（経路ごとの不一致を人が確認）       |
| A32  | 08  | パスの正準化と短い名前                  | poc-exec     | なし                                     |
| A33  | 08  | 実行モードの解釈（11 入力、実行しない） | poc-exec     | なし                                     |
| A34  | 08  | 存在しない対象の実行                    | poc-exec     | なし                                     |
| A35  | 08  | 関連付けのない拡張子の実行              | poc-exec     | なし                                     |
| A40  | 10  | フットプリントの構成別の起動と常駐      | footprint\*  | なし                                     |

A33 は、入力ごとに `A33_01` から `A33_11` の ID が付く。 A40 は、構成ごとに `A40_<構成名>` の ID が付く。

A04 と A08 は、`Full` のときだけ実行する。 A02 と A03 は、同じ件数で変更の適用の費用を、パスの表現ごとに比べる。


## 自動項目の実行コマンドと規模

### PoC-01〜05（poc-bench）

- A01: `poc-bench index --count <N> --tag <Tag>`。 N は 10 万 / 50 万 / 50 万
- A02、A03: `poc-bench updates --count <N> --path-mode name|p2`。 N は 20 万 / 100 万 / 100 万
- A04: `poc-bench index --count 5000000 --variants b,p2 --iterations 50`
- A05: `poc-bench snapshot --count <N> --codecs raw,ruzstd,lz4,deflate`。 N は 10 万 / 50 万 / 50 万
- A06: `poc-bench snapshot-corrupt`
- A07: `poc-bench atomic --iterations <N> --count 20000 --dir <作業フォルダー>\atomic`。 N は 30 / 100 / 200
- A08: `poc-bench snapshot --count 5000000 --codecs raw,ruzstd,deflate`
- A09〜A12: `poc-bench pattern semantics|redos|perf|utf16`。 perf の件数は 50 万 / 100 万 / 500 万
- A13: `poc-bench display`
- A14、A15: `poc-bench config`、`poc-bench keys`
- A16: `poc-bench scanstat <ScanRoot> --profile-out profile.txt`
- A17: `poc-bench index --count <N> --profile profile.txt --variants b,p2`


### PoC-07（poc-watch）

- A20: `poc-watch access`（既定の対象: Windows、Program Files、ProgramData、AppData、ユーザ フォルダー、ごみ箱、System Volume Information）
- A21: `poc-watch selftest <作業フォルダー> --ops <N>`。 N は 50 / 200 / 200
- A22: `poc-watch stress <作業フォルダー> --files <N>`。 N は 5,000 / 20,000 / 50,000
- A22b: A22 に `--stall-ms 50` を加える（読み取りを遅らせて、溢れの検出の経路を起こす）
- A23、A24: `poc-watch enum <ScanRoot>`（取得方法 3 種を比べる。 2 回実行して、キャッシュの影響を見る）
- A25: `poc-watch deep <作業フォルダー>`
- A28: 作業フォルダーに、親を指すジャンクションを作り、`poc-watch enum <フォルダー> --method fast` を 60 秒以内に終えられるか
- A26、A27: `poc-watch enum ... --save`、続けてファイルの追加 20 件・削除 10 件・フォルダー名変更 1 件・深い階層の追加 1 件を行い、`poc-watch diff ... --snapshot ... --prune`


### PoC-08、10、11

- A30〜A35: `poc-exec make-files`、`quote`、`canon`、`runmode "<入力>" --dry`、`assoc <パス>`
- A40: `footprint\<構成>.exe --seconds 3`

`poc-bench` のレポートは、標準では `poc-results\` に書かれ、スクリプトが集約する。


## テスト スクリプトとの対応

`poc/tests/` のスクリプトは、ビルドを行わずに、次の項目を実行する。

- `poc01_index.ps1`: A01〜A04、A16、A17
- `poc02_snapshot.ps1`: A05〜A08
- `poc03_patterns.ps1`: A09〜A12
- `poc04_display.ps1`: A13
- `poc05_config_keys.ps1`: A14、A15
- `poc07_watch.ps1`: A20〜A22b、A23〜A27
- `poc08_exec.ps1`: A30〜A35（`-Interactive` で関連付けの実行を案内する）
- `poc10_footprint.ps1`: A40
- `manual_quick.ps1`: M07〜M09、M11（対話式）。 `poc06_window.ps1`、`poc09_mock.ps1`: 個別の起動
- `run_auto.ps1`: 上記の自動のスクリプトを順に実行する
- `common.ps1`: 共通部品（単独では実行しない）


## 手動項目

利用者の操作が要る項目は、`poc/tests/manual_quick.ps1` の 1 本で行う（約 15 分）。 内容と、項目を削った理由は `poc_manual_quick.md`。

- M06: 完了。 追加の操作は要らない（Microsoft IME は利用者の環境で無効のため保留）
- M07: 実環境の監視。 `-IncludeOneDrive`、`-ExtraWatchRoot` で自動に行う。 USB メモリ、ReFS、`\\wsl$` は対象外
- M08: 関連付けの実行（6 種類）と昇格（UAC の「はい」と「いいえ」）。 `-Parts Assoc`
- M09: 操作モック。 表示形式の比較（F7）、偽装された名前の識別、100 万件の応答、全体の評価。 `-Parts Mock`
- M10: 自動項目 A40 に含める。 手動の項目はなし
- M11: インターネットの印つきの実行ファイルの警告、スマート アプリ コントロールの状態。 `-Parts Distribution`


## 要件との対応

PoC ごとの検証対象の要件と、結果の反映先は、`docs/poc/poc0N_*.md` の「検証する要件と未決事項」と「結果の記録と反映」に書いてある。 本書には複製しない。

結果の反映（要件の変更案）は、利用者の承認の後に要件へ反映する。


## 注意事項

- 自動判定の条件は、レポートの文言（例: 「不一致: 0 件」）に依存する。 ツールの出力を変更したときは、`build/poc_run.ps1` の判定の関数も直す
- 規模 `Normal` の所要時間は、Windows 11（Ryzen 9 9950X）で、ビルドを除いて約 4.4 分（261.5 秒）だった（PoC-01〜08、10 の自動項目の合計。`dist/verify/poc/20261111_015715_win/summary.md` の秒数を足した値。PoC-01 の A04 と PoC-02 の A08 は含まない）
