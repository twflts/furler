# PoC-14 アイコンの種類の判定

## 目的

アイコンが拡張子の関連付けだけで決まる種類（拡張子ごとに 1 回、ファイルを読まずに取得してよい種類）の判定が、実機の関連付けで正しいことを確かめる。 判定を誤ると、ファイルごとのアイコンを持つ種類が、汎用のアイコンで表示される。 判定の規則は `docs/specs/ui/design.md` の「要件 3.14、3.15: アイコンの添字の取得」にある。


## 検証する要件と未決事項

- 要件: `ui/3.14`
- 未決事項:
    - `PerType` と判定した種類に、パスごとの添字と食い違うファイルがないか
    - `AssocQueryStringW` の「関連付けがない」場合の HRESULT の値
    - `ASSOCSTR_PROGID` が、利用者の既定のアプリの選択を反映するか（食い違いの有無で、間接に確かめる）


## 方法

`poc-iconkind.exe`（`poc/crates/poc-win/src/iconkind.rs`）は、製品の規則（`furler-core` の `icon_key`、`classify_type`、`lookup_status`）をそのまま使う。

1. 指定したフォルダーの下のファイルを走査する（根ごとに `--max` 件まで。 既定 5000）
2. 各ファイルで、パスごとの `SHGetFileInfoW`（`SHGFI_SYSICONINDEX`）の添字を得る（現在の製品の取得の方法）
3. 拡張子ごとに 1 回、製品の設計の手順（`DefaultIcon` の `%1`、ProgID などの下の `IconHandler`）で判定し、拡張子での添字（`SHGFI_USEFILEATTRIBUTES`）を得る
4. `PerType` の種類で、2 と 3 の添字が異なるファイルを、食い違いとして記録する
5. `PerPath` の種類で、2 と 3 の添字が同じだったファイルの数も記録する（保守的な判定で、ディスクの読み取りを省けなかった分の目安）


## 手順

1. PoC をビルドする: `powershell -ExecutionPolicy Bypass -File build\poc_run.ps1 -SkipTests`
2. プロジェクトのルートで実行する（引数なしで、Program Files、スタート メニュー、デスクトップ、ドキュメント、ダウンロードを走査する。 数分かかる）

    ```
    dist\bin\poc\poc-iconkind.exe --out dist\verify\poc\poc14
    ```

3. Furler のインデックスの対象のフォルダーがほかにあれば、それを引数に加えて実行してもよい（根を指定すると、既定の根は使わない）

    ```
    dist\bin\poc\poc-iconkind.exe --out dist\verify\poc\poc14 "D:\Tools" "C:\Program Files"
    ```

4. 「実行した」と Claude に知らせる。 Claude は、`summary.txt`、`exts.csv`、`mismatches.csv` を読む


## 出力

- `summary.txt`: ファイルの数、拡張子の数（`PerType`、`PerPath`）、食い違いの数、パスごとの問い合わせと拡張子ごとの判定の時間、`AssocQueryStringW` の失敗の HRESULT の一覧
- `exts.csv`: 拡張子ごとの判定、ファイルの数、食い違いの数、`DefaultIcon` の値、ProgID、ハンドラーの有無、判定の時間
- `mismatches.csv`: 食い違ったファイル（拡張子ごとに 20 件まで。 パスを含む）


## 判定の基準

- `PerType` の種類の食い違いが 0 件なら、判定の規則を採る
- 食い違いがあれば、その拡張子の `DefaultIcon`、ProgID、ハンドラーから原因を調べ、規則（`ui/iconkind.rs`）を直してから、製品の実装（タスク 9.7）に進む


## 結果の反映先

- `docs/specs/ui/design.md` の「要件 3.14、3.15: アイコンの添字の取得」の「実機で未確認の事項」
