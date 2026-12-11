# PoC-15 クラウド上のファイルの属性

## 目的

OneDrive などのクラウド上のファイル（Cloud Files API のプレースホルダー）のうち、内容がローカルにないファイルを、ディレクトリの列挙の結果の属性だけで見分けられるかを確かめる。 また、パスごとのアイコンの取得（`SHGetFileInfoW`）が、そのファイルのダウンロードを起こすかを確かめる。


## 検証する要件と未決事項

- 要件: `index` の要件 9.1（属性の記録）、`ui` の要件 3.14（内容がローカルにないファイルを読まない）
- 未決事項:
    - Cloud Files API が再解析ポイントを隠す既定の状態でも、`RECALL_ON_DATA_ACCESS` と `PINNED` が列挙の結果に現れるか
    - パスごとの `SHGetFileInfoW` が、内容がローカルにない `.exe` などをダウンロードするか


## 方法

`poc-cloudattr.exe`（`poc/crates/poc-win/src/cloudattr.rs`）は、次を行う。

1. 指定したフォルダー（既定は、環境変数 `OneDrive`、`OneDriveConsumer`、`OneDriveCommercial` のフォルダー）の下を列挙し、列挙の結果の属性を、組ごとに数える。 ファイルの内容は読まない
2. `--probe-icon N` を付けた場合だけ、内容がローカルにない `.exe`、`.dll`、`.ico`、`.lnk` を N 件まで選び、パスごとの `SHGetFileInfoW` の前後で属性を比べる。 `RECALL_ON_DATA_ACCESS` が消えれば、ダウンロードされた


## 手順

1. PoC をビルドする: `powershell -ExecutionPolicy Bypass -File build\poc_run.ps1 -SkipTests`
2. OneDrive の「ファイル オンデマンド」で、いくつかのファイルを「オンライン時のみ利用可能」（雲のアイコン）にしておく。 可能なら、`.exe` か `.lnk` を 1〜2 件含める
3. 属性だけを調べる（ダウンロードは起きない）

    ```
    dist\bin\poc\poc-cloudattr.exe --out dist\verify\poc\poc15
    ```

4. ダウンロードの有無を調べる（選んだファイルが、実際にダウンロードされ得る。 通知が出たら、その内容を Claude に伝える）

    ```
    dist\bin\poc\poc-cloudattr.exe --out dist\verify\poc\poc15_probe --probe-icon 2
    ```

5. 「実行した」と Claude に知らせる。 Claude は、`summary.txt`、`files.csv`、`probe.csv` を読む


## 判定の基準

- 列挙の結果に `RECALL_ON_DATA_ACCESS` か `OFFLINE` が現れれば、設計のとおり、属性で見分ける。 現れなければ、H のアイコンの扱いは働かないため、設計を見直す（再解析のタグを見せる設定、または判定の方法の変更）
- `--probe-icon` で属性が変われば、パスごとのアイコンの取得がダウンロードを起こすため、設計のとおり、内容がローカルにないファイルを拡張子ごとにする必要がある。 変わらなければ、H のアイコンの扱いは、念のための対策として残す


## 結果の反映先

- `index` と `ui` の設計の「実機で未確認の事項」
