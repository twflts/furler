# Furler のビルド環境（Podman）

Linux 上の Podman コンテナで、Windows 向けの実行ファイル（`x86_64-pc-windows-gnu`）をクロスコンパイルするための定義と手順である。
Rust と mingw-w64 はコンテナの中にだけ入り、ホストの環境には何も導入しない。

`crates/` の Furler 本体（`furler.exe`）のビルド、試験、配布物の作成も、このコンテナで行う。 Windows では PowerShell の `build\build_run.ps1` から、Linux シェルでは `build/podman_build.sh` から実行する。
`Containerfile` は、利用者の Windows 11（Podman 6.1.4）で、イメージの作成と PoC のビルドが成功した（PowerShell の `build\poc_run.ps1` 経由）。 `podman_build.sh` の `image`、`check`、`clean` は、実行して確認していない。 下記の手順は、WSL2 などの Linux シェルで確認する。


## リリースの作成（配布用の zip）

配布物は `dist\release\Furler-<版>.zip` である。 Windows 11 と Podman（`podman machine` が起動済み）があれば、`build\build_run.ps1` で作れる。 Rust は、ホストに導入しなくてよい。 zip を作る段階は、`Release`（`furler.exe` と診断ツールのビルド）と `Package`（zip の作成と検査）の 2 つである。


### 手順

1. 版を決める。 版は、ルートの `Cargo.toml` の `[workspace.package]` の `version` である。 変えない場合は、手順 2 へ進む。
    - 版を変える場合は、`Cargo.toml` を直した後、`Cargo.lock` の版も更新する。 ビルドは `--locked` で実行するため、更新しないと失敗する
    - 更新は、Rust がある環境（Claude のコンテナなど）で `cargo update --workspace` を実行し、`cargo test --workspace --locked` が通ることを確かめる
2. Furler を終了する（通知領域のアイコンから「終了」）。 起動中は、`dist\bin\furler.exe` を上書きできない。
3. プロジェクトのルートで、zip を作る。 次の 2 通りがある。

    ```powershell
    # 公開の前の標準（試験、検査も含め、すべて実行する）
    powershell -ExecutionPolicy Bypass -File build\build_run.ps1

    # zip だけを作る（試験と検査を、すでに通している場合）
    powershell -ExecutionPolicy Bypass -File build\build_run.ps1 -Step Release,Package
    ```

    - 前者（`All`）は、イメージの作成（作成済みなら省略）、試験、ARM64 の型検査、脆弱性とライセンスの検査、リリース ビルド、確認用の補助プログラム、zip の作成と検査を、順に実行する
    - 後者は、`Release` と `Package` だけを実行する。 どちらも、`dist\release\Furler-<版>.zip` が同じ内容で作られる。 先頭の段階が `Image` と `Clean` 以外のとき、`build_run.ps1` が `Image` を先頭に足し、イメージがなければ作る（作成済みなら省略する）。 `podman_build.sh` は足さないため、初回、または `podman image rm` の後は、先に `bash build/podman_build.sh image` を実行する
    - 失敗した段階で止まり、ログの場所を表示する。 `build\Containerfile` を変えた後は、`-RebuildImage` を付ける（`Image` を含む指定のとき）
4. 成果物と、zip のハッシュを確認する。 `<版>` は、手順 1 の版に置き換える。

    ```powershell
    Get-ChildItem dist\release
    Get-FileHash dist\release\Furler-<版>.zip -Algorithm SHA256
    ```

    zip の中は、`Furler\` の下の 5 ファイル（`furler.exe`、`LICENSE`、`THIRD_PARTY_LICENSES.txt`、`README.md`（英語）、`README_ja.md`（日本語））と、`Furler\tools\` の診断ツール 3 つ（`furler-inspect.exe`、`furler-report.exe`、`furler-hooktrace.exe`）である。 古い版の zip は、`dist\release` に残るため、更新日時と版を確かめる。
5. 展開した状態で起動を確かめる。

    ```powershell
    Expand-Archive dist\release\Furler-<版>.zip -DestinationPath $env:TEMP\furler-release -Force
    & "$env:TEMP\furler-release\Furler\furler.exe"
    ```

    ウィンドウが表示され、検索できることを確かめる。 確認の後は、Furler を終了し、`$env:TEMP\furler-release` を削除する。 起動した Furler は、通常と同じ保存先（`%APPDATA%\Furler`、`%LOCALAPPDATA%\Furler`）を使う。
6. 実機の確認を行う。 `tests\gui\verify_*.ps1` は、`dist\bin\furler.exe`（zip に入れたものと同じ実行ファイル）を使う。 手順は `tests\gui\README.md` を参照する。

Linux のシェル（WSL2 など）では、`bash build/podman_build.sh` の `image`、`test`、`check-arm64`、`audit`、`release`、`testtools`、`package` を、順に実行する（zip だけなら、`image`（未作成のとき）、`release`、`package`）。


### 配布の前の注意

- 実行ファイルは署名していない。 利用者の環境で警告が出ることを、配布の案内と README に書く
- zip の検査は、構成、`furler.exe` と `tools\` の実行ファイルが取り込む DLL、`README.md` と `README_ja.md` の必須の項目だけを確かめる。 動作は、手順 5 と 6 で確かめる
- 版の表記は、zip が `Cargo.toml` の `version`（例: `0.1.0`）、Git のタグは、公開の際に決める。 0.1 は、タグ `0.1` と zip の版 `0.1.0` が食い違った。 0.1.1 以降は、タグを `Cargo.toml` の版に合わせる（`0.1.1`）
- zip は、`dist\release` に作られ、Git の管理の対象外である。 公開するときは、GitHub のリリースに、この zip を添付する
- `build\Containerfile` の `FROM` に、ダイジェスト（`@sha256`）を併記すると、ビルドのスクリプトが版の読み取りに失敗する。 併記する場合は、`podman_build.sh` と `build_run.ps1` を先に直す


## Windows の PowerShell でのビルド（本体）

Windows 11 と Podman（`podman machine` が起動済み）で、WSL なしで、本体をビルドする手順である。 PowerShell から `podman` を直接呼ぶ。 `build\poc_run.ps1` と同じ方式である。

1. 前提を確認する。 通常の PowerShell（管理者でなくてよい）で、次が成功すること。

    ```powershell
    podman --version
    podman info
    ```

    失敗する場合は、`podman machine init` と `podman machine start` を実行する。

2. プロジェクトのルートで、すべての段階を実行する。

    ```powershell
    powershell -ExecutionPolicy Bypass -File build\build_run.ps1
    ```

    `-Step` を省略すると `All` になり、`Image`（作成済みなら省略）、`Test`、`Arm64`、`Audit`、`Release`、`TestTools`、`Package` を順に実行する。 失敗した段階で止まり、`dist\logs\<段階>_latest.log` の場所を表示する。 初回は、イメージの作成と依存の取得のため、数十分かかる場合がある。 2 回目以降は、`dist\cargo-home` に取得済みの依存を再利用する。

3. 段階を絞る場合は、`-Step` を指定する（カンマ区切りで複数指定できる）。

    ```powershell
    powershell -ExecutionPolicy Bypass -File build\build_run.ps1 -Step Test
    powershell -ExecutionPolicy Bypass -File build\build_run.ps1 -Step Release,TestTools
    powershell -ExecutionPolicy Bypass -File build\build_run.ps1 -Step Image -RebuildImage
    ```

    `Release`、`TestTools`、`Package` の前に、`dist\bin` の `furler.exe`、`furler-trace.exe`、`furler-hooktrace.exe` が起動中でないことを確認する。 起動中の場合は、通知領域のアイコンから「終了」を選ぶように表示して、実行を止める（Windows は、実行中のファイルを上書きできず、`cp: cannot create regular file 'dist/bin/furler.exe': Permission denied` で失敗するため）。

4. 成果物を確認する。

    - `dist\bin\furler.exe`: リリースのビルド（x86_64）。 `Release` の後に、大きさと SHA-256 を表示する。
    - `dist\bin\tools\furler-inspect.exe`、`furler-report.exe`、`furler-hooktrace.exe`: 配布する診断ツール（zip の `tools\` に入る）。
    - `dist\bin\test\echoargs.exe`、`dist\bin\test\furler-inspect.exe`、`dist\bin\test\furler-trace.exe`、`dist\bin\test\furler-hooktrace.exe`: 実機の確認用の補助プログラム（配布しない）。 `furler-hooktrace.exe` は、診断用の `furler.exe` で、`hook_keys` のフックと前面化の経過を、`%LOCALAPPDATA%\Furler\hook_trace.log` に追記する（使い方は `docs/verification/hook_trace_runbook.md`）。 `furler-trace.exe` は、計測用の `furler.exe` で、実行すると `%LOCALAPPDATA%\Furler\timing.csv` に、ホットキーの応答、入力から更新まで、起動から検索可能までの時間（マイクロ秒）を追記する。 `furler-inspect.exe` は、スナップショットと履歴の内容を表示する（使い方は、下の「保存ファイルの確認」）。
    - `dist\release\Furler-<版>.zip`: 配布用の zip。 `Package` が、構成、取り込む DLL、2 つの README の必須項目（英語版は英語の語、日本語版は日本語の語）を検査する。
    - `dist\logs\`: 実行ログ。 先頭に実行コマンド、末尾に `# exit: 終了コード` が付く。

5. 実機で確認する（スクリプト、設定の fixture、判定は `tests/gui/`）。 確認用のスクリプト（`tests\gui\verify_*.ps1`）の一覧と、実行の手順、必要な段階（`Release`、`TestTools`、`Package` のどれか）は、`tests\gui\README.md` にある。 手作業の確認は、`tests\gui\verify_gui_checklist.md` の手順で行う。 結果は `dist\verify\` に書く（形式は `tests\gui\verify_template.md`）。 「実行した」と伝えれば、Claude が `dist\logs\` と `dist\verify\` を直接読む。

各段階の内容は、次のとおりである。

| 段階      | 内容                                                                                                             |
|-----------|------------------------------------------------------------------------------------------------------------------|
| Image     | `Containerfile` から、ビルド用イメージを作る                                                                     |
| Test      | `cargo test --workspace`、Windows ターゲットの `clippy --all-targets -D warnings`、`cargo fmt --check`           |
| Arm64     | `aarch64-pc-windows-msvc` の型検査（リンカーなし。 成果物は作らない）                                            |
| Audit     | `cargo-deny`（既知の脆弱性、ライセンス、取得元）                                                                 |
| Release   | `x86_64-pc-windows-gnu` のリリース ビルドを `dist\bin\furler.exe` に、診断ツールを `dist\bin\tools\` に置く      |
| TestTools | `echoargs.exe`、`furler-inspect.exe`、`furler-trace.exe`、`furler-hooktrace.exe` を `dist\bin\test\` に作る      |
| Package   | `THIRD_PARTY_LICENSES.txt` を生成し、zip（`README.md`、`README_ja.md` を含む）を作って検査する（`Release` の後） |

注意:

- `build\*.sh` の改行は LF でなければならない。 Git の `core.autocrlf` で CRLF になると、コンテナの bash が失敗する。 スクリプトが検出して、止まる。
- Windows のドライブ上のプロジェクトをコンテナにマウントするため、ビルドは、Linux 上より遅い場合がある。 遅い場合は、WSL の Linux 側にプロジェクトを複製して、`podman_build.sh` で実行する。
- `Containerfile` を変更した後（`python3` の追加を含む）は、`-Step Image -RebuildImage` を先に実行する。
- コンテナは、`--cap-drop=all`、`--security-opt=no-new-privileges`、`--rm` で実行する。 ネットワークは、依存の取得のため、`Image`、`Test` 以降の段階で使う。
- `build_run.ps1` は、PowerShell のない環境で作った。 Windows での実行（2026-11-16）で、動作を確認している。 不具合があれば、画面の出力と `dist\logs\` を知らせる。


## 前提（Linux シェルでの実行）

- Podman が使える Linux シェル（WSL2 など）。
- インターネット接続（イメージの作成時のみ）。
- プロジェクトのルート（`build/` の 1 つ上）に移動して実行する。

WSL2 では、Windows のドライブ（`/mnt/d` など）上のプロジェクトを、そのまま使える。
ただし、Windows 側のファイルシステム上での入出力は遅くなる場合がある（Microsoft の一般的な案内。Podman 固有の記述は未確認）。 遅い場合は、WSL の Linux 側にプロジェクトを複製して実行する。


## 手順

実行権限が付いていない場合に備え、`bash` を付けて実行する。

1. ビルド用イメージを作成する。

    ```sh
    bash build/podman_build.sh image
    ```

    Rust の公式イメージ（`build/Containerfile` の `FROM` に書いた版。 現在は `rust:1.99.1-trixie`）を取得し、mingw-w64 を追加する。 スクリプトは、イメージ名の版を Containerfile から読む。 版を変えたときは、`python3 scripts/check_rust_version.py` で、`rust-toolchain.toml` と `Cargo.toml` との一致を確かめる。 イメージは大きい（サイズは未確認）。 数分かかる場合がある。

2. 環境を検査する。

    ```sh
    bash build/podman_build.sh check
    ```

    ネットワークを使わないコンテナ内で、使い捨ての crate を、動的 CRT と静的 CRT の 2 通りでビルドする。
    結果は、画面と `dist/logs/check_latest.log` に出力される。 実行ファイルは `dist/bin/hello_dynamic.exe` と `dist/bin/hello_static.exe` に出力される。

3. Windows 上で `dist\bin\hello_dynamic.exe` と `dist\bin\hello_static.exe` を実行し、結果を `dist/verify/` に記録する（形式は `tests/gui/verify_template.md`）。 `hello` と表示されるか、DLL が見つからないエラーが出るかを書く。

4. Claude に「実行した」と伝える。 ログ（`dist/logs/`）は、Claude がファイルから直接読む。 エラーの全文などを貼り付ける必要はない。

検査で確認する項目:

- 版: `rustc`、`cargo`、リンカー（GCC）、`ld`（Binutils）。 Rust は GCC 14.2 以上と Binutils 2.44 以上を要求する。
- 取り込む DLL（`DLL Name` の行）: 静的 CRT の指定で、`libwinpthread-1.dll` などが不要になるか。公式文書では確認できておらず、この検査で実測する。
- 実行ファイルのサイズ: 最小サイズ設定（`opt-level = "z"`、`lto`、`panic = "abort"`、`strip`）での、`std` を使う最小プログラムのサイズ。


## 製品のビルドと配布物（nfr）

`crates/` の製品のビルドと検査は、次の副コマンドで行う（Containerfile を変更したら、先に `image` を再実行する）。 結果は `dist/logs/` に残る。

```sh
bash build/podman_build.sh test          # cargo test、Windows ターゲットの clippy（--all-targets）、cargo fmt --check
bash build/podman_build.sh check-arm64   # ARM64 の型検査
bash build/podman_build.sh audit         # cargo-deny（脆弱性、ライセンス）。 初回はネットワークを使う
bash build/podman_build.sh release       # dist/bin/furler.exe（x86_64 のみ）
bash build/podman_build.sh testtools     # dist/bin/test/ の echoargs.exe、furler-inspect.exe、furler-trace.exe、furler-hooktrace.exe
bash build/podman_build.sh size          # dist/bin/size/ の furler-{base,sym,s,z,mix,mixz}.exe（大きさの調査用。 配布しない）
bash build/podman_build.sh package       # dist/release/Furler-<版>.zip（コンテナ内で、生成と検査まで）
```

配布用の zip は、`release` の後に、`package` で作る（コンテナ内で、次の 2 つを実行する）。 手作業で行う場合は、Python 3.9 以降で実行する。 ただし、`check_licenses.py --notices` は、mingw-w64 の版を確かめるため、ビルドのコンテナの中でだけ成功する。

```sh
python3 scripts/check_licenses.py --notices   # dist/THIRD_PARTY_LICENSES.txt を生成する
python3 scripts/package_release.py            # dist/release/Furler-<版>.zip を作り、検査する
```

`THIRD_PARTY_LICENSES.txt` は、依存のライセンスの後に、`build/licenses/` の原文（Rust の標準ライブラリ、mingw-w64 のランタイムなど、ビルドの道具が実行ファイルに組み込む部品）を続ける。
Rust か mingw-w64 の版が、原文を調べた版（`check_licenses.py` の `TOOLCHAIN_RUST`、`TOOLCHAIN_MINGW`）と異なると、生成は失敗する。 その場合は、組み込まれる部品と原文を調べ直してから、版の定数を変える。

検査の内容は、zip の構成、`furler.exe` と `tools\` の実行ファイルの静的インポートが許可した DLL だけであること、`README.md`（英語）と `README_ja.md`（日本語）の、それぞれの必須 3 項目（スタートアップへの登録、署名のない実行ファイルの警告、NTFS 以外の保証なし）である。 README だけを検査するには、`python3 scripts/check_release.py readme` を使う（両方を検査する）。 zip を展開したフォルダーで `furler.exe` が起動することは、Windows で確認する。


## 保存ファイルの確認

`%LOCALAPPDATA%\Furler\` の `idx_*.snap`（インデックスのスナップショット）と `history.bin`（履歴）は、バイナリである。 `furler-inspect.exe`（`TestTools` で作る）で、内容を表示できる。 ファイルの形式は、`docs/specs/index/design.md` の「Physical Data Model」（スナップショット）と、`docs/specs/history-ranking/design.md` の「codec」（履歴）に定めてある。
実行中の Furler が保存し直すため、ファイルを別の場所に複製してから読む。 読み取りだけを行い、ファイルを書き換えない。

```powershell
Copy-Item $env:LOCALAPPDATA\Furler\* .\tmp\
dist\bin\test\furler-inspect.exe tmp\history.bin
dist\bin\test\furler-inspect.exe tmp\idx_<16 桁>.snap --top-dirs --ext --limit 20
dist\bin\test\furler-inspect.exe tmp\idx_<16 桁>.snap --find lightroom --out tmp\result.txt
```

オプションは `--help` で一覧できる（`--list`、`--find`、`--dirs`、`--top-dirs`、`--ext`、`--limit`、`--out`）。 日本語がコンソールで化ける場合は、`--out` で UTF-8 のファイルに書く。 Linux では、`cargo run -p furler-tools --bin furler-inspect -- <ファイル>` でも実行できる。


## 出力先（dist/）

利用者の操作の結果は、すべて `dist/` に置く。 Claude は、利用者から「実行した」と伝えられた後、ここからファイルを直接読む。
`dist/` はプロジェクトの直下にあり、Windows 側とコンテナの両方から見える。 `.gitignore` の対象である（Git で管理しない）。

```text
dist/
├── bin/      ビルドの成果物（*.exe）
├── logs/     スクリプトの実行ログ
│   ├── <名前>_<yyyymmdd_hhmmss>.log   実行ごとの完全なログ
│   └── <名前>_latest.log              最新の実行のコピー
└── verify/   Windows 実機での検証記録（利用者が作成）
    └── <yyyymmdd_hhmmss>_<対象>.md    形式は tests/gui/verify_template.md
```

1. ログは、`build/podman_build.sh` が自動で残す。 先頭に実行したコマンドと開始時刻、末尾に `# exit: 終了コード` が付く。 `<名前>` は、`image`、`check`、`poc`、`test`、`release`、`check-arm64`、`audit`、`testtools`、`size`、`package`、`clean` である。
2. 実行ファイルは、コンテナの中から `dist/bin/` に出力される。
3. 検証記録は、利用者が `tests/gui/verify_template.md` を複製して書く。 受け入れ基準の ID ごとに、合格・不合格・未実施を書く。
4. 画面のスクリーンショットやアプリのログは、`dist/verify/` に置き、検証記録から参照する。 アプリのログの出力先は、仕様と設計の段階で定める。


## 後片付け

ビルド用イメージを削除する。

```sh
bash build/podman_build.sh clean
```

`dist/` は成果物と記録のため、削除しない。 不要になったら、利用者が削除する。
Podman が取得した元のイメージ（`docker.io/library/rust`）が残る場合は、`podman images` で確認して削除する。


## セキュリティ上の設定

検査用のコンテナは、次の設定で実行する。

- `--network=none`: ネットワークに接続しない。
- `--cap-drop=all`: すべての Linux ケーパビリティを外す。
- `--security-opt=no-new-privileges`: 実行中に権限が増えないようにする。
- `--rm`: 終了後にコンテナを削除する。

rootless の Podman では、コンテナ内の root は、ホストの一般ユーザに対応する。 `dist/` に作られるファイルの所有者は、ホストの利用者になる（Podman の既定の挙動。WSL2 では未確認）。


## 既知の制約

- 検査は、Windows バイナリを実行しない。 取り込む DLL とサイズは確認できるが、動作は Windows 上で確認する必要がある。
- イメージのダイジェスト固定（`@sha256:...`）は、未実施である。
- 公式ドキュメントでは、`x86_64-pc-windows-gnu` はメンテナ不在で、将来降格される可能性があると記載されている。 [^1]


## 参考文献

[^1]: The Rust Project. 「x86_64-pc-windows-gnu」. 2026-11-10 JST 取得. https://doc.rust-lang.org/rustc/platform-support/windows-gnu.html
