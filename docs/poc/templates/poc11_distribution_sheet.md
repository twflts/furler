# PoC-11 チェックシート（配布と実行制限）

通常は、`poc\tests\manual_quick.ps1`（約 15 分、記入不要）を使う。 本書は、項目を網羅するための詳細版で、必要な項目だけを参照する（`docs/poc/poc_manual_quick.md`）。


記入して `dist/verify/poc/<日時>_poc11_sheet.md` に置く。 実施できない構成は「未実施」と書く。 保護機能の設定を変える操作は、元に戻せない場合があるため、行う前に確認する。


## 実行するコマンド

プロジェクトのルート（`Cargo.toml` のあるフォルダー）で、管理者権限のない通常の PowerShell を開いて実行する。 先に `build\poc_run.ps1 -SkipTests` でビルド済みであること（成果物は `dist\bin\poc`）。

```powershell
# 配布物の zip を作る
Compress-Archive -Path dist\bin\poc\footprint\base.exe, dist\bin\poc\poc-window.exe -DestinationPath "$env:TEMP\furler_poc.zip" -Force

# ダウンロードした印（Mark of the Web）を確認する。ブラウザーでダウンロードした zip と、展開した実行ファイルで行う
Get-Content -LiteralPath "<ファイルのパス>" -Stream Zone.Identifier

# Defender の状態
Get-MpComputerStatus | Select-Object RealTimeProtectionEnabled, IsTamperProtected

```

- 展開した実行ファイルの起動、警告（SmartScreen など）、ブロックの有無は、目視で記録する。 Smart App Control の状態は、Windows セキュリティの「アプリとブラウザー コントロール」で確認する。 レジストリの値 `HKLM:\SYSTEM\CurrentControlSet\Control\CI\Policy` の `VerifiedAndReputablePolicyState` は、`dist\verify\poc\<日時>_*\environment.md` に記録されるが、値の意味は未確認のため、画面の表示を正とする
- Smart App Control の設定を変更する操作は、元に戻せない場合がある。 行う前に確認する
- `Zone.Identifier` が「見つからない」場合は、印が付いていない


## 環境

- 実施日時:
- Windows の版（`winver`）:
- 実行ユーザの権限:
- Smart App Control の状態（オフ / 評価中 / オン / 不明）:
- SmartScreen の設定:
- Microsoft Defender のクラウド保護:
- アプリケーション制御（AppLocker / WDAC）の有無:


## ダウンロードと展開

1. ブラウザーでダウンロードした zip に、インターネットの印が付いたか（付いた / 付かない）:
2. 標準の展開で、実行ファイルに印が引き継がれたか:
3. サードパーティの展開ツール（名前）で、印が引き継がれたか:
4. ローカルでコピーした zip（印なし）の実行:


## 実行

| 構成                                      | 警告の表示 | ブロック | 実行の可否 |
| ----------------------------------------- | ---------- | -------- | ---------- |
| ダウンロードした zip から                 |            |          |            |
| ローカルのコピーから                      |            |          |            |
| Smart App Control オン（可能なら）        |            |          |            |
| アプリケーション制御のある PC（可能なら） |            |          |            |

警告の文言と、実行を続ける手順:


## 総合

- 署名の要否の見解:
- README に書くべき注意:
