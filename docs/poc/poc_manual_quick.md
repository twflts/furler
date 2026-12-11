# 利用者の操作が要る PoC の見直し（クイック版）

利用者の操作が要る PoC は、`poc\tests\manual_quick.ps1` の 1 本にまとめた。 所要時間は約 14 分で、従来のチェックシート（5 種、計 469 行）に代わる。 PoC-06 は完了済みで、追加の操作は要らない。
見直しの方針は、判断する設計が決まる項目だけを残し、ツールで測れるものを自動にし、すでにデータのある項目を削ることである。


## 実行方法

プロジェクトのルートで、管理者権限のない PowerShell を開き、`build\poc_run.ps1 -SkipTests` でビルドした後に実行する。

```powershell
# 既定（Mock、Assoc、Distribution。約 14 分）
powershell -ExecutionPolicy Bypass -File poc\tests\manual_quick.ps1

# 部分を選ぶ
powershell -ExecutionPolicy Bypass -File poc\tests\manual_quick.ps1 -Parts Mock

# 実環境の監視も行う（OneDrive の下に一時のファイルを作る。USB メモリなどは -ExtraWatchRoot で指定）
powershell -ExecutionPolicy Bypass -File poc\tests\manual_quick.ps1 -Parts Assoc,Distribution -IncludeOneDrive -ExtraWatchRoot E:\
```

- 質問は番号で答える。 Enter だけを押すと「未実施」になる
- モックは、試し終わった後にスクリプトの画面で Enter を押すと自動で終了する（通知領域のアイコンを探す必要はない）。 回答は 1 問ごとに保存され、途中で中断しても残る
- 回答は `dist\verify\poc\<日時>_<Tag>_manual\answers.md` に保存される。 ツールの出力（`*_stdout.log`、`poc-results\`）も同じ場所に集まる
- 「実行した」と伝えれば、Claude が `dist\verify\poc\` から読む。 チェックシートへの記入は要らない


## 部分ごとの内容

1. Mock（PoC-09、約 8 分）
    - 操作: 呼び出しと数文字での起動、F7 による表示形式（A、B、C）の切り替えと偽装された名前の見分けやすさ、100 万件のインデックスでの応答、検索モードの切り替え
    - 質問: 7 問（起動の操作感、最も見やすい表示形式、偽装の識別、100 万件の応答、全体の評価、困った点）
    - 決まる設計: 表示形式の既定（`path_style`、`ext_emphasis`、`control_char_style`）、100 万件の上限の妥当性
2. Assoc（PoC-08、約 3 分）
    - 操作: 6 種類のファイル（txt、html、png、pdf、lnk、フォルダー）の関連付けでの実行を、ツールが続けて行う。 UAC の確認に「はい」と「いいえ」を 1 回ずつ答える
    - 自動で記録: 起動の成否、エラー コード、前面に出たか、昇格の取り消しの戻り値
    - 決まる設計: 実行の失敗時の文言、前面化の方針（`actions` の要件）
3. Distribution（PoC-11、約 3 分）
    - 操作: インターネットの印（`Zone.Identifier` の `ZoneId=3`）を付けた実行ファイルと、付けない実行ファイルを 1 つずつ実行し、警告の種類を答える。 スマート アプリ コントロールの状態を 1 問答える
    - 自動で記録: 起動の成否
    - 決まる設計: 署名の要否の判断材料、README の注意書き
4. OneDrive（PoC-07、約 1 分、自動、任意）
    - 操作: 確認の y / n の 1 回だけ
    - 自動で記録: OneDrive など指定した場所での、作成・変更・名前変更・移動・削除の通知の欠落と遅延


## 項目を削った理由

- PoC-06: 完了。 ホットキー、前面化、DPI、フォントと色は、ログと回答で確認済み。 Microsoft IME の確認は、利用者の環境で無効のため保留
- PoC-07: USB メモリ、ReFS、`\\wsl$`、20 本のツリーを 10 分監視した CPU とメモリ、100 万件の列挙は削った。 `C:\Windows`（22 万ファイル）の実測があり、監視の仕組みは同じ API で、結果が設計を変えにくい。 循環するジャンクションは自動のテスト（A28）にした
- PoC-08: 15 種類の関連付けのうち、拡張子ごとの差が出やすい 6 種類に絞った。 引用、実行モード、パスの正準化は自動のテスト（A31〜A35）で済んでいる
- PoC-09: 16 のシナリオを 4 つの操作にまとめた。 フォントと色、ダーク モードは確認済み。 IME の `ime_live` は、利用者の環境で Microsoft IME が使えないため削った。 `close_on_blur` と `clear_on_show` の選好は、既定（閉じる、空にする）で進めて、使ってから直す
- PoC-11: 実際のダウンロードの代わりに、同じ印を書き込んだ実行ファイルで試す（ブラウザーでのダウンロードと同じ印）。 サードパーティの展開ツール、アプリケーション制御のある PC、ログオン時の起動の実測は、環境が揃わないか標準の仕組みのため削った。 会社の PC で使う場合は、そこで別途確認する
- 旧版のチェックシート（`docs/poc/templates/`）は、詳細版として残す。 通常は使わない
