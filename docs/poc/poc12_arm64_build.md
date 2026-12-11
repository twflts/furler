# PoC-12 ARM64 のビルド

## 目的

ARM64 向けにコンパイルできる状態が保たれていることを、型検査で確かめる。 Linux のコンテナから ARM64 のバイナリを作る経路を、ARM64 のリリースを決める時点で確かめるための手順を定める。


## 検証する要件と未決事項

- 要件: `nfr/9.1`、`nfr/9.2`
- 未決事項: ARM64 のビルド経路（`aarch64-pc-windows-gnullvm` と llvm-mingw、または `aarch64-pc-windows-msvc` と `cargo-xwin`）、`windows-sys` が ARM64 のコンパイルを妨げる条件の有無


## 対象と前提

- 手順 1〜2 は、Claude がコンテナで実行する。 Rust 公式の `aarch64-pc-windows-gnullvm` の標準ライブラリを導入する（Rust の構成要素で、`rustup target add` による）
- 手順 3 以降は、ARM64 のリリースを決める時点で、利用者の了承を得てから行う。 外部のツール（llvm-mingw、`cargo-xwin`）の導入と、Microsoft のライセンスへの同意が要るため


## 手順

1. PoC のワークスペースに対し、`cargo check --target aarch64-pc-windows-gnullvm` を実行し、成功することを確かめる。 `x86_64-pc-windows-gnu` の型検査と結果を比べる
2. 失敗した場合は、原因（`windows-sys` の型、`cfg(target_arch)` の分岐、`memchr` など）を特定する
3. （後日）llvm-mingw を含むコンテナで、`aarch64-pc-windows-gnullvm` のバイナリをビルドし、ARM64 の Windows で起動を確かめる
4. （後日）`cargo-xwin` で `aarch64-pc-windows-msvc` をビルドし、手順 3 と比べる


## 測定項目

- 型検査の成否と、失敗した場合のエラー
- 後日の手順では、ビルドの成否、起動の可否、実行ファイルの大きさ


## 判定の基準（案）

- 型検査が成功する: `nfr/9.1` を満たす
- 失敗する: 原因をコードの移植性の問題として修正する。 PoC のコードだけの問題か、製品の方針の問題かを分けて記録する


## 結果の記録と反映

- 出力: `dist/verify/poc/<日時>_poc12_<ホスト名>.md`
- 反映先: `nfr/9.1` の検証方法、移植性の方針（`docs/steering/tech.md`）


## 実行者と環境

手順 1〜2 は Claude がコンテナで実行する。 手順 3 以降は、利用者の了承の後に行う。
