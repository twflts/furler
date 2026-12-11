# PoC-13 アイコンの縮小の方式

## 目的

アイコンを、システムのイメージ リストにない大きさ（150 % の 36 画素など）で描くときの、縮小の方式を決める。 現在の製品の方式（`DrawIconEx` による縮小）は、縁が粗い（`ui` の要件 11.4 の実機の確認の C1）。 候補の方式の画質と、1 回の描画の時間を比べる。


## 検証する要件と未決事項

- 要件: `ui/11.4`（縦横比を保ち、縮小して描く）、`ui/3.2`（入力を妨げない）
- 未決事項: 製品で使う縮小の方式（案 A、案 C、WIC のいずれか）と、縮小した画像の保持の要否


## 比べる方式

| 名前          | 方式                                                                                  |
|---------------|---------------------------------------------------------------------------------------|
| `drawiconex`  | 現在の製品。 `ImageList_GetIcon` で取り出し、`DrawIconEx` で縮小する                  |
| `ild_scale`   | 案 C。 `ImageList_DrawIndirect` に `ILD_SCALE`（プロセスの comctl32。 v6 の指定なし） |
| `iimagelist`  | 案 C の変形。 イメージ リスト自身の `IImageList::Draw` に `ILD_SCALE`                 |
| `area`        | 案 A。 画素を面積平均で縮小し、`AlphaBlend` で描く。 描くたびに縮小する               |
| `area_cached` | 案 A で、縮小した画像を保持し、`AlphaBlend` だけを行う                                |
| `wic_fant`    | 一般的な方法。 WIC で事前乗算にし、`IWICBitmapScaler` の Fant で縮小する              |
| `wic_hqcubic` | 同じく、HighQualityCubic で縮小する（Windows 10 以降）                                |


## 対象と前提

- ツール: `poc-iconscale.exe`（`poc/crates/poc-win/src/iconscale.rs`）と、`poc-bench iconscale`（縮小の計算だけの時間。 Linux で測った）
- 描く大きさ: 20、24、30、36、40、56 画素（既定）。 元の画像は、描く大きさ以上で最も小さいシステムのイメージ リスト
- アイコン: 既定は Windows の標準のファイル 8 個。 引数に、粗く見えたアイコンのファイル（KeePass、foobar2000）を加える
- DPI: 製品と同じく Per-Monitor v2 で動く。 システムのイメージ リストの大きさは、`summary.txt` に出る


## 手順

1. PoC をビルドする: `powershell -ExecutionPolicy Bypass -File build\poc_run.ps1 -SkipTests`（`poc/target` を削除したため、初回は依存の取得とビルドに時間がかかる）
2. プロジェクトのルートで、粗く見えたアイコンのファイルを引数にして実行する。 表示倍率 100 % と 150 % で 1 回ずつ、出力先を分ける

    ```
    dist\bin\poc\poc-iconscale.exe --out dist\verify\poc\poc13_150 "C:\Program Files\KeePass Password Safe 2\KeePass.exe" "C:\Program Files (x86)\foobar2000\foobar2000.exe" C:\Windows\explorer.exe C:\Windows\System32\notepad.exe C:\Windows\System32\cmd.exe
    ```

3. 出力の `size_36_x3.bmp` などを開き、方式ごとの行（白と暗い背景）で、縁の滑らかさを比べる。 等倍の `size_36.bmp` でも見る
4. 「実行した」と Claude に知らせる。 Claude は、`timing.csv` と `summary.txt` と BMP を読み、比較をまとめる


## 測定項目

- 画質: 縁の階段（ガタつき）、にじみ、透過の縁の色（白や黒の縁取り）、細い線の消失
- 時間: 1 回の描画のマイクロ秒（`timing.csv`。 アイコンの取得、縮小、描画を含む）
- 縮小の計算だけの時間（`poc-bench iconscale`。 Linux、Ryzen 9 9950X の測定）: 48 画素から 36 画素で約 12 マイクロ秒、256 画素から 56 画素で約 105 マイクロ秒


## 判定の基準（案）

- 画質: `area` が、`wic_fant` と同等で、`drawiconex` より滑らかなら、案 A を採る。 `ild_scale` か `iimagelist` が同等なら、変更の小さい案 C を採る
- 時間: 一覧の 30 行を描く時間が 3 ミリ秒以下（1 回の描画が 100 マイクロ秒以下）。 超える方式は、縮小した画像の保持（`area_cached`）を前提にする


## 結果の反映先

- `docs/specs/ui/design.md` の要件 11 の節（アイコンの取得と描画）
