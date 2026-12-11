# 診断ツールの実機の確認の手順（nfr 10.4〜10.7）

配布物の `tools` フォルダーの 3 つの実行ファイルが、Windows 実機で動くことを確認する手順である。 コマンド プロンプトまたは PowerShell で実行する。 結果は、各手順の期待と照合し、不一致の内容を伝える。


`tests\gui\verify_tools.ps1` が、この手順の T1 から T10 を自動で行う（`tests\gui\README.md` の「診断ツール」）。 本書は、手作業で確認する場合の手順である。


## 準備

1. 通知領域のアイコンから、`furler.exe` を終了する
2. `build\build_run.ps1 -Step Release,Package` を実行する。 `dist\logs\release_latest.log` と `dist\logs\package_latest.log` の末尾の `# exit:` が 0 であることを確認する
    - 期待: `release_latest.log` に、`tools/furler-inspect.exe`、`tools/furler-report.exe`、`tools/furler-hooktrace.exe` の `x86-64` の行がある。 `package_latest.log` に、`OK [zip]` がある
3. `dist\release\Furler-<版>.zip` を、任意のフォルダーに展開する。 以降、展開先の `Furler\` で実行する
4. `Furler\furler.exe` を起動し、呼び出しキーでウィンドウを開き、何か実行して、閉じる。 そのまま常駐させる


## 確認

- T1（nfr 10.4）: `Furler\tools` に、`furler-inspect.exe`、`furler-report.exe`、`furler-hooktrace.exe` がある。 DLL がない
- T2（nfr 10.6）: `Furler\tools\furler-report.exe --out report.txt` を実行する
    - 期待: 終了コードが 0。 `report.txt` に、`## 環境`、`## 設定`、`## 保存ファイル`、`## ログ（furler.log）`、`## 確認が要る点` がある。 「Furler: 起動中」と書かれ、OS のビルドが実機と一致する。 保存ファイルに、`history.bin` と `idx_*.snap` があり、「検証に成功」と書かれる
- T3（nfr 10.7）: `report.txt` を開く
    - 期待: ユーザー名、コンピューター名が、含まれない（検索して確認する）。 パスは `%USERPROFILE%`、`%APPDATA%`、`%LOCALAPPDATA%` で始まる。 インデックスの項目のパスと、履歴のパスは、含まれない
- T4（nfr 10.7）: `furler-report.exe --full --out report_full.txt` を実行する
    - 期待: 履歴のパスが、20 件まで含まれる。 ユーザー名、コンピューター名は、含まれない
- T5（nfr 10.6）: `furler-report.exe --no-log` を実行する
    - 期待: 標準出力に出る。 ログの節が「含めない、またはファイルがない」である
- T6（保存先の保護）: `furler-report.exe --out %LOCALAPPDATA%\Furler\furler.log` を実行する
    - 期待: 「保存先のフォルダーの中は指定できない」のエラーで、終了コードが 1。 `furler.log` が書き換わらない
- T7（nfr 10.5）: `furler-inspect.exe` を、引数なしで実行する
    - 期待: `history.bin` と `idx_*.snap` が、一覧に出る。 「検証に成功」と書かれる
- T8（nfr 10.5）: `furler-inspect.exe %LOCALAPPDATA%\Furler\history.bin` と、`furler-inspect.exe %LOCALAPPDATA%\Furler\idx_<16 桁>.snap --top-dirs --limit 5` を実行する
    - 期待: 履歴は、実行回数と最終実行日時の一覧。 スナップショットは、ヘッダーと検証の結果と、項目の多いディレクトリ
- T9（読み取りのみ）: T2 から T8 の前後で、`%LOCALAPPDATA%\Furler` と `%APPDATA%\Furler` の、ファイルの更新日時が変わっていない（`furler.exe` の保存による更新を除く）
- T10（診断ビルド）: `furler.exe` を終了し、`furler-hooktrace.exe` を起動する。 呼び出しキーを 1 回押して、`%LOCALAPPDATA%\Furler\hook_trace.log` が追記されることを確認する。 終了する
