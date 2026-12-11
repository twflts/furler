# 画面の実機確認の手順（ui、keybindings-modes、history-ranking）

`furler.exe` を起動し、この手順で確認して、結果を `tests/gui/verify_template.md` の書式で `dist/verify/<yyyymmdd_hhmmss>_gui.md` に書く。
確認用のファイル名は、次の PowerShell で、`%TEMP%\furler-gui-fixture` に作れる（確認の後で、フォルダーごと削除する）。

```powershell
$d = Join-Path $env:TEMP 'furler-gui-fixture'
New-Item -ItemType Directory -Force $d | Out-Null
$names = @("invoice$([char]0x202E)txt.exe", "pay$([char]0x200B)pal.exe", 'furler_gui 日本語.txt', 'furler_gui plain.txt')
foreach ($n in $names) { Set-Content -LiteralPath (Join-Path $d $n) -Value 'x' }
```

`config.toml` の `[[index]]` に、このフォルダーを加えるか、`%APPDATA%\Furler\config.toml` の index の定義の `dir` を、このフォルダーにする。


## 呼び出しと位置（ui/1、keybindings-modes/1）

1. 起動する。 ウィンドウは表示されず、通知領域にアイコンが出る（ui/6.1）。
2. `Win+Ctrl+I` を押す。 前面のウィンドウがあるモニターの、上から 20% の位置の中央に、入力欄にフォーカスのある状態で表示される（ui/1.1、1.3、keybindings-modes/1.2、1.3）。
3. もう一度押す。 閉じる。 Alt+Tab とタスクバーに、Furler が出ない（ui/1.5）。
4. 他のアプリケーションが使用中のキー（例: `Win+Space`）を `[hotkey] keys` に書いて起動する。 警告が出て、ウィンドウが表示される（keybindings-modes/1.5）。
5. 前面化に失敗する状況（全画面のゲームなど）があれば、通知領域のアイコンが点滅する（ui/1.4）。
6. 2 つ目の `furler.exe` を起動する。 既存のウィンドウが表示され、2 つ目が終了する（ui/1.9）。


## 入力と IME（ui/2、keybindings-modes/2）

7. 文字を入力する。 1 文字ごとに、候補が更新される（ui/2.1）。 Ctrl+A、B、E、F でカーソルが動き、Ctrl+N、P で候補が動く（keybindings-modes/2.7）。
8. 割り当てのないキー（Space、Home、End、Backspace、Delete、Ctrl+C、Ctrl+V）が、入力欄で効く（keybindings-modes/2.11）。
9. CorvusSKK で日本語を入力する。 変換中は検索が更新されず、確定後に更新される。 変換中の Enter で、実行されない（ui/2.2、2.3、keybindings-modes/2.14）。
10. `ime_live = true` にして再読み込みする。 変換中も更新される（ui/2.2）。


## 候補の表示と操作（ui/3、4）

11. 既定の書式で、選択の記号、アイコン、名前、右端のパス（先頭を省略）が出る（ui/3.1、3.2）。
12. `invoice<RLO>txt.exe` と `pay<ZWSP>pal.exe` の名前が、`‹U+202E›`、`‹U+200B›` の記号つきで表示され、拡張子に下線が付く（ui/4.1〜4.4）。
13. `[ui] rows` を変えて再読み込みする。 行数が変わる。 候補が行数より多いとき、スクロールする（ui/3.4、3.5）。
14. Insert で複数選択する（記号 `*`）。 Ctrl+Shift+C で、選択のフルパスが、改行区切りでクリップボードに入る（actions/6.7）。
15. マウスのクリックで候補が選ばれ、入力欄にフォーカスが残る。 ダブルクリックで実行される（ui/3.11、3.13）。
16. 一致が 0 件のとき `No matches`、1,000 件を超えるとき `1234 (top 1000)` が状態に出る（ui/3.7、3.8）。
17. `[ui] icons = false` で、アイコンが消える（ui/3.3）。


## モードと実行（keybindings-modes/3、actions）

18. F2 で検索モード、F3 と Shift+F3 でインデックス、Alt+1〜9 でインデックスの番号指定が切り替わる。 F4 で実行モード（`Run:`）に入り、もう一度で戻る。 Esc は実行モードから通常に戻る（keybindings-modes/3.2〜3.7）。
19. 表示のたびに、通常のモード、先頭の検索モード、既定のインデックスに戻る（keybindings-modes/3.1）。
20. 実行に成功するとウィンドウが閉じる。 存在しないファイルの実行では、閉じずにエラーが出る（ui/1.7、1.8、5.4）。
21. Tab で、実行ファイルを 1 件選んだときだけ、引数入力モード（`Args: 名前`）に入る（actions/6.1〜6.5）。


## 警告と設定の再読み込み（ui/5、7、8、keybindings-modes/4）

22. 設定の構文を壊して F5 を押す。 現在の設定が維持され、警告が出る（keybindings-modes/4.2）。 直して F5 で、反映される。
23. 呼び出しキーを変えて F5 を押す。 古いキーが解除され、新しいキーが登録される（keybindings-modes/4.4）。 定義の変わらないインデックスは、再作成されない（index/6.4）。
24. 警告が出ている状態で、状態の行に最新の警告と総数が出る。 非表示の間に出た警告が、次の表示で示される（ui/5.1、5.2）。
25. `[ui] theme` を light、dark にし、OS のアプリのテーマも切り替える。 再起動なしで、配色が変わる（ui/7.8〜7.10）。 ハイ コントラストで、システムの色だけになる（ui/7.1）。
26. DPI の異なるモニター間で、ウィンドウを表示する。 フォントとアイコンの大きさが追従する（ui/7.2）。
27. `[ui.font]`、`[ui.colors]`、`[[ui.row.line]]`（2 行の書式を含む）、`[[ui.status.line]]` を変えて、再読み込みで反映される。 不正な書式で、警告が出て、既定の書式になる（ui/7.3〜7.7、8.1〜8.9）。


## 履歴（history-ranking）

28. 実行したものが、次の呼び出しで、上位に出る。 `[history] enabled = false` で、順位が変わらず、履歴が増えない（history-ranking/1、2）。
29. Ctrl+Shift+Delete で確認が出る。 「いいえ」で何も変わらず、「はい」で履歴が消える。 再起動しても、空である（history-ranking/4.1、4.2）。
30. 履歴が 10,000 件あるとき、入力から候補の更新までの時間を、`timing-trace` のビルドで測る（history-ranking/2.6）。


## 通知領域と終了（ui/6、keybindings-modes/5）

31. 通知領域のアイコンのクリックで表示、右クリックで 5 項目（Show、Open settings file、Reload settings、Open data folder、Quit）が動く（ui/6.2〜6.4）。
32. Ctrl+Q または Quit で、スナップショットが更新されて、終了する（keybindings-modes/5.1）。 エクスプローラーを再起動すると、アイコンが再び出る（ui/6.1）。
