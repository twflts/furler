# Furler のリポジトリ構成

作成日: 2026-11-10 JST


## 概要

Furler は、仮想ワークスペースに 4 つの crate を置く。 OS 非依存のコア（`furler-core`）、Win32 層（`furler-win`）、アプリのバイナリ（`furler`）、診断ツール（`furler-tools`）である。
依存の向きは「`furler` → `furler-win` → `furler-core`」と「`furler-tools` → `furler-win`、`furler-core`」で、コアは `unsafe` を使わず、Windows 以外の OS でもビルドとテストができる。
本構成は、ユーザが承認した。


## 範囲

対象: リポジトリのディレクトリ構成、crate の責務と依存、品質ゲートの方針。
対象外: 各 crate 内部のモジュール設計（基本設計で定める）、CI の詳細な設定、Git の初期化（ソースがある程度できてから行う）。


## ディレクトリ構成

```text
furler/
├── Cargo.toml              仮想ワークスペース（[workspace.package/dependencies/lints]）
├── Cargo.lock              コミットする
├── rust-toolchain.toml     Rust の版を固定する
├── rustfmt.toml
├── .cargo/config.toml      Windows ターゲットのリンカー（静的リンクの指定はない）
├── LICENSE                 MIT
├── .gitignore              Git の管理から除くもの（下記）
├── README.md               利用者向けの説明（英語）。 日本語は README_ja.md
├── README_ja.md
├── crates/
│   ├── furler-core/        OS 非依存のコア（unsafe 禁止）
│   ├── furler-win/         Win32 層（unsafe を集約。windows-sys を使う）
│   ├── furler-tools/       診断ツール（furler-inspect、furler-report。 配布物の tools/ に入る。 OS を呼ぶ収集は、バイナリだけ）
│   └── furler/             バイナリ（build.rs、マニフェスト、アイコン）
│       └── res/            furler.manifest、furler.ico（リソース スクリプトは、build.rs が OUT_DIR に生成する）
├── build/                  Podman のビルド環境（Containerfile、スクリプト、手順）。 licenses/ はランタイムのライセンスの原文
├── docs/                   設計書、調査レポート（technical_research_report.md、research/）、実機の確認の手順書（verification/。 検証区分は README.md）
├── deny.toml               ライセンスと供給網の検査（`build/podman_build.sh audit`）
├── CHANGELOG.md            公開の時点で追加する
└── .github/workflows/      CI（Git 初期化の後に追加する）
```

`.gitignore` は、次のものを Git の管理から除く。

- ビルドの成果物: `target/`、`poc/target/`、`poc/target-static/`、`dist/`、`mutants.out/`、Python のキャッシュ、`*.rs.bk`
- `tmp/`: 実機の確認の設定とスクリーンショット（利用者の環境のパスを含む）
- 作業の記録: `.claude/`（全体）、`project.altodo`、`project_done.altodo`、`bug_reports/`
- 秘密情報と、エディターと OS の生成物: `.env*`、`*.pem`、`*.key`、`*.pfx`、`.mcp.json`、`.vscode/`、`.idea/`、スワップ ファイル、`.DS_Store`、`Thumbs.db`、`desktop.ini`

`CLAUDE.md`（Claude Code への指示）と、開発ツールの設定とファイル（`.claude/` の全体、`docs/settings/`）は含めない。 ディレクトリの名前に依存する記述は置かない（ルートの名前は `furler` を想定する）。


## crate の責務

### furler-core

OS 非依存の部品である。 次の責務を持つ。

- 変更イベントの型（追加・削除・変更・名前変更・要再走査）。
- インデックスの定義と作成（パターンで対象のリストを作り、除外のパターンで除外してから登録する）、複数のインデックスの保持、イベントの反映。索引は、ファイル名の文字列を連続して持つ。
- 検索（半角スペース区切りの AND、文字としての部分一致、前回結果からの絞り込み）と、実行履歴による順位付け。
- スナップショットの直列化と検証。
- 設定（インデックスの定義、キー割り当て、外部アプリケーション）のモデルと解釈、およびパスのパターン（ワイルドカードと正規表現）の照合。

`#![forbid(unsafe_code)]` を指定し、OS の API を呼ばない。 Linux のコンテナで、`cargo test` により単体テストできる。


### furler-win

Windows の API を呼ぶ層である。 次の責務を持つ。

- 変更の検知（`ReadDirectoryChangesW`）と、ディレクトリの列挙（`FindFirstFileExW`）。出力は、コアの変更イベントにそろえる。
- ホットキー、入力ウィンドウ、候補リストの描画、アイコン取得、アプリの起動。
- `unsafe` はこの層に集約し、各 `unsafe` ブロックに `// SAFETY:` コメントを付ける。

Windows 以外では、空またはスタブとし、`cargo test --workspace` が Linux で通るようにする。


### furler-tools

診断ツールの crate である。 利用者の環境の調査に使う実行ファイルを置き、配布物の `tools/` に入れる。 次の責務を持つ。

- 保存ファイル（履歴、スナップショット、設定）の表示（`furler-inspect`）。 形式を読む処理は、コアの関数を使う。
- 状態のレポート（`furler-report`）。 利用者の情報を伏せて出力する。 OS を呼ぶ収集は、Win32 層を使う。

製品のバイナリ（`furler`）は、この crate に依存しない。


### furler

`#![windows_subsystem = "windows"]` を指定したバイナリである。 コアと Win32 層を組み合わせ、起動処理とメッセージ ループを持つ。
`build.rs` で、マニフェストとリソース（アイコン、バージョン情報）を埋め込む。


## 決定と理由

1. 仮想ワークスペースにする。 主となる crate がなく、4 つの crate を `crates/` に並べるため。 `resolver` は明示し、edition 2024 に合わせて `"3"` を指定する。 [^1]
2. コアと Win32 層を、別の crate に分ける。 コンテナ（Linux）でコアを単体テストするため。 コアに OS の API を呼ばせないことを、依存関係で強制できる。
3. `windows-sys` は Win32 層の `[target.'cfg(windows)'.dependencies]` に閉じる。 コアとバイナリが Windows の API に直接依存しないようにするため。
4. 設定は `[workspace.package]`・`[workspace.dependencies]`・`[workspace.lints]` に集約する。 版とライセンスと lint の定義を 1 か所にするため。
5. lint は、コアに `unsafe_code = "forbid"`、Win32 層に `unsafe_op_in_unsafe_fn` と clippy の `undocumented_unsafe_blocks` を適用する。 `unsafe` の範囲と根拠を、コードで追えるようにするため。
6. `Cargo.lock` はコミットする。 バイナリの再現性のため。 公式の FAQ は、コミットの要否をパッケージの事情に委ねている。 [^2]
7. マニフェストの `requestedExecutionLevel` は `asInvoker` にする。 管理者権限なしで動かす方針のため。
8. ビルド環境は `build/` の Podman コンテナにする。 ホストの環境を汚さないため。


## 検討した代替案

- ルートにバイナリを置く構成: 主となる crate が 1 つなら簡潔だが、コアを別の crate にする方針と合わない。
- コアと Win32 層を 1 つの crate にして、モジュールで分ける: `cfg(windows)` で囲んでも、非 Windows のビルドで依存の混入を防げない。
- GUI を独立した crate に分ける 4 crate 構成: 責務は明確になるが、crate が増える。 Win32 層が大きくなった時点で分割する。


## 未決事項

1. 静的リンクの要否（`-C target-feature=+crt-static`）。 リリースのビルドは、現在、指定していない。 `build/toolchain_check.sh` の実測結果で決める。
2. CI の導入時期。 Git の初期化の後を想定する。


## 決定済みの事項

1. マニフェストとアイコンの埋め込みには、`embed-resource` を使う（MIT。 `crates/furler/build.rs`）。
2. 最低サポートの Rust の版は 1.99（`rust-version`。 正本は `build/Containerfile`。 `scripts/check_rust_version.py` で一致を確かめる）。
3. コアでのパスの表現は UTF-8 とする。 孤立したサロゲートを含む名前は、置換し、元の UTF-16 を側表に持つ（`index` の設計）。
4. ビルド補助は、`xtask`、`justfile`、`Makefile` を使わず、`build/` の bash と PowerShell のスクリプトにする。
5. `deny.toml` は導入済み。


## 参照

- `build/README.md`: ビルド環境の確認手順。


## 参考文献

[^1]: The Cargo Book. 「Workspaces」. 2026-11-10 JST 取得. https://doc.rust-lang.org/cargo/reference/workspaces.html
[^2]: The Cargo Book. 「FAQ」. 2026-11-10 JST 取得. https://doc.rust-lang.org/cargo/faq.html
