# フックの診断ログの採取手順（Emacs で Win+A が不発の調査）

`hook_keys = ["W-a"]` が、Emacs（`runemacs.exe`）の前面で働かない原因を調べるために、診断用のビルド（`furler-hooktrace.exe`）でログを採取する手順である。 診断用のビルドは、配布物の `tools\furler-hooktrace.exe` に入っている。 開発の環境では、`build\build_run.ps1 -Step TestTools` が `dist\bin\test\` にも作る。 採取したログは、利用者が `tmp\` に置き、Claude が読む。


## 記録される内容

診断用のビルドは、`%LOCALAPPDATA%\Furler\hook_trace.log` に、次の内容を追記する。

- 修飾キー（Ctrl、Alt、Shift、Win）と、`hook_keys` のキー（`Win+A` なら `A`）の、押下と離し。 記録するのは、仮想キー コード、注入された入力か、押されている修飾キーである
- 判定の結果（呼び出しキーの成立、キーの飲み込み、マスク キーの注入）と、画面のウィンドウへの通知の投稿の結果
- 呼び出しキーを受けたときの前面のウィンドウ（クラス名、プロセスの実行ファイル名、番号。 タイトルは記録しない）と、前面化の結果

上記以外のキーと、入力した文字は、記録しない。 ただし、採取の間に押した `A` は、押下と離しの時刻が記録される。 採取は、この手順の間だけにする。


## 準備

1. `dist\bin` の `furler.exe` を終了する（通知領域のアイコンから「Quit」）
2. `build\build_run.ps1 -Step TestTools` を実行する。 `dist\logs\testtools_latest.log` の末尾の `# exit:` が 0 であり、`dist\bin\test\furler-hooktrace.exe` があることを確認する（配布物を使う場合は、この手順は要らない。 `tools\furler-hooktrace.exe` を使う）
3. `%LOCALAPPDATA%\Furler\hook_trace.log` が、すでにあれば、削除する
4. 設定は、普段どおり（`hook_keys = ["W-a"]`）にする。 `keys` の `Win+Ctrl+I` も、そのままにする


## 採取

`dist\bin\test\furler-hooktrace.exe` を起動する。 ウィンドウが開く場合は、`Esc` で閉じる。 次の操作を、順に行う。 各操作の間に、2 秒以上空ける。

- T1: メモ帳（または、エクスプローラー）を前面にして、`Win+A` を 1 回押す
    - 期待: Furler のウィンドウが開く（対照）。 `Esc` で閉じる
- T2: Emacs（`runemacs.exe`）を前面にして、`Win+A` を 3 回押す（そのつど、開いたら `Esc` で閉じる）
    - 結果を、「開いた」「開かなかった」「Windows のクイック設定が開いた」のどれかで、控える
- T3: Emacs を前面にして、`Win+Ctrl+I`（`keys` のキー）を 1 回押す
    - 結果を控える（`RegisterHotKey` の経路との比較）
- T4: Emacs を前面にして、`Win` だけを押して離す（スタート メニューが開くか）
    - 結果を控える

終わったら、通知領域のアイコンから `furler-hooktrace.exe` を終了する。


## 報告

1. `%LOCALAPPDATA%\Furler\hook_trace.log` を、`tmp\hook_trace.log` にコピーする
2. T1〜T4 の結果（上の控え）を、お知らせください
3. 次の情報を、お知らせください
    - Emacs のバージョンと、`w32-lwindow-modifier`、`w32-rwindow-modifier`、`w32-pass-lwindow-to-system`、`w32-pass-rwindow-to-system` を、設定しているか（設定の値）
    - Win キーを割り当て直すソフトウェア（AutoHotkey、PowerToys の Keyboard Manager など）が、動いているか


## 修正の後の確認

2026-11-24 の最初のログで、Emacs の前面の 1 回目の `A` が、`mods=Mods(0)`（OS の状態に Win がない）で、成立しなかった。 これを、フックが受け取った修飾キーの記録（`ModTracker`。 要件 6.12）で直した。 修正の後は、次を確認する。

- Emacs を前面にして、`Win+A` を 1 回だけ押す
    - 期待: 1 回目で、Furler のウィンドウが開く
    - ログ: `key vk=0x41 down=true ... mods=Mods(8) (os=Mods(0) tracked=Mods(8)) -> fire=Some(0)`（`os` が空でも、`tracked` に Win が入り、成立する）
- メモ帳の前面で、`Win+A` を押す（対照。 従来どおり開く）
- Win を押さずに `A` だけを押しても、開かない（ログに `fire=None`）


## AutoHotkey との切り分け

Win キーを割り当て直すソフトウェアの例として、AutoHotkey のスクリプトが、`InstallKeybdHook()` と `~LWin::Send("{Blind}{vkE8}")`（Win を押すたびに `vkE8` を注入する）を使う場合がある。 このとき、`Win+A` に別の割り当て（`#a::#^a` など）があれば、それも切り分けの対象にする。 AutoHotkey が動いていると、(a) AutoHotkey のフックが、入力の経路に入る、(b) スタート メニューが、AutoHotkey の `vkE8` で抑えられ、Furler 自身のマスクを確認できない。 最初の診断ログでは、Win の飲み込みが、Emacs か AutoHotkey かを、区別できなかった。 診断用のビルドは、入力の出どころを区別する情報（`extra`。 注入したプログラムが付ける値。 AutoHotkey は、自分の入力に、固定の値を付ける）と、`vkE8` の入力を、記録するようにした。

次の実験を、順に行う。 実験ごとに、`%LOCALAPPDATA%\Furler\hook_trace.log` を削除してから行い、終わったら、`tmp\hook_trace_E1.log` のように、実験の番号をつけて保存する。 Furler は、再ビルドした `furler-hooktrace.exe`（`-Step Release,TestTools`）を使う。

- E1: AutoHotkey を完全に終了する（通知領域のアイコンから「Exit」）。 Emacs を前面にして、`Win+A` を 1 回押す
    - 見る点: 1 回目で開くか。 ログの `os=` と `tracked=`。 `Win` を離したとき、スタート メニューが開かないか（Furler 自身のマスクの確認）
- E2: AutoHotkey を、現在のスクリプトで動かす。 Emacs を前面にして、`Win+A` を 1 回押す
    - 見る点: E1 との違い。 ログの `extra=` が、`0` か、AutoHotkey の値か（注入された Win や `vkE8` の出どころ）
- E3: AutoHotkey を動かす。 メモ帳を前面にして、`Win+A` を 1 回押す（Emacs でない対照）
    - 見る点: 開くか。 `mods` の内訳


## Win の単独押しの再送への対処の確認

設定 `[hotkey] win_tap_guard`（`off`、`swallow`、`mask`）ごとに、Emacs の前面で、`Win+A` を 1 回押して離す（実験 E4）。 AutoHotkey は、完全に終了する（`extra=0xffc3d44d` の行が、ログに出ないことで確認する）。 設定を替えたら、F5 で再読み込みするか、Furler を起動し直す。

- `swallow`: スタート メニューが開かない。 ログに `win tap guard: vk=0x5b down=true -> Swallow` と `down=false -> Swallow` が出る
- `mask`: ログに `win tap guard: vk=0x5b down=true -> Mask` と、直後の `mod vk=0xe8` が出る。 スタート メニューが開くかは、結果として記録する（順序の保証がない）
- `off`: 従来どおり、スタート メニューが開く（対照）
- 対照: Furler の呼び出しキーを使わずに、Emacs の前面で Win だけを押して離す。 `swallow` でも、スタート メニューが開く（成立がないため、妨げない）


## 読み方（Claude が確認すること）

- Emacs の前面で、`mod vk=0x5b down=true` の行が出るか。 出ない場合は、Emacs のキーボード フックが、Win の押下を、Furler より先に飲み込んでいる
- `key vk=0x41 ... mods=...` の行で、`mods` に Win が含まれるか。 含まれない場合は、`GetAsyncKeyState` が、Win の押下を返していない
- `fire=Some(0)` の後に、`WM_APP_HOOK_KEY received` が続くか。 続かない場合は、通知の投稿が失敗している
- `SetForegroundWindow returned 0` と、`ours=false` の組み合わせがあるか。 ある場合は、前面化が拒否されている（ウィンドウは出るが、前面に来ない）
- 前面のウィンドウの `exe` が `emacs.exe` か `runemacs.exe` か。 `class` が `Emacs` か


## 関連

- 診断の実装: `crates/furler-win/src/hooktrace.rs`（機能 `hook-trace`）
