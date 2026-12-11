# PoC-08 チェックシート（実行と引数の引用）

通常は、`poc\tests\manual_quick.ps1`（約 15 分、記入不要）を使う。 本書は、項目を網羅するための詳細版で、必要な項目だけを参照する（`docs/poc/poc_manual_quick.md`）。


記入して `dist/verify/poc/<日時>_poc08_sheet.md` に置く。 `poc-results` の出力も同じ場所に置く。


## 実行するコマンド

プロジェクトのルート（`Cargo.toml` のあるフォルダー）で、管理者権限のない通常の PowerShell を開いて実行する。 先に `build\poc_run.ps1 -SkipTests` でビルド済みであること（成果物は `dist\bin\poc`）。

```powershell
# 自動の部分（A30〜A35）と、関連付けの実行の案内
powershell -ExecutionPolicy Bypass -File poc\tests\poc08_exec.ps1 -Interactive

# 個別の実行（手動）。dist\bin\poc に移動してから行う
cd dist\bin\poc
.\poc-exec.exe assoc "C:\Windows\notepad.exe"
.\poc-exec.exe assoc "<試すファイルのパス>"          # .txt、.pdf、.png、.lnk など
.\poc-exec.exe runmode "notepad a.txt"               # 実際に実行する（--dry を付けると実行しない）
.\poc-exec.exe elevate --target "<昇格が必要な実行ファイル>" --verb runas
.\poc-exec.exe quote                                 # 引数の引用（5 経路）
fsutil 8dot3name query C:                             # 短い名前（8.3）の生成の状態（管理者権限が要る場合がある）
```

- `assoc` は、起動したアプリケーションが前面に出たかを、結果の表の「前面に出たか」で記録する。 目視でも確認する
- 結果は、`dist\bin\poc\poc-results\poc08_*.md` と、`dist\verify\poc\<日時>_<Tag>_poc08\` にある


## 環境

- 実施日時:
- Windows の版:
- 実行ユーザの権限:
- 短い名前（8.3）の生成（有効 / 無効）。 `fsutil 8dot3name query C:` の結果:


## 関連付け

`poc-exec assoc` の結果を書く（成否 / 戻り値 / エラー コード / 前面に出たか）。

1. .txt:
2. .pdf:
3. .png:
4. .exe:
5. .lnk:
6. .url:
7. .bat と .cmd:
8. .ps1:
9. .msi:
10. 拡張子なし:
11. 関連付けなし:
12. フォルダー:
13. ドライブのルート:
14. 存在しないパス:
15. 260 文字を超えるパス（マニフェストなし / あり）:


## 引数の引用

`poc-exec quote` の結果の要約を書く（一致数 / 全事例数）。

1. CreateProcessW:
2. ShellExecuteExW:
3. .bat 経由（一致しなかった文字の一覧）:


## 実行モード

Furler の分割と、Windows の「ファイル名を指定して実行」（Win+R）の結果を比べる。 差があるものに印を付ける。

1. notepad:
2. notepad a.txt:
3. "C:\Program Files\x\y.exe" arg:
4. 引用符のない空白を含むパス:
5. %USERPROFILE%:
6. https://example.com:
7. mailto:
8. ms-settings:
9. shell:startup:
10. UNC パス:
11. 存在しない入力:


## パス

1. `..`、`/`、重複した区切りの正準化:
2. 短い名前の展開（できた / できない）:
3. ジャンクション経由のパス:
4. 異なる表記による除外の迂回（できた / できない）:


## 昇格と失敗

1. 昇格が必要な実行ファイル: 確認の表示 / 取り消しの戻り値:
2. 存在しない、アクセス権がない、使用中のファイルのエラー コード:
3. 利用者向けの文言の案:


## 総合

- `cmd.exe` で拒否する文字の一覧:
- 要件に差を明記すべき項目:
- 気付いたこと:
