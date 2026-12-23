# Changelog

All notable changes to Furler are recorded in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the version numbers follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).


## [0.3.0] - 2026-12-23

### Added

- Command-line options of `furler.exe`: `--config`, `--profile-dir`, `--data-dir`, `--log-level`, `--quit`, `--version`, and `--help`. One Furler runs for each data folder.
- `furler-report` accepts `--config`, `--profile-dir`, and `--data-dir`, and `furler-inspect` accepts `--profile-dir` and `--data-dir`.
- `[log] level` (`"info"`, `"warn"`, or `"error"`; default `"info"`) sets the lowest severity written to `furler.log`. With `"info"`, the output is the same as before.


### Changed

- `furler.exe` now exits with an error when it gets an argument that it does not know (for example, a file dropped onto it). Before, it ignored all arguments.
- Messages such as a launch failure, an error in the search text, and the call key hint now appear in the first line of the status row instead of a line under the input box. If the status row is hidden by the setting, it appears only while there is a message.
- `Starting...` now appears only when a launch does not finish within 500 milliseconds.
- When `dir` of `[[indexes.index.definition]]` has a value that is not a string (an array, for example), Furler now also says that the definition is ignored. Before, the only warning said that the default is used.
- README: the settings tables show the type of each value, the values of `[ui.backdrop] type` are compared, and the sections under "Window and appearance" are reorganized.


### Fixed

- README: the key of a definition is `match_target` (not `match`), `face` and `cjk_face` also accept a single string, and two old icon key names are corrected.
- The `classic` scrollbar was not drawn correctly over a backdrop material (such as `mica`), and at some DPI settings the screen behind the window showed around its arrow buttons.


## [0.2.1] - 2026-12-17

### Added

- `[ui.window.placement]` sets the monitor, the size, and the position of the window: `monitor` (`"active"`, `"cursor"`, or a number), `width`, `height`, `left`, and `top` (pixels, a percentage such as `"60%"`, `"auto"`, or `"center"`). A `height` in pixels or a percentage decides how many rows the list shows. Without these settings, the window appears as before.
- `furler-inspect.exe --monitors` lists the connected monitors with the numbers that `monitor` accepts.
- `furler-report` shows the five new settings.
- `[ui.list] scrollbar = true` shows a vertical scrollbar at the right edge of the list while there are more results than rows. `classic` uses the standard Windows scrollbar, and `modern` draws a thin bar. The default is `false`.


## [0.2.0] - 2026-12-16

This version reorganizes the settings file. **It is a breaking change: Furler 0.2.0 does not read the old setting names.** See "Migrating from version 0.1.x" in the README for the full list.


### Migrating

1. Run `furler-inspect.exe --migrate-config <old config.toml> --out <new file>`. The command converts the settings to the new syntax, never overwrites a file, and never changes the old file.
2. Check every line that starts with `# TODO:` in the result, replace `config.toml` with it, and choose "Reload settings".

If you do not convert, a setting with an old name keeps its default and Furler shows the warning `config.migrated_key` with the old name and the new name.


### Changed (breaking)

- Indexes: `default_index` and `index_exclude` moved to `[indexes]` (`default`, `exclude`). The two index forms (`[[index]]` and `[index.<name>]`) became one array, `[[indexes.index]]`. `match` of a definition is now `match_target`.
- Search: `regex_and` and `regex_and_bracket` (true or false) became one value, `regex_and = "off"`, `"space"`, or `"bracket_aware"`. A `regex_and_max_terms` that has no effect now gets a warning.
- Key bindings: assignments moved from directly under `[keys]` to `[keys.bindings]`, and `[keys.external]` moved to `[keys.apps]`. `"none"` is replaced by `"block"` (swallows the key) and `"passthrough"` (removes the default assignment and passes the key to the input box).
- External applications: `[[external]]` became `[[launch.apps]]`. In `args`, `{N}` now expands to one quoted argument and `{N:raw}` expands without quotes (before, `{N}` had no quotes and `{N:quote}` had them). Diagnostic IDs `external.*` became `launch.*`.
- Argument input targets: `[[args_ext]]` (`use`, `external_name`, `args_input`) became `[[launch.extensions]]` (`ext`, `methods`). `methods` is an array of `"open"`, `"cmd"`, and names of `[[launch.apps]]`.
- Appearance: the icon, warning, and background settings moved to `[ui.icons]`, `[ui.warnings]`, `[ui.list] rows`, and `[ui.backdrop]`. The row settings moved from `[ui.row]` to `[ui.list]` (and `default_decoration` also to `[ui.status]`). The selected row settings moved to `[ui.list.selection]`, and `[ui.list.colors] hover` became `hover_background`.
- A background color no longer makes its area opaque. Write an opacity (for example `background_opacity = 100`) to paint the area opaque.
- With a background material, `classic` uses the same default layer as `modern` (50 % for light, 30 % for dark). Before, it showed only the material.
- `[ui.window] border_width` no longer sets the border of the input box.


### Added

- `furler-inspect.exe --migrate-config` converts a 0.1.x settings file to the new syntax.
- A value that you choose from a fixed list of words ignores the case and the spaces around it everywhere. `face` and `cjk_face` accept a font name as a string or an array.


## 0.1.1 - 2026-12-15

This version was not released. Its changes are included in 0.2.0.


### Changed

- The argument input mode (`Tab`) now starts with the built-in method (`open` or `cmd`) of the extension. Before, it started with the first method in `external_name` of `[[args_ext]]`, so an external application written first was used even when you did not choose it.
    - The default method is the first built-in method in the list. If the list has no built-in method (external applications only), it is the first method, as before.
    - To use an external application, choose it with `Ctrl+Tab` (External Launcher). The order of the list and the rows shown by `Ctrl+Tab` do not change.
    - If you wrote `external_name = ["Editor", "open"]`, `Tab` now runs `open`. To keep the old behavior, write the external application as the only method, or choose it with `Ctrl+Tab`.
- The README (English and Japanese) and the comments in the default settings file describe the default method.


### Fixed

- The differential scan at startup no longer lists a definition whose root is excluded by `index_exclude`. Before, it could log needless `scan.access_denied` warnings for such a folder.
- A history change (a new entry, or clearing the history) that happened while the search order was being refreshed is no longer missed. Before, the old history could stay in use for up to one hour.
- If the local data folder (`%LOCALAPPDATA%\Furler`) cannot be created, Furler still reads an existing `config.toml`. Before, it started with the built-in defaults and ignored your settings.
- A folder rescan that overlaps with an index compaction no longer deletes files that were added during the rescan. The rescan is repeated instead.
- The differential scan at startup now notices an item whose kind or attributes changed while Furler was not running (a file replaced by a folder or the reverse, a folder replaced by a junction, a cloud attribute change). Before, the old kind stayed, and the files of a replaced folder stayed in the index.
- A wildcard entry in `paths` whose fixed part contains `.`, `..`, a doubled `\`, or an 8.3 short name (for example, `%TEMP%` on some systems) now matches the files under it. Before, such an entry was accepted without a warning and matched nothing. The `\\?\` prefix is also accepted in `paths`.
- Pressing `Tab` on an item that cannot take arguments (a folder, several selected items, an extension without a method, or `args_input = false`) now shows "This item cannot take arguments.". Before, nothing happened.
- A long file name is shortened so that its extension stays visible whenever that fits. Before, with a proportional font, the extension could be dropped even though a shorter form with the extension fit the width.
- With a very long file name, the label of the argument input mode (`Args: <name>`) and the error line no longer push the input box out of the window. The label is limited to half of the window width and is clipped.
- With the default `modern` style, setting only `face` in `[ui.font]` (or in an area) now also applies to Japanese and other CJK characters, as the README says. Before, CJK characters kept using `Yu Gothic UI` unless `cjk_face` was set.
- With the default `modern` style, changing only `background` or `foreground` now also updates the selected row color, which is derived from the list background and text color. Before, the selected row kept the color made for the default colors and looked wrong on a custom dark or light scheme.
- Guarded the input box caret handling against re-entering itself through `WM_GETFONT` (only relevant when `backdrop` or the caret color makes Furler draw the caret). The reported stack overflow could not be reproduced on a real machine so far; the guard removes the possibility.
- A candidate whose icon cannot be fetched (for example, a file deleted just before) no longer makes the window repaint continuously. The default icon is used and the result is remembered until the next association change.
- The status line now shows the indexing, scanning and rebuilding state within about one second while the window is open. Before, it was updated only once a minute, so it could stay empty during the initial index build or show `Scanning...` for up to a minute after the work finished.
- The window thread now initializes COM (single-threaded apartment) as the Windows shell functions it calls require. This avoids possible failures of the system icon list or of opening the settings file on systems with shell extensions.
- With `hook_keys`, Furler no longer loses the second call from a window whose keyboard hook re-sends the Win key and the call key (for example, Emacs started after Furler). Furler's own mask key was mistaken for part of the re-sent input and overwrote the detector state. It now carries a mark in `dwExtraInfo` and is ignored by the detector.
- A drive root that has no entries (an empty USB drive, for example) is now listed as empty. Before, the listing failed with "not found", so the differential scan kept index items that had been deleted from that drive.
- Real-time watching now waits until the first read of every watched folder is issued before the startup differential scan begins (up to 5 seconds). Before, a change made in a folder the scan had already passed could be missed until the next rebuild.
- A rename carried over between notification batches is now sent as a removal after 1 second even while other watches keep receiving notifications, a newly carried rename no longer inherits the old start time, and an overflow clears the time.
- The README now says that real-time watching does not cover the inside of a followed link (`follow_links`).
- `furler-report --full` no longer reads a saved file a second time without a size limit. Each file is read once, up to 257 MiB, and the summary and the path samples come from the same bytes.
- `furler-report` hides the `[path: ...]` part of the log lines unless `--full` is given, folds non-ASCII case when it masks the user name (`Éric` and `éric`), also masks `USERDOMAIN`, `USERDNSDOMAIN` and the OneDrive folders, and replaces a name of three or more letters only when it is not part of a longer word (a user named `win` no longer turns `Windows` into `<user>dows`).
- `furler-report` drops the cut-off first line when it reads only the tail of a large log (it was counted as an unknown severity), reports a `config.toml` that cannot be read because of permissions as unreadable instead of missing, never reads more than the size limit, and shows control and bidirectional characters in log lines, file names and index names visibly so they cannot change the report structure.
- `furler-inspect` treats `--help` or `-h` as a request for help only where an option is expected (so `--find --help` searches for the text `--help`), exits with 2 for wrong arguments and 1 for runtime failures (without printing the whole usage), and reports a history file shorter than its 20-byte header as corrupt instead of showing `0` values.
- `furler-report.exe` and `furler-inspect.exe` now restrict the DLL search to System32 at start, like `furler.exe`, so a DLL placed next to them in the folder where the zip was extracted is not loaded.
- External applications: `{args}` followed by other elements is refused when the typed text has an unclosed `"`, because it swallowed the next elements; for `.bat`, `.cmd`, `cmd.exe` and `.lnk` executables, a `"` in a `{N:quote}` value is refused (`cmd.exe` does not understand `\"`).
- `cmd.exe` injection checks now also reject line breaks in typed arguments, treat executable names with trailing dots or spaces (`run.bat.`) as the script they resolve to, and treat a `.lnk` executable (including a shortcut that points to another shortcut) as possibly reaching `cmd.exe`.
- Launching with an external application now checks that every target still exists before starting it. Missing targets are removed from the index and the application is not started (before, the application was started with a path that did not exist, and the launch counted as a success).
- A folder named like an executable (`foo.com`) on `PATH` is no longer resolved as the executable of a bare `exe` name, a drive-relative `exe` (`C:notepad.exe`) is treated as not found, and spaces around `exe` are trimmed.
- Run mode (`F4`) checks whether the whole input exists only for absolute paths, so a file in Furler's own current folder no longer changes how the input is split. An input whose quoted first part is empty (`"" x`) is refused.
- The retry with the `\\?\` prefix after a "not found" launch error now also happens when only the working folder is longer than 259 characters (before, only the file path length counted).
- The warning `ui.backdrop_hidden` (a backdrop is set but every part is opaque) now ignores the status area when `[ui.status] visible = false`. The input box painting is no longer taken over for `backdrop = "layered"` in the core's edit plan (no visible change today).
- Emoji joined by a zero-width joiner after a variation selector (`❤️‍🔥`, `🏳️‍🌈`) are no longer marked as a hidden character in file names.
- `prefix`, `suffix` and `ellipsis` in the row and status formats now show bidirectional and other invisible characters visibly, like file names, and an empty `ellipsis` no longer leaves a lone `prefix` and `suffix` such as `()`.
- Internal guards: a list that was cleared still drops results older than the last sequence number and ignores clicks below the visible rows, a draw size of 0 or less is not planned, an icon cache loaded with duplicate keys keeps one entry per key.
- The warning line no longer keeps a count after every warning was resolved or expired (the count of warnings dropped over the 256 limit stayed), and a notice-level diagnostic (for example, that a cause was cleared) is no longer shown as a warning.
- A temporary read failure of the saved window positions (for example, the file locked by another process) is reported as `store.unreadable` instead of damaged data, and the file is left as it is. At a display scale such as 150 %, reloading the settings no longer moves the window by 1 pixel.
- When the window is narrow or the index name is long, the status row now shrinks the warning and then the index name so the match count and the index state on the right stay visible, and it no longer draws outside its area. While the External Launcher is shown, the count stays the number of search results (now stated in the specification).
- The warning line counts each kind of warning once per batch (a settings file with many unknown keys no longer inflates the count; the log still has every entry). The log location is reached from the notification-area menu ("Open data folder"), and the specification (`ui` 5.6) no longer promises that clicking the warning opens it.
- `backdrop = "transparent"` and `"layered"` no longer call the system backdrop attribute (`DWMWA_SYSTEMBACKDROP_TYPE`). Before, on Windows 10 and Windows 11 21H2, the call failed and turned the setting off with a warning. The layered window opacity uses the same rounding as the other opacity settings (50 % is 128, not 127).
- Text drawn over a translucent input box (`background_opacity` below 100 on a transparent backdrop) no longer gets colored or glowing edges. A color component could exceed the alpha value after the ClearType text was composed.
- Cancelling an IME conversion no longer moves the selection back to the first row, and confirming a conversion with `ime_live = true` no longer searches a second time: the search is refreshed at the end of a conversion only when the text changed.
- The history file is no longer lost in edge cases. A history file that is temporarily unreadable (for example, locked by another program at startup) is reported as `history.unreadable` and is not overwritten until you clear the history. An empty path, a path with a NUL character, or an entry with a count of 0 is never written (one such entry made the whole file unreadable at the next start). With a full history and a clock set back, a new entry no longer evicts itself, and a read-only data folder no longer repeats an empty save.
- Narrowing a kind-filtered search (for example, folders only) no longer misses an item whose type changed in place (a file replaced by a folder of the same name), because the index version now advances when the type or attributes of an item change.
- `max_query_chars` accepts 1 to 1024 (it accepted up to 1000000, but a term over 1024 characters was rejected as an invalid pattern). A term over the limit now reports that the search text is too long. With `regex_and_bracket = true`, a POSIX class such as `[[:digit:] a]` stays one term, and a repeated term is searched once.
- With `[history] enabled = false`, Furler no longer reads `history.bin` at startup (no memory use and no warning for a damaged file). When a settings reload turns the history on, the file is read once.
- A snapshot (`idx_*.snap`) is rejected when the name of a root directory is not a drive (`C:`). A crafted file could use a name such as `//evil/share` or `..` to build a network-like or traversing path.
- A pending full build or rebuild of an index now absorbs a differential scan and a range scan of the same index (and a rebuild absorbs a full build), so a build is not followed by needless scans. The record of overflow rescans no longer grows.
- Renaming a folder that contains the root of another index definition now re-judges the items below it. Before, an item that no definition matched anymore stayed in the index.
- A folder that was deleted no longer leaves its (empty) entry in the index after a rescan of its parent. The leftover entries grew the memory and the snapshot, and each differential scan visited the deleted folders again. The index is also compacted after a rescan when many items were removed.
- An index definition with `recurse = false` no longer lists folders below its root when a rescan or a new folder is reported there (it only registers files directly under the root, and a read failure below was counted as a warning).
- Stopping Furler or reloading the settings while an index is first being built no longer saves the unfinished index as a snapshot, and building an index stops listing folders once the item limit is reached.
- The total item limit (1,000,000) can no longer be exceeded when an index is rebuilt, restored, or carried over while another index is being updated: the limit is checked and the count is updated in one atomic step.
- With `follow_links = true`, a link that points to a folder above it (for example `sub\loop` pointing to `sub`) is detected as a cycle even when it is inside an ordinary subfolder. Before, the whole folder was indexed one extra time under the link.
- At startup, warnings about missing fonts and other resources are written to `furler.log` even when the settings file also had warnings, and the settings warnings are no longer written twice.
- A warning of a different kind is no longer lost when more than 1000 warnings of one kind (for example, many unknown settings) came first.
- Log rotation retries a rename that fails because another program briefly holds the file. Creating the default settings file no longer leaves `config.toml.tmp` behind: an existing file is detected first, and a leftover from an interrupted creation is removed at the next start.
- Hook hotkeys (`hook_keys`) no longer fire from a modifier whose release was missed: a pressed hotkey does not revive an expired modifier record, and a hotkey that matches the real modifier state wins over one that needs a stale modifier, whatever the order in the list.
- With `win_tap_guard` on, a missed release of the real Win key after a hotkey no longer makes a later, lone Win key press be swallowed (the Start menu is opened normally).
- Key bindings: the character of an assigned `Ctrl+Space` or `Ctrl+Backspace` is no longer typed into the search box after the action runs, and a numeric keypad key (`vk:0x60` to `vk:0x6F`) without Ctrl, Alt or Win is rejected as an assignment, like other character keys.
- `[hotkey]` can use `hook_keys` alone: `keys = []` with at least one valid `hook_keys` key is accepted without a warning and no longer brings back the default `Ctrl+Win+I`. Writing `hotkey = "..."` (not a table) now reports one warning instead of four.
- External Launcher (`Ctrl+Tab`) and the argument input mode: returning with `Esc` shows the list of the search text you left, going to the argument input mode keeps the target and the search text of the External Launcher, a settings reload (`F5`) in the External Launcher keeps the search text, and `Tab` on another row in the argument input mode switches the target even when a row is still checked.
- While the confirmation dialog for clearing the history is open, pressing the Furler hotkey no longer hides the window behind the dialog or resets the dialog state. When Windows cannot return the monitor or window rectangle (right after a display change or a remote desktop disconnect), Furler no longer shrinks the window to 1 pixel or saves its position as (0, 0).
- Quitting Furler while the icon cache (`icons.bin`) is being saved in the background now waits for the save to finish, and a leftover `icons.bin.tmp` from an interrupted save is removed at the next start.
Report `watch.disabled` when the file watcher cannot start, and cancel a running scan first when stopping, with the stop and cancel flags written under the queue lock (WATCH-08, WATCH-09).
Add the long-path prefix to a child of a drive root when probing a lone-surrogate name, check the 32,767-unit limit after the prefix is added, and leave a UNC path without a server name unchanged (WATCH-11, WATCH-19).
Probe the exact UTF-16 name when an Added or Renamed event has no kind and its name contains a lone surrogate; document that folders with such names are handled by their replaced name (IDX-10).
Route an operating-system abort of a watched folder's read to the retry and existence check instead of reissuing it without limit (WATCH-12).
Scan a carried-over index on reload when a watch was in retry, gone or disabled state, and start the new watcher before cleaning orphan snapshots (WATCH-13).
Name the affected index in the watcher warnings (`watch.disabled`, `watch.root_gone`, `watch.root_back`), and document that attribute changes are applied by the next differential scan (WATCH-18).
Stop waiting for the keyboard hook thread when `WM_QUIT` cannot be posted, and install the hook again when its thread has ended (KEY-11).
Write the diagnostics of the final save and of the last moments of a reload to the log, and treat the tray menu as modal while it is shown (WIN-17).
Guard against NULL handles in the instance mutex, `GetDC` callers and an unfinished buffered paint, return from `main` on a normal exit, and make the release build fail when the resource file cannot be written (WIN-18, BLD-01).
Stop reporting the contents of a mistyped, skipped or over-limit table as unknown settings, and keep keys with control characters or an array-like name from colliding with read keys (CFG-07).
Keep the previous input box brush until the next rebuild, free both brushes at exit, and discard a new invisible caret bitmap when `CreateCaret` fails (WIN-08).
Report an icon cache write failure that occurs when the cache is given up on a reload (WIN-12).
Bring the watcher design in line with the code (module list, signatures, `Modified`) and describe real-time watching and its warnings in both READMEs (WATCH-19).
Keep the rebuilt child lists in the cache during a differential scan, so a compaction in the middle of the scan no longer makes it quadratic in the number of folders (IDX-03, WATCH-07).
Reuse one buffer for the lower-case path of each item when searching by path with a backslash term or a wildcard; 500,000 items went from 65-78 ms to 2.6-9 ms (SRCH-14).
Return early from the ranking when the history alone fills the result, and find the items outside the history with one merge pass instead of a binary search per match; 10,000 history entries with 500,000 hits went from 6.6 to 0.6 ms (empty query) and 8.9 to 2.7 ms (1 character) (SRCH-12).
Fix the documentation checkers: `check_ui_format_doc.py` no longer rejects the decoration key `underline`, `check_requirements.py` accepts several verification classes such as `V1、V2`, and `check_win_api.py` skips the cmd.exe strings used as test input (D-09).
Fix the READMEs and the default config comments: the key/value wording of `[keys]` and `[keys.external]`, the `truncate` limit of `name`, `transparent` for the caret, `Equal`, `{N:quote}`, the history `--list` and the External Launcher label (DOC-01, DOC-02, DOC-18).
Include the README images in the release zip, reject same-named files in deeper folders when checking the zip, and count several verification classes in the requirements overview (DOC-04, DOC-05, DOC-06, BLD-02).
Bring the steering documents, the repository layout, the research links and the verification runbooks in line with the code (DOC-07 to DOC-11).
Bring the ui, actions, keybindings-modes, nfr, search, index and path-rules design documents and the nfr references in the research notes in line with the requirements and the code (DOC-13 to DOC-17).
Fix build scripts and checkers: mutants.py keeps later `--` separators, the image tag ignores an @sha256 digest, check_gui_evidence reads gt: reference shots and rejects unknown kinds, png_diff shares the validated PNG reader, and the build README and CLAUDE.md name furler-tools and the real clippy and image behavior (BLD-05, BLD-06, BLD-07, BLD-11, BLD-14).
Read Rust comments and literals with a shared lexer in the three source checkers, give each feature build of the release script its own target directory, and correct the POC and GUI test documents (BLD-08, BLD-09, BLD-10, BLD-15, POC-05).
Fix two GUI test scripts: the short-name case of verify_path_rules no longer writes an empty dir, and verify_ui_wincolor reads the accent colors after the initialization so an abort is recorded (BLD-12, BLD-13).


## [0.1.0] - 2026-12-11

First public release. See [README.md](README.md).


[0.3.0]: https://github.com/twflts/furler/compare/0.2.1...0.3.0
[0.2.1]: https://github.com/twflts/furler/compare/0.2.0...0.2.1
[0.2.0]: https://github.com/twflts/furler/compare/0.1...0.2.0
[0.1.0]: https://github.com/twflts/furler/releases/tag/0.1
