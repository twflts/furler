# Furler

[日本語](README_ja.md) | English

![app1](assets/app1.png)

__Furler__ is a keyboard-driven launcher for Windows.
It indexes the names, attributes, and paths of the folders and files you register. Type part of a name to start a program or open a file.
It has a simple, modern GUI that matches Windows 11. A setting switches it to the look of a classic Windows application.

![app2](assets/app2.png)


## Requirements

- Windows 11 x86_64
- No administrator rights required
- Targets NTFS drives
    - Operation on FAT32, exFAT, and ReFS is not guaranteed


## Usage

1. Extract the zip to any folder. No installation is needed
2. Run `furler.exe`. An icon appears in the notification area and Furler stays resident
3. Press the hotkey (default `Win+Ctrl+I`; `"W-C-i"` in the settings) to show the window, type part of a name, and press Enter to run it
4. The menu of the notification-area icon has "Show", "Open settings file", "Reload settings", "Open data folder", and "Quit". They show the window, open the settings file, reload the settings, open the data folder (`%LOCALAPPDATA%\Furler`), and quit

The settings file is `%APPDATA%\Furler\config.toml`. The first launch creates it with an explanatory default. An existing file is never overwritten.
The index, history, and log are stored in `%LOCALAPPDATA%\Furler`. If Furler quits while the settings file is being written and the next launch reports a syntax warning, delete the file and restart. Furler then recreates the default file.

Furler does not write to the registry or to the folder of the executable. It writes only to the two folders above, or to the places that you give with command-line options.


## Command-line options

`furler.exe` accepts the following options. Put the value after a space (`--data-dir D:\furler-data`; the `--data-dir=...` form and short names are not supported). Enclose a path that contains spaces in `"..."`.

| Option                | Description                                                                                                                               |
|-----------------------|-------------------------------------------------------------------------------------------------------------------------------------------|
| `--config <file>`     | Uses this settings file instead of `config.toml`. The file must exist. Reloading and "Open settings file" use it too                      |
| `--profile-dir <dir>` | Keeps the settings in `<dir>\config.toml` and the data in `<dir>\data`. If there is no settings file, Furler creates the default one      |
| `--data-dir <dir>`    | Keeps the history, the index snapshots, the log, and the icon cache in this folder. `[ui.icons] cache_dir` is ignored                     |
| `--log-level <level>` | `info`, `warn`, or `error`. Overrides `[log] level`, also after reloading                                                                 |
| `--quit`              | Quits the running Furler that uses the same data folder, and waits until it ends. The exit code is 1 if it does not end within 10 seconds |
| `--version`           | Shows the version                                                                                                                         |
| `--help`              | Shows the list of options                                                                                                                 |

- Priority: for the settings file, `--config`, then `--profile-dir`, then the default. For the data folder, `--data-dir`, then `--profile-dir`, then the default
- A relative path is based on the current folder at startup, and `%NAME%` expands. Only paths on local drives are accepted (network drives and `\\server\share` are not)
- One Furler runs for each data folder. A second start with the same data folder shows the window of the running Furler, and its other options have no effect. Starts with different data folders run side by side; give each a different hotkey in its settings
- For a data folder other than the default, the tooltip of the notification-area icon is `Furler - <folder name>`
- If an option is wrong (an unknown option, a missing value, a path that cannot be used), Furler shows the reason and the list of options, and exits with code 2 without creating anything. This includes a file dropped onto `furler.exe`
- Do not end a quoted folder path with a backslash (`"D:\dir\"`): Windows reads `\"` as a quotation mark in the value


## Basic operations

When you type part of a name, the matching items appear in the list (separated by half-width spaces, the words must all match). The following operations use the default keys. To change them, see the section "Key bindings".

| Operation                | Key                          | Description                                                                                                  |
|--------------------------|------------------------------|--------------------------------------------------------------------------------------------------------------|
| Choose a result          | `Up`, `Down` (`C-p`, `C-n`)  | Moves in the list of results                                                                                 |
| Run                      | `Enter`                      | Opens the selected target with the OS file association. With several selected, runs them together (up to 10) |
| Multiple selection       | `Insert`, `C-d`              | Toggles the selection, and clears it                                                                         |
| Copy the full path       | `C-S-c`                      | Copies the full path of the target to the clipboard                                                          |
| Switch the search method | `F2`                         | Partial match, wildcard, regular expression                                                                  |
| Switch the index         | `F3`, `S-F3`, `A-1` to `A-9` | Changes the index to search                                                                                  |
| Filter by kind           | `F6`                         | All, files only, folders only                                                                                |
| Close, quit              | `Esc`, `C-q`                 | Closes the window. Quits Furler                                                                              |

Besides the normal list, Furler has three modes. The label at the left of the input box shows the current mode.

| Mode                | How to enter | Label                       | Description                                                                                                      |
|---------------------|--------------|-----------------------------|------------------------------------------------------------------------------------------------------------------|
| Run mode            | `F4`         | `Run:`                      | Does not search; runs the typed text like Windows "Run" (a path, a command, or a URL). Return with `F4` or `Esc` |
| Argument input mode | `Tab`        | `Args: <name>`              | Runs the one selected item with the typed text as its arguments (see "Argument input targets")                   |
| External Launcher   | `C-Tab`      | `External Launcher: <name>` | Chooses from a list what opens the target (see "External Launcher")                                              |


## Configuration

Settings go in the settings file (`%APPDATA%\Furler\config.toml`, TOML in UTF-8). Every item is optional, and an omitted item uses its default. The default file created at the first launch explains the main items in comments. The details of `[[launch.extensions]]`, `[[launch.apps]]`, and text decoration are in this README.

After you change the settings, choose "Reload settings" from the notification-area menu, or press `F5` in the Furler window. No restart is needed.

An invalid value is replaced with its default for that item only, with a warning. Warnings appear in the status row at the bottom of the window and in the log (`%LOCALAPPDATA%\Furler\furler.log`). If the whole file cannot be read as TOML at startup, Furler runs with the built-in default settings and shows a warning. If the whole file cannot be read on reload (syntax error, size over the limit, or wrong character encoding), Furler keeps the settings from before the reload.

`%NAME%` in a path (for example `%USERPROFILE%` or `%APPDATA%`) expands to the value of the environment variable. Enclose a string that contains a backslash in `'...'` (single quotes).

A value chosen from a fixed list of words (for example `style = "modern"` or `regex_and = "space"`) ignores the case and the spaces around it: `" MODERN "` works. Free text (font names, paths, regular expressions, names) is used as written.


### Settings overview

These are the tables and keys you can set. The section in the right column explains each one.

| Table and key                                                | Description                                               | Section                                                                         |
|--------------------------------------------------------------|-----------------------------------------------------------|---------------------------------------------------------------------------------|
| `[indexes]` (`default`, `exclude`)                           | Index used at startup, shared exclusions                  | [Indexes](#indexes)                                                             |
| `[[indexes.index]]`                                          | Index definitions                                         | [Indexes](#indexes)                                                             |
| `[hotkey]`                                                   | Hotkey                                                    | [Hotkey](#hotkey)                                                               |
| `[keys]`, `[keys.bindings]`, `[keys.apps]`                   | Key bindings                                              | [Key bindings](#key-bindings)                                                   |
| `[search]`                                                   | Search method and search text limits                      | [Search](#search)                                                               |
| `[history]`                                                  | Ranking by history                                        | [History](#history)                                                             |
| `[log]`                                                      | Severity written to the log                               | [Log](#log)                                                                     |
| `[ui]`, `[ui.icons]`, `[ui.warnings]`                        | Style, theme, icon display and size, warnings             | [Window and appearance](#window-and-appearance)                                 |
| `[ui.window]`, `[ui.backdrop]`                               | Saved position, title bar, padding, border, backdrop      | [Window and appearance](#window-and-appearance)                                 |
| `[ui.font]`, `[ui.colors]`                                   | Overall font and colors                                   | [Fonts](#fonts), [Colors](#colors)                                              |
| `[ui.input]`, `[ui.list]`, `[ui.status]`                     | Per-area padding, height, font, color, status row display | [Fonts](#fonts), [Colors](#colors), [Padding and heights](#padding-and-heights) |
| `[ui.list]` `rows`, `[[ui.list.line]]`, `[[ui.status.line]]` | Row count, formats of result rows and status rows         | [Row and status formats](#row-and-status-formats)                               |
| `[ui.list]`, `[ui.status]`, `[ui.input.label]`               | Default decoration, decoration of the input box label     | [Text decoration](#text-decoration)                                             |
| `[[launch.apps]]`                                            | External applications                                     | [External applications](#external-applications)                                 |
| `[[launch.extensions]]`                                      | Argument input targets and how to start with arguments    | [Argument input targets](#argument-input-targets)                               |


### Indexes

An index is a set of files to search. You can create several indexes with names and switch between them with `F3` (`Shift+F3` goes back). They switch in the order written in the settings file. `[indexes] default` names the index used at startup (the first index if omitted).

Write each index as a `[[indexes.index]]` table with the `name` key. Write the keys of `[indexes]` (`default`, `exclude`) before the first `[[indexes.index]]`; a key written after it belongs to that index.

A name is 1 to 128 characters. Names are compared without regard to case, and each name can be used once. An index with no name, a name that is too long, or a duplicate name is skipped with a warning. `search_target` is `"name"` (file name; default) or `"path"` (full path).

The "Type" column of the tables is the type of the value you can write in the settings file. Furler warns about a value of another type and does not use it.

| Key                                    | Type                       | Description                              | Default         |
|----------------------------------------|----------------------------|------------------------------------------|-----------------|
| `default` of `[indexes]`               | String                     | Name of the index used at startup        | The first index |
| `exclude` of `[indexes]`               | Array of strings or tables | Shared exclusions (see below)            | none            |
| `name` of `[[indexes.index]]`          | String                     | Name of the index (required)             | none            |
| `search_target` of `[[indexes.index]]` | String                     | `"name"` or `"path"`                     | `"name"`        |
| `paths` of `[[indexes.index]]`         | Array of strings or tables | Files to register (see below)            | none            |
| `definition` of `[[indexes.index]]`    | Array of tables            | Registration with conditions (see below) | none            |

You can register files with `paths`, with `[[indexes.index.definition]]`, or with both.

```toml
[indexes]
default = "Apps"

exclude = [               # Shared exclusions: removed from every registration of every index (matched against the full path. See "Shared exclusions" below)
  '%USERPROFILE%\Downloads',     # Directory: everything under it is excluded
  { type = "regex", pattern = '(?i)\\node_modules(\\|$)' },   # Regular expression
]

[[indexes.index]]
name = "Apps"
search_target = "name"          # "name": search file names (default). "path": search full paths
paths = [
  'D:\Tools\*.exe',             # Glob: exe files under D:\Tools (including subfolders)
  'C:\Program Files',           # Directory: all files under it
  'C:\Tools\setup.exe',         # Full path of a file: that file only
]

[[indexes.index.definition]]     # Definition: specify conditions in detail
dir = '%APPDATA%\Microsoft\Windows\Start Menu\Programs'
include = ["*.lnk", "*.url"]
exclude = [                     # Patterns to exclude (take priority over include. Matched against the name, because match_target defaults to "name")
  "*uninstall*",                # Wildcard: names that contain uninstall
  { type = "regex", pattern = '(?i)^readme' },    # Regular expression: names that start with readme
]
```


#### paths

An element of `paths` is a directory, the full path of a file, or a wildcard. `*` matches any string including `\`, and `?` matches any single character. A wildcard is scanned from the deepest directory before the first `*` or `?` (the starting point of `C:\Tools\*.exe` is `C:\Tools`). Furler skips the following elements with a warning and uses the rest.

- Regular expressions (the starting directory cannot be determined)
- Relative paths, paths that do not exist, and network paths
- Wildcards such as `*.exe` whose starting directory cannot be determined
- Paths that contain an undefined environment variable

One index can have up to 64 `paths`.

Write `paths` with long names (`Program Files`), not short 8.3 names (such as `PROGRA~1`). A short name expands to the long name in a directory element, but not in a full file path or a wildcard, so those do not match.


#### definition

`[[indexes.index.definition]]` specifies, for each directory, the conditions for the files to register.

| Key            | Type                       | Description                                                      | Default  |
|----------------|----------------------------|------------------------------------------------------------------|----------|
| `dir`          | String                     | Directory to scan (required)                                     | none     |
| `include`      | Array of strings or tables | Patterns of files to register. If omitted, all files             | all      |
| `exclude`      | Array of strings or tables | Patterns to exclude. Takes priority over `include`               | none     |
| `match_target` | String                     | What the patterns match: `"name"` (name) or `"path"` (full path) | `"name"` |
| `recurse`      | Boolean                    | Scan subfolders                                                  | `true`   |
| `hidden`       | Boolean                    | Include hidden files                                             | `true`   |
| `system`       | Boolean                    | Include system files                                             | `false`  |
| `follow_links` | Boolean                    | Follow junctions and symbolic links (see the note)               | `false`  |
| `include_dirs` | Boolean                    | Include the folders themselves                                   | `false`  |

`dir` does not take an array (Furler warns and does not use that definition). For several folders, write several `[[indexes.index.definition]]` tables, or list them in `paths`. `name` is a key of the index (`[[indexes.index]]`); inside a definition it is ignored with a warning.

Note: Even when links are not followed, if `include_dirs` is `true`, Furler includes the junction or the symbolic link to a folder itself according to the other rules (hidden, system, patterns). It does not scan the contents.

Note: When `follow_links` is `true`, Furler scans the contents of a link, but real-time watching does not report changes inside the link target (Windows does not send them through the parent folder). Such changes appear after the differential scan at the next start or after a rebuild.

Note: Furler watches the folders in the index and applies changes while it runs. It scans for differences at each start, and when a watched folder disappears it removes the folder's files from the index and scans it again when the folder returns. If Furler cannot watch a folder, it warns (`Automatic updates are off for a folder`) and names the index; use `rebuild_index` to refresh that index. Furler retries three times at 10-second intervals before it stops watching.

Note: Real-time watching reports only the creation, deletion and renaming of files and folders. A change of an attribute (hidden, system, OneDrive state such as `cloud` or `pinned`) appears after the differential scan at the next start or after a rebuild.

An element of `include` or `exclude` is a wildcard string (matches the whole name) or `{ type = "regex", pattern = '...' }` (regular expression; matches a part). To write a wildcard in table form, use `{ type = "wildcard", pattern = '...' }` or `{ pattern = '...' }` without `type`. Case is ignored.

One definition can have up to 64 elements in `include` and `exclude` together, and one pattern can have up to 1,024 characters. Furler skips the whole definition, with a warning, if it exceeds a limit, has an element with an unknown `type`, or has an invalid regular expression.


#### Shared exclusions

A path in `exclude` of `[indexes]` is removed from every registration of every index. An element is a directory (everything under it is excluded), the full path of a file, a wildcard, or a regular expression, and is always matched against the full path. It takes priority over `include` and `paths`. One list can have up to 64 elements.

```toml
[indexes]
exclude = [
  '%USERPROFILE%\Downloads',
  'C:\Windows\Temp\*',
  { type = "regex", pattern = '(?i)\\node_modules(\\|$)' },
]
```


### Hotkey

`[hotkey] keys` lists the keys that show the window (default `Win+Ctrl+I`, written `"W-C-i"`). Keys are written the same way as key bindings (see "Key bindings"). A key needs at least one of `Ctrl`, `Alt`, and `Win` (`C-`, `A-`, `W-`).

| Key                 | Type             | Description                                    | Default     |
|---------------------|------------------|------------------------------------------------|-------------|
| `keys`              | Array of strings | Keys that show the window                      | `["W-C-i"]` |
| `hook_keys`         | Array of strings | Keys received with a keyboard hook (see below) | `[]`        |
| `win_tap_guard`     | String           | `"off"`, `"swallow"`, `"mask"` (see below)     | `"off"`     |
| `win_tap_window_ms` | Integer          | 10 to 2000 (see below)                         | `200`       |

A key that Windows or another application already uses, and so cannot be registered in `keys` (the warning shows `error 1409`), such as `Win+A` (`"W-a"`), goes in `hook_keys`. Furler receives `hook_keys` with a keyboard hook, and does not use a hook when the list is empty. The hook does not work while a window with administrator rights is in front. To call Furler only with `hook_keys` (without the default `Ctrl+Win+I`), write `keys = []` together with at least one valid `hook_keys` key; Furler accepts this without a warning.

```toml
[hotkey]
keys = ["W-C-i"]
hook_keys = ["W-a"]
```


#### Replayed Win taps (`win_tap_guard`)

When you use the `hook_keys` key `Win+A` while Emacs is in front, the Start menu may open when you release Win. Emacs swallows the Win press with its own keyboard hook. If no other key reaches Emacs between pressing and releasing Win, Emacs replays the Win press and release right after the release (to open the Start menu). Furler swallows the hotkey, so `A` never reaches Emacs and the replay happens. This was confirmed in the Emacs source (`funhook` in `src/w32fns.c`) and in the log of a diagnostic build.

`win_tap_guard` selects how Furler handles this. The default is `off`.

| Value     | Behavior                                                                                                                                    |
|-----------|---------------------------------------------------------------------------------------------------------------------------------------------|
| `off`     | Does nothing                                                                                                                                |
| `swallow` | Swallows the Win press and release that another program injects within `win_tap_window_ms` (default 200) milliseconds after you release Win |
| `mask`    | Injects a mask key (`vkE8`) at that Win press. Experimental; the Start menu may still open                                                  |

```toml
[hotkey]
hook_keys = ["W-a"]
win_tap_guard = "swallow"
```

- If you start Emacs after Furler, the hook of Emacs runs first and the real `Win+A` does not reach Furler (Emacs injects Win and `A` again). Furler treats the injected hotkey that arrives right after an injected Win (an input whose extra information is 0; AutoHotkey injections are not covered) as real input. The start order does not matter
- It acts only after a `hook_keys` key has been matched while Win is held. It does not interfere with a lone Win tap that has not matched (the action that opens the Start menu)
- `win_tap_window_ms` (10 to 2000; default `200`) is the time after you release Win during which a Win press counts as a replay. Increase it if Emacs is slow and the replay is late (when the Start menu opens). If it is too large, the next real Win press is mistaken for a replay
- `swallow` may swallow a Win that another program injects within that time by mistake. That is why it is not the default
- With `mask`, nothing guarantees that the injection comes before the replayed Win release. In a log from a real machine, the AutoHotkey script `~LWin::Send("{Blind}{vkE8}")` ran 3 ms after the replayed release and did not prevent the Start menu
- A way to handle this outside Furler is the Emacs setting `(setq w32-pass-lwindow-to-system nil)`. Emacs then no longer passes a lone Win tap to the system. It does not change Furler's behavior, so it is the recommended method if you use it only with Emacs. The drawback is that a lone Win tap no longer opens the Start menu while Emacs is in front


### Key bindings

`[keys.bindings]` assigns a function to each key (`"key" = "function"`; the value is a string, not an array). You can assign several keys to one function. A key you write replaces the default assignment of the same key. Default keys you do not write stay.

```toml
[keys.bindings]
"C-j" = "move_down"          # Adds C-j to the default Down and C-n
"C-n" = "quit"               # Replaces the default of C-n (move_down) with quit
"C-z" = "block"              # Assigns C-z to no function, and does not pass it to the input box
"C-a" = "passthrough"         # Removes the default of C-a (caret_home) and passes C-a to the input box
```


#### Writing keys

A key is written Emacs-style: modifier prefixes followed by the key name (`"C-S-a"`). `[hotkey]` uses the same notation.

- Modifier prefixes: `C-` (Ctrl), `S-` (Shift), `A-` (Alt), `W-` (Win). Write them in upper case, in any order. Examples: `"C-a"`, `"C-S-a"`, `"A-x"`, `"W-C-i"`
- Key names: `a` to `z`, `0` to `9`, `F1` to `F24`. Case is ignored. Shift is specified only with `S-` (`"C-A"` is Ctrl+A, not Ctrl+Shift+A)
- Named keys: `Enter`, `Esc`, `Space`, `Tab`, `Backspace`, `Delete`, `Insert`, `Home`, `End`, `PageUp`, `PageDown`, `Up`, `Down`, `Left`, `Right`. You can enclose a name in `<` and `>` (`"C-<f5>"`). The Emacs names `RET`, `SPC`, `TAB`, and `ESC` also work. Emacs `DEL` is Backspace, but in Furler it is Delete
- Symbol keys: write the character itself (`"C-;"`, `"C-/"`, `"C-\\"`, `"C-["`) or a name (`Plus`, `Minus`, `Comma`, `Period`, `Slash`, `Backslash`, `Semicolon`, `Quote`, `Backquote`, `LBracket`, `RBracket`; `Equal` and the character `=` mean the same key as `Plus`). In TOML, write a backslash twice (`\\`)
- **The hyphen `-` and plus `+` keys**: write `"C--"` or `"C-Minus"` (Ctrl and `-`), and `"C-+"` or `"C-Plus"` (Ctrl and `+`). You do not need a virtual key code
- Virtual key codes: write a key without a name as `vk:` followed by a decimal number or a hexadecimal number with `0x` (`"vk:0xE2"`, `"C-vk:226"`). You cannot specify modifier keys, mouse buttons, or the IME-processing mark (0xE5)

The characters and names of symbol keys correspond to the key positions of the US layout (virtual keys `VK_OEM_*`). On a Japanese keyboard they correspond as follows (values recorded on one Japanese keyboard; for the symbol keys from `¥` to `]`, the pressed keys were matched by scan code). You cannot write the characters `:`, `^`, and `@`. Use the notation in the right column.

| Key on a Japanese keyboard | Virtual key code | Notation                     |
|----------------------------|------------------|------------------------------|
| `¥`                        | 0xDC             | `"C-\\"`, `"C-Backslash"`    |
| `;`                        | 0xBB             | `"C-Plus"` (same as `"C-+"`) |
| `:`                        | 0xBA             | `"C-;"`, `"C-Semicolon"`     |
| `^`                        | 0xDE             | `"C-'"`, `"C-Quote"`         |
| `@`                        | 0xC0             | ``"C-`"``, `"C-Backquote"`   |
| `[`, `]`                   | 0xDB, 0xDD       | `"C-["`, `"C-]"`             |
| `ろ` (`\` and `_`)         | 0xE2             | `"C-vk:0xE2"`                |
| `-`                        | 0xBD             | `"C--"`, `"C-Minus"`         |
| Muhenkan, Henkan           | 0x1D, 0x1C       | `"vk:0x1D"`, `"vk:0x1C"`     |
| Hiragana                   | 0xF0, 0xF2       | `"vk:0xF0"`, `"vk:0xF2"`     |
| Hankaku/Zenkaku            | 0xF3, 0xF4       | `"vk:0xF3"`, `"vk:0xF4"`     |

We have not confirmed whether the Muhenkan, Henkan, and Hankaku/Zenkaku keys reach the input box while the IME is on.

You cannot assign keys that only type a character (letters, digits, and symbols without a modifier, and `Space`) or keys that contain `Win`. Furler ignores them with a warning.


#### Default key range and disabling keys

`defaults` selects the range of default keys.

| Value   | Default keys                                                  |
|---------|---------------------------------------------------------------|
| `all`   | All (default)                                                 |
| `basic` | `Enter`, `Esc`, the four arrow keys, `PageUp`, and `PageDown` |
| `none`  | None (`Enter` is removed too)                                 |

```toml
[keys]
defaults = "basic"

[keys.bindings]
"C-n" = "move_down"
"C-p" = "move_up"
```

Besides the function names, `[keys.bindings]` accepts two special values.

- `"block"` assigns the key to no function and does not pass it to the input box. Besides removing a default key, you can use it to block the standard editing keys of the input box (such as `"C-z"` (undo) and `"C-x"` (cut)). Keys are not blocked during IME conversion
- `"passthrough"` removes the default assignment of the key and passes the key to the input box as usual

`"none"` is not accepted in `[keys.bindings]`. Furler ignores that line with a warning that points to `block` and `passthrough`.

The values of `[keys.apps]` are a different vocabulary: the `name` of a `[[launch.apps]]`. In `[keys.apps]`, `"block"` and `"none"` are treated as application names, not as special values.

- If you write the same key twice in different notations (`"C-a"` and `"C-A"`) with the same value, Furler treats them as one. With different values, Furler ignores the specification of that key and shows a warning
- Furler shows a warning if no key is assigned to `execute` (for example, when `defaults = "none"` removes `Enter`)
- Furler reads only `defaults`, `bindings`, and `apps` directly under `[keys]`. Any other key there (including a misspelled name) is ignored with an unknown-setting warning. In particular, the old notation that wrote a key directly under `[keys]` (`"C-j" = "move_down"`) is not read; Furler warns and names `[keys.bindings]`


The functions you can assign (the values of `[keys.bindings]`) and their default keys are as follows.


#### Run and select

| Function                  | Description                                                                                                                      | Default  |
|---------------------------|----------------------------------------------------------------------------------------------------------------------------------|----------|
| `execute`                 | Runs the selected target                                                                                                         | `Enter`  |
| `start_args_input`        | Enters the argument input mode (the extension decides the target)                                                                | `Tab`    |
| `start_external_launcher` | Enters the External Launcher mode to choose from a list what opens the target (from the normal list and the argument input mode) | `C-Tab`  |
| `toggle_run_mode`         | Turns the run mode on and off                                                                                                    | `F4`     |
| `toggle_select`           | Toggles the selection (multiple selection)                                                                                       | `Insert` |
| `clear_selection`         | Clears the selection                                                                                                             | `C-d`    |
| `copy_path`               | Copies the full path of the target to the clipboard                                                                              | `C-S-c`  |
| `close_window`            | Closes the window                                                                                                                | `Esc`    |
| `quit`                    | Quits Furler                                                                                                                     | `C-q`    |


#### Moving in the list and the input box

| Function                    | Description                                    | Default                       |
|-----------------------------|------------------------------------------------|-------------------------------|
| `move_up`, `move_down`      | Moves up and down in the results               | `Up`, `C-p`, `Down`, `C-n`    |
| `move_first`, `move_last`   | Moves to the first and last result             | `C-Home`, `C-End`             |
| `page_up`, `page_down`      | Moves one page up and down in the results      | `PageUp`, `PageDown`          |
| `caret_left`, `caret_right` | Moves the input box caret left and right       | `Left`, `C-b`, `Right`, `C-f` |
| `caret_home`, `caret_end`   | Moves the input box caret to the start and end | `C-a`, `C-e`                  |


#### Indexes and search methods

| Function                   | Description                                      | Default        |
|----------------------------|--------------------------------------------------|----------------|
| `index_1` to `index_9`     | Switches to the 1st to 9th index                 | `A-1` to `A-9` |
| `next_index`, `prev_index` | Switches to the next and previous index          | `F3`, `S-F3`   |
| `next_search_mode`         | Switches the search method                       | `F2`           |
| `cycle_kind_filter`        | Cycles through all, files only, and folders only | `F6`           |

While `cycle_kind_filter` filters the results, the status row shows `Files` or `Folders`. Every time the window is shown, the filter returns to all. It does not switch in the run mode and the argument input mode.


#### Maintenance

| Function        | Description                | Default      |
|-----------------|----------------------------|--------------|
| `reload_config` | Reloads the settings       | `F5`         |
| `rebuild_index` | Rebuilds the index         | `C-F5`       |
| `save_snapshot` | Saves the index (snapshot) | `C-s`        |
| `clear_history` | Clears the history         | `C-S-Delete` |

`[keys.apps]` assigns the `name` of an `[[launch.apps]]` to each key (`"key" = "name"`; the value is a string). Names match without regard to case. External applications have no default keys (see the section on external applications).

```toml
[keys.apps]
"C-A-e" = "Editor"
```


### Search

Furler splits the search text into words at half-width spaces and finds the items that match all words (AND). It ignores the case of ASCII letters. A full-width space is not a separator; it is compared as a character.

`[search]` specifies the search methods and the limits of the search text.

| Key                   | Type             | Description                                             | Default                              | Notes                                     |
|-----------------------|------------------|---------------------------------------------------------|--------------------------------------|-------------------------------------------|
| `modes`               | Array of strings | Array of search methods. The first is the default       | `["substring", "wildcard", "regex"]` | `next_search_mode` switches in this order |
| `max_query_chars`     | Integer          | Maximum number of characters in the search text         | `1024`                               | 1 to 1024                                 |
| `regex_and`           | String           | AND behavior of the regular expression mode             | `"off"`                              | `"space"`, `"bracket_aware"` (see below)  |
| `regex_and_max_terms` | Integer          | Maximum number of terms when `regex_and` is not `"off"` | `8`                                  | 1 to 1000                                 |
| `kind_order`          | String           | The order in which result kinds are compared            | `"none"`                             | `"folders_first"`, `"files_first"`        |

- The values of `modes` are `"substring"` (partial match), `"wildcard"` (wildcard), and `"regex"` (regular expression). You can reorder them and list only some. An empty array, an unknown name, or a duplicate is an error: Furler shows a warning and uses the default order
- `regex_and` set to `"off"` makes the regular expression mode treat the whole search text (including half-width spaces) as one regular expression. `"space"` separates terms at half-width spaces and matches only names that match every term (write a space inside a term as `\x20`). `"bracket_aware"` works like `"space"`, but does not separate at a space inside `[ ]` or right after `\`
- Search text that exceeds `regex_and_max_terms` is treated as invalid. Writing `regex_and_max_terms` while `regex_and` is `"off"` shows a warning, because the key is not used
- `kind_order` set to `"none"` does not order by kind. `"folders_first"` puts folders first and `"files_first"` puts files first. The kind is compared after the history value, and results with different history values are not reordered. A junction counts as a folder, and a link to a file counts as a file


### History

While `[history] enabled` is `true` (default), Furler puts frequently used and recently used targets at the top of the results. With `false`, it does not use the history and sorts in ascending order of name and path. The history holds only the path, the run count, and the last run time. It does not record search text. To clear the history, use `clear_history` (default `C-S-Delete`).


### Log

Notices, warnings, and errors are appended to `%LOCALAPPDATA%\Furler\furler.log`. Before the file exceeds 1 MiB, it is moved to `furler.log.1` and `furler.log.2`; two old generations are kept.

| Key     | Type   | Description                                                                                                                                               | Default  |
|---------|--------|-----------------------------------------------------------------------------------------------------------------------------------------------------------|----------|
| `level` | string | Lowest severity written to the log: `"info"` (notices, warnings, errors), `"warn"` (warnings, errors), or `"error"`. Warnings on the screen do not change | `"info"` |

```toml
[log]
level = "warn"
```


### Window and appearance

`[ui]` specifies how the window is displayed.

| Key             | Type    | Description                                              | Default    |
|-----------------|---------|----------------------------------------------------------|------------|
| `close_on_blur` | Boolean | Closes the window when another window comes to the front | `false`    |
| `style`         | String  | Appearance style (`"modern"`, `"classic"`; see below)    | `"modern"` |
| `theme`         | String  | `"system"` (follows the OS), `"light"`, `"dark"`         | `"system"` |
| `ime_live`      | Boolean | Updates the results during IME conversion too            | `false`    |


#### Styles

`[ui] style` selects a set of default appearance values. `"modern"` looks close to Windows 11, and `"classic"` is the conventional look. The default is `"modern"`. Write `style = "classic"` to return to the conventional look.

| Item                           | `"modern"`                 | `"classic"`                      | Notes                                                                                    |
|--------------------------------|----------------------------|----------------------------------|------------------------------------------------------------------------------------------|
| Corners (`corner`)             | `"round"`                  | `"system"` (square)              | With `"round"`, Windows rounds the corners and draws the border and shadow               |
| Window border (`border_width`) | `0`                        | `1`                              | none                                                                                     |
| Padding (`padding`, `gap`)     | `12`, `8`                  | `8`, `4`                         | `"modern"` uses multiples of 4. You can change each value                                |
| Colors                         | Derived from the OS colors | OS colors and a built-in dark    | "Colors" below                                                                           |
| Selected row                   | Light fill and a left bar  | The conventional selection color | "Selected row" below                                                                     |
| Row under the pointer          | Filled with a light color  | Not filled                       | `[ui.list] hover`. The color is `[ui.list.colors] hover_background`                      |
| Line under the input box       | Accent line, thickness 2   | None                             | Turn it off with `[ui.input] focus_line = false`. The color is `[ui.input.colors] focus` |
| Font                           | Segoe UI Variable family   | OS font                          | "Fonts" below                                                                            |

- Padding (`"modern"`): `12` and `8` are multiples of 4, following the layout guidance of Windows 11
- Colors (`"modern"` light): Derived from the OS colors (background `COLOR_WINDOW`, text `COLOR_WINDOWTEXT`, emphasis the Windows accent color). The colors of dim text, the border, and the selected row are derived from the background and the text (dim text and emphasis have a contrast of at least 4.5 against the background)
- Colors (`"modern"` dark): The background and text come from a theme class for the dark mode (a source with no official documentation). If Furler cannot get them, it uses fixed values (`#202020`, `#EEEEEE`). The other colors are derived with the same formula. You can check the source of the background and text in the log entry `ui.dark_colors_source` (`[name: os]` or `[name: fixed]`)
- Mark and error color (`mark`): The OS has no source for it, so it is a fixed value: `#C42B1C` for light and `#FF99A4` for dark (you can change it with `mark`)
- Selected row: `"modern"` fills the selected row with a color made by mixing a little black (light) or white (dark) into the list background (4 %, 6 %). It keeps the text color and draws a bar in the Windows accent color at the left edge. The row under the pointer gets the same light fill (turn it off with `[ui.list] hover = false`). `"classic"` uses the conventional selection color, with no bar and no pointer fill (`[ui.list] hover = true` fills the row under the pointer)
- Rounded corners: `"modern"` also rounds the corners of the selected row, the row under the pointer, and the input box (radius 4 for `corner = "round"`, 2 for `"small"`, and square for `"square"` and `"system"`; at 96 DPI)
- Fonts: `"modern"` uses Segoe UI Variable (or Segoe UI) and, for Japanese, Yu Gothic UI (or Meiryo UI), at 10.5 points (9 points for the status row). `"classic"` uses the OS font
- Line under the input box (`"modern"`): draws a line in the Windows accent color (thickness 2)
- Each item is decided in this order: the setting of the area, the overall setting, the default of the style, and the value of the OS. You can choose a style and rewrite only the items you want to change (example: `corner = "round"` with `style = "classic"`)


#### Window and status row

`[ui.window]` specifies the position and border of the window. The background material and transparency are in `[ui.backdrop]` (below).

| Key                 | Type    | Description                                                                       | Default              |
|---------------------|---------|-----------------------------------------------------------------------------------|----------------------|
| `remember_position` | Boolean | Remembers the position to which you moved the window, for each monitor            | `false`              |
| `title_bar`         | Boolean | Shows the standard Windows title bar ("Furler" and the close button)              | `false`              |
| `padding`           | Integer | Padding from the edge of the window to the content (0 to 64; in pixels at 96 DPI) | Depends on the style |
| `border_width`      | Integer | Thickness of the border that Furler draws (0 to 8; 0 means no border)             | Depends on the style |
| `gap`               | Integer | Gap between the input box, the list, and the status row (0 to 32)                 | Depends on the style |
| `corner`            | String  | Corner shape (`"system"`, `"round"`, `"small"`, `"square"`)                       | Depends on the style |

- When you enable remembering the position, Furler saves the position to `%LOCALAPPDATA%\Furler\window_pos.toml`
- `[ui.status] visible = false` hides the status row at the bottom of the window (search mode, index name, count, warnings). The window becomes shorter by that row. While it is hidden, warnings do not appear on screen and remain only in the log (`furler.log`). However, the row appears while there is a temporary message for it (the next item), except for `Starting...`. The default is `true`
- The following messages replace the format of the first line of the status row: why a launch failed, why the External Launcher mode cannot be entered, an error in the search text, and the hint shown when no call key is available (until you change the input). If a launch does not finish within 500 milliseconds, `Starting...` appears in the same place
- You can move the window by dragging the border, the padding, or the gaps between parts. Dragging the input box, the list, or the status row does not move it
- When the Furler theme is dark, the title bar uses dark colors. With high contrast, it follows the colors of the OS


#### Window size, position, and monitor

`[ui.window.placement]` specifies the monitor on which the window appears, the size of the window, and its position. If you write nothing, the window appears as before: on the monitor of the active window, at half the width of the work area, centered horizontally, and with its top edge at 20 % of the work area height.

| Key       | Type              | Description                                                                           | Default    |
|-----------|-------------------|---------------------------------------------------------------------------------------|------------|
| `monitor` | Integer or string | Monitor on which to show the window (`"active"`, `"cursor"`, or a number such as `2`) | `"active"` |
| `width`   | Integer or string | Width of the window (`"auto"`, a pixel value, or a percentage such as `"60%"`)        | `"auto"`   |
| `height`  | Integer or string | Height of the window (`"auto"`, a pixel value, or a percentage such as `"50%"`)       | `"auto"`   |
| `left`    | Integer or string | Left edge of the window (`"center"`, a pixel value, or a percentage such as `"10%"`)  | `"center"` |
| `top`     | Integer or string | Top edge of the window (`"center"`, a pixel value, or a percentage such as `"20%"`)   | `"20%"`    |

- `monitor`: `"active"` is the monitor of the foreground window when you call Furler. `"cursor"` is the monitor that has the mouse cursor (if Furler cannot get the cursor position, it uses `"active"`). A number `N` is the monitor whose display device name is `\\.\DISPLAYN`. The number is not always the same as the number that Windows shows in Settings > System > Display > Identify, and the primary monitor is not always number 1. Check the numbers with `furler-inspect.exe --monitors` (see below). If no monitor has the number, Furler uses the monitor of the active window and shows a warning once (until you reload the settings)
- `width`: `"auto"` is 50 % of the work area width, within 640 to 1,100 pixels at 96 DPI. A pixel value (320 to 7,680) is in pixels at 96 DPI, and Furler scales it to the DPI of the monitor. A percentage (20 % to 100 %) is a percentage of the work area width
- `height`: `"auto"` shows `[ui.list] rows` rows in the list (default 10). A pixel value (1 to 16,384, at 96 DPI) or a percentage (1 % to 100 % of the work area height) sets the number of rows in the list to the number that fits: Furler subtracts the height of the other parts (the input box, the status row, the padding, and the gaps) from the height, divides by the height of one row, and rounds down (1 to 30 rows). `rows` is not used then, and the window can be shorter than the specified height by less than one row. The specified height does not include the title bar (`title_bar = true`), or the status row that appears for a temporary message while the status row is hidden by the setting
- `left` and `top`: `"center"` centers the window in the work area. A pixel value (0 to 16,384, at 96 DPI) is the distance from the left (top) edge of the work area. A percentage (0 % to 100 %) is a percentage of the work area width (height) from that edge
- Write a percentage as a string of 1 to 3 digits and `%`, such as `"60%"`. Decimals (`"12.5%"`) and spaces (`"60 %"`) are invalid. Words are not case-sensitive, and spaces around them are ignored
- A window that is larger than the work area, or that sticks out of it, is moved and shrunk to fit. An invalid value is reported as a warning, and only that item returns to its default
- With `remember_position = true`, the position that you saved for that monitor takes priority over `left` and `top`. Furler does not save the size
- When you reload the settings while the window is shown, Furler recalculates the size and keeps the position to which you moved the window

Example: show a wide window near the top of the monitor that has the mouse cursor.

```toml
[ui.window.placement]
monitor = "cursor"
width = "60%"
height = "50%"
top = "10%"
```

Example: a fixed size at the center of monitor 2.

```toml
[ui.window.placement]
monitor = 2
width = 900
height = 600
top = "center"
```


#### List rows and scrollbar

`[ui.list] rows` is the number of result rows (1 to 30; default `10`).

`[ui.list] scrollbar = true` shows a vertical scrollbar at the right edge of the list of results. The default is `false` (no scrollbar), and the list looks and works as before.

- The bar appears only while the number of results is larger than the number of rows that the list shows (`[ui.list] rows`, or the number that follows from `[ui.window.placement] height`). While all results fit, no bar appears and the rows keep their width. The same applies to the list of methods in External Launcher mode
- The length of the thumb shows how much of the results the list shows, and the position of the thumb shows where you are. The thumb is never shorter than 16 pixels at 96 DPI
- You can drag the thumb, click the empty part of the bar (the list moves by the number of rows that it shows), and turn the mouse wheel over the bar (the same amount as over the list). These operations do not change the current result, and the keyboard focus stays in the input box
- `"classic"` shows the standard Windows scrollbar, with arrow buttons (an arrow moves the list by one row), and uses the OS theme for its colors. The bar does not follow the dark theme of Furler
- `"modern"` shows a thin bar without arrows (8 pixels wide at 96 DPI). Furler draws it: a thumb with rounded ends, in a color between the list background and the text color. The thumb becomes darker and wider while the pointer is over the bar or while you drag it. With high contrast, the thumb uses the text color of the OS
- Windows has no standard scrollbar in the Windows 11 style, so Furler draws the bar of `"modern"` itself
- After you reload the settings, Furler changes the bar without a restart

```toml
[ui.list]
scrollbar = true
```


#### Icons

`[ui.icons]` specifies the icons.

| Key             | Type              | Description                                                            | Default                            |
|-----------------|-------------------|------------------------------------------------------------------------|------------------------------------|
| `enabled`       | Boolean           | Shows icons                                                            | `true`                             |
| `size`          | Integer or string | Icon size (`"auto"`, or 12 to 64)                                      | `"auto"`                           |
| `min_size`      | Integer           | Minimum size when `"auto"` (12 to 64)                                  | `16`                               |
| `scaling`       | String            | How icons are reduced (see below)                                      | `"smooth_cached"`                  |
| `cache_entries` | Integer           | Number of reduced icons kept in memory (32 to 65536)                   | `256`                              |
| `cache_dir`     | String            | Where reduced icons are saved (a path that starts with a drive letter) | `%LOCALAPPDATA%\Furler\icon_cache` |

- `size = "auto"` uses the largest standard size (16, 20, 24, 32, 40, 48, 64) that is not above the text height of the list. It does not go below `min_size`

When Windows has an image of the same size as the size at which the icon is drawn (the size after display scaling), Furler draws that image as it is, whatever the method. When it does not (for example, 36 pixels for `[ui.icons] size = 24` at 150 % scaling), Furler reduces the icon with the method of `[ui.icons] scaling`.

| Value             | Method                                                                         | Quality               |
|-------------------|--------------------------------------------------------------------------------|-----------------------|
| `"fast"`          | Reduces with a Windows drawing function. The fastest                           | Rough edges           |
| `"smooth"`        | Reduces by area averaging. Reduces every time it draws                         | Smooth                |
| `"smooth_cached"` | Same as `"smooth"`. Keeps the reduced icons and saves them to `cache_dir`      | Smooth                |
| `"none"`          | Does not reduce. Draws an image not larger than the drawing size at the center | Sharp (drawn smaller) |

`"smooth_cached"` keeps up to `cache_entries` reduced icons in memory (up to 256 MiB of pixels in total) and saves them to `icons.bin` in `cache_dir`. After the next launch, Furler uses the saved icons. It keeps identical icons (such as `.txt` files with the same association) as one. When a file that has an icon is updated, Furler reduces the icon again. If you delete `icons.bin`, Furler recreates it the next time it reduces icons.

For kinds whose icon is decided only by the extension association (such as `.txt` and `.pdf`), Furler gets the icon once per extension, without reading the file. For things whose icon can differ from file to file (executables, shortcuts, folders), it gets the icon for each file. When a file association changes, Furler gets the icons again.


#### Warnings

`[ui.warnings]` specifies the "some folders cannot be read" warning.

| Key                  | Type    | Description                                                 | Default |
|----------------------|---------|-------------------------------------------------------------|---------|
| `unreadable`         | Boolean | Shows the "some folders cannot be read" warning             | `true`  |
| `unreadable_seconds` | Integer | Seconds to show that warning (0 to 3600; 0: until resolved) | `10`    |

The "some folders cannot be read" warning does not show folder paths. The log keeps up to 20 paths regardless of the value of `[ui.warnings] unreadable` (`scan.skipped_folder`).


#### Background materials and transparency

`[ui.backdrop]` specifies the background material and transparency.

| Key                  | Type    | Description                                                                                                                   | Default  |
|----------------------|---------|-------------------------------------------------------------------------------------------------------------------------------|----------|
| `type`               | String  | Background material (`"none"`, `"mica"`, `"acrylic"`, `"mica_alt"`) or transparency (`"transparent"`, `"layered"`; see below) | `"none"` |
| `background_opacity` | Integer | Overall default opacity of the backgrounds (0 to 100 %; see below)                                                            | none     |
| `margin_opacity`     | Integer | Overall default opacity of the margin backgrounds (0 to 100 %; see below)                                                     | none     |
| `window_opacity`     | Integer | Opacity of the whole window for `type = "layered"` (10 to 100 %)                                                              | `80`     |

The values of `type` differ as follows.

| `type` value    | Appearance                                                           | Windows behind   | Text and icons            | Keys that apply                        |
|-----------------|----------------------------------------------------------------------|------------------|---------------------------|----------------------------------------|
| `"none"`        | Solid background                                                     | Not visible      | Opaque                    | none                                   |
| `"mica"`        | Opaque material that picks up the wallpaper colors                   | Not visible      | Opaque                    | `background_opacity`, `margin_opacity` |
| `"mica_alt"`    | Material that reflects the wallpaper color more strongly than Mica   | Not visible      | Opaque                    | `background_opacity`, `margin_opacity` |
| `"acrylic"`     | Translucent material that blurs the wallpaper and the windows behind | Visible, blurred | Opaque                    | `background_opacity`, `margin_opacity` |
| `"transparent"` | No material; only the background surfaces are see-through            | Visible as is    | Opaque                    | `background_opacity`, `margin_opacity` |
| `"layered"`     | The whole window is see-through                                      | Visible as is    | Lighter by the same ratio | `window_opacity`                       |

- Mica and Mica Alt are opaque materials, so the windows behind do not show through. To see what is behind, use `"acrylic"`, `"transparent"`, or `"layered"`
- `[ui.backdrop] type` set to `"mica"`, `"acrylic"`, or `"mica_alt"` shows a Windows material behind the window (Windows 11 2022 Update or later). On a Windows that does not support it, Furler shows the window without the material and warns
    - You choose how much the material shows through with the background opacity of each part (see "Background opacity" below). By default the inside of the input box is opaque. Inside the list and the status row, Furler puts a light layer of the background color (50 % for light, 30 % for dark) over the material, and only the material shows in the outer margins. To show only the material, write `background_opacity = 0`
    - Microsoft's guidance says Mica is for windows that stay open for a long time and Acrylic is for temporary surfaces that close soon. Furler, which you call and use briefly, is closer to the Acrylic use. While the background of an area shows through on Acrylic, accent-colored text (emphasis, the input box label) is drawn in the normal text color (writing `accent` draws it in that color)
    - Padding and layout are the same with or without a material
    - Furler does not use a material during high contrast
    - While another window is in front, Windows turns Acrylic and Mica Alt into a flat gray. Microsoft's documentation says Mica also turns solid, but no change was seen on Windows 11 build 26300
    - While "Transparency effects" of Windows is off, and while battery saver is on, the materials are solid (according to Microsoft's documentation; not checked with Furler)
- `[ui.backdrop] type` set to `"transparent"` or `"layered"` shows the windows and the wallpaper behind Furler through it, without a material (confirmed on Windows 11 build 26300). Furler, not the window behind, receives clicks on the see-through parts
    - `"transparent"` (main): makes only the background surfaces see-through. Text, border lines, icons, the caret, and the selected row (by default) stay opaque. You choose how much they show through with the same per-part background opacity as the materials (see "Background opacity" below). If you write nothing, a light layer of the background color applies (50 % for light, 30 % for dark; also for `classic`). Because there is no material blur, raise the opacity if a busy background makes the text hard to read. The default for the outer padding and the gaps between parts (the margins) is 0 %, so the color behind shows as a thin line. If that bothers you, write `margin_opacity` (example: `margin_opacity = 50`)
    - `"layered"` (simple): makes the whole window uniformly see-through with `window_opacity` (10 to 100 %; default 80). Text, icons, and the input box become lighter by the same ratio. Per-part opacity has no effect (Furler warns once if you write it). The implementation is small and reliable
    - The corner shape (`corner`), the dark mode, and the title bar work as they are
    - Furler does not make the window see-through during high contrast. If it cannot, it shows the window opaque and warns


#### Background opacity

While a background material or `"transparent"` (`[ui.backdrop] type`) is in use, Furler divides the window into three sections (the input box, the result list, and the status row). For each section you can choose, from 0 to 100 (%), the opacity of the background inside the area and of the margin around it. 0 shows only the material, and 100 is opaque. Only backgrounds show through. Text, border lines, icons, and the caret are always opaque.

- Margins are the padding at the edge of the window (`padding`) and the gaps between parts (`gap`). The upper and lower sections each take half of a gap. The inner padding of the input box (`padding_x`, `padding_y`) belongs to the inside of the input box
- While the status row is hidden, the list section extends to the bottom

| Key                                                          | Type    | Part                         | When not specified                                                                          |
|--------------------------------------------------------------|---------|------------------------------|---------------------------------------------------------------------------------------------|
| `[ui.backdrop] background_opacity`                           | Integer | Overall default inside areas | The style default (below)                                                                   |
| `[ui.backdrop] margin_opacity`                               | Integer | Overall default of margins   | `[ui.backdrop] background_opacity`                                                          |
| `[ui.input] background_opacity`                              | Integer | Inside the input box         | The overall default                                                                         |
| `[ui.list] background_opacity`                               | Integer | Inside the list              | The overall default                                                                         |
| `[ui.status] background_opacity`                             | Integer | Inside the status row        | The overall default                                                                         |
| `margin_opacity` in `[ui.input]`, `[ui.list]`, `[ui.status]` | Integer | Margin of each section       | `[ui.backdrop] margin_opacity`                                                              |
| `[ui.list.selection] background_opacity`                     | Integer | Selected row                 | `100` (for `modern` and `"transparent"`, the value of `background_opacity` if you wrote it) |

- The defaults are `100` inside the input box and `0` for the margins. Inside the list and the status row, a light layer of the background color (`50` for light, `30` for dark) applies when a material or `"transparent"` is in use. `"classic"` and `"modern"` use the same layer
- A background color does not change the opacity. If you write a background color but no opacity, the area keeps the default opacity above, and the material shows through the color. Write an opacity (for example `background_opacity = 100`) to paint the area opaque. This differs from version 0.1.x, where a background color made the area opaque. `furler-inspect --migrate-config` keeps the old look by adding `background_opacity = 100` where it is needed
- With `[ui.list.selection] background_opacity = 0`, you can tell the selected row only by its text color (`foreground` of `[ui.list.selection]`)
- Windows draws the material of the title bar (`title_bar = true`), so opacity does not apply to it
- If you write an opacity while no background material is in use (`type = "none"` or `"layered"`, or Windows does not support it), Furler warns once that it is not used
- If you set every part to `100`, Furler warns once that the material is not visible

```toml
[ui.backdrop]
type = "mica"
background_opacity = 70        # 70 % inside the input box, the list, and the status row
margin_opacity = 30            # 30 % for the surrounding margins

[ui.list]
margin_opacity = 0             # Only the margin around the list shows just the material
```


#### Fonts

`[ui.font]` specifies the overall font. You can specify it for each area with `[ui.input.font]`, `[ui.list.font]`, and `[ui.status.font]` (the input box, the result list, and the status row).

| Key             | Type                       | Description                                                                                                        |
|-----------------|----------------------------|--------------------------------------------------------------------------------------------------------------------|
| `face`          | String or array of strings | A font name or an array of font names for alphanumeric characters and so on. Furler uses the first installed one   |
| `cjk_face`      | String or array of strings | A font name or an array of font names for Japanese, Chinese, and Korean characters. If omitted, Furler uses `face` |
| `size`          | Integer or decimal         | Size (in points; 6 to 72; decimals in steps of 0.1 such as `10.5` are allowed)                                     |
| `same_as_input` | Boolean                    | `[ui.list.font]` only. With `true`, the list inherits `face` and `size` from the input box                         |

- The input box (including the labels `Args:`, `Run:`, and `External Launcher:`) uses a single font. `[ui.input.font]` reads only `face` and `size` (`cjk_face` gets a warning as an unknown key)
- Items you do not specify for an area are inherited, item by item, from the overall setting, the font of the style, and the OS font, in this order
- If none of the fonts you specify is installed, Furler uses the inherited font and shows a warning. If only some are missing, Furler uses the first installed font
- In the list and the status row, Japanese characters use `cjk_face` and other characters use `face`. A row that uses two fonts is drawn with the baselines aligned

```toml
[ui.font]
face = ["Consolas", "Yu Gothic UI"]
cjk_face = ["BIZ UDGothic", "Meiryo UI"]
size = 10

[ui.input.font]                  # The input box has only face and size
face = ["Consolas"]
size = 12

[ui.list.font]
same_as_input = true             # Matches face and size of the list to the input box
cjk_face = ["Yu Gothic UI"]      # A different font for Japanese characters only
```


#### Colors

`[ui.colors]` specifies the overall colors. Per-area settings go in `[ui.input.colors]`, `[ui.list.colors]`, and `[ui.status.colors]`. Write a value as `"#RRGGBB"` (hexadecimal; case is ignored). `#RGB` and a form without `#` are errors.

| Key                | Type   | Description                             | Where you can specify it             |
|--------------------|--------|-----------------------------------------|--------------------------------------|
| `background`       | String | Background                              | Overall, input box, list, status row |
| `foreground`       | String | Text                                    | Overall, input box, list, status row |
| `dim`              | String | Inconspicuous text such as paths        | Overall, list, status row            |
| `accent`           | String | Emphasis                                | Overall, list, status row            |
| `mark`             | String | Marks and errors                        | Overall, list, status row            |
| `border`           | String | Border                                  | Overall, input box                   |
| `label`            | String | Label of the input box                  | Input box                            |
| `caret`            | String | Caret of the input box                  | Input box                            |
| `focus`            | String | Color of the line under the input box   | Input box                            |
| `hover_background` | String | Background of the row under the pointer | List                                 |

- You can specify the background of the input box separately from the background of the list
- The colors of the selected row are in `[ui.list.selection]` (`background`, `foreground`, `indicator_color`; see "Matching Windows colors")
- If you omit `caret`, the caret is drawn in the text color of the input box while a background material or `backdrop = "transparent"` is in use. While no material is in use, it stays the Windows caret (the inverse of the background color)
- Colors you do not specify for an area are inherited, item by item, from the overall setting and then from the colors of the style and theme (`theme`)
- While high contrast is on, Furler ignores color settings and uses the OS colors (font and padding settings still apply)

```toml
[ui.colors]
background = "#202020"
foreground = "#E0E0E0"

[ui.list.selection]
background = "#264F78"

[ui.input.colors]
background = "#303030"
```


#### Matching Windows colors

Instead of `"#RRGGBB"`, a color item can take the name of a Windows color. Names are case-insensitive.

| Name                     | Color                                                                                                           |
|--------------------------|-----------------------------------------------------------------------------------------------------------------|
| `windows_accent`         | The accent color of "Personalization > Colors" in the Settings app (for fills; dark for light, bright for dark) |
| `windows_accent_base`    | The accent color itself (the same as the text selection background of Windows 11 input fields)                  |
| `windows_highlight`      | The text selection background of Windows (`COLOR_HIGHLIGHT`)                                                    |
| `windows_highlight_text` | The text on it (`COLOR_HIGHLIGHTTEXT`)                                                                          |

- `windows_highlight` does not follow the accent color (we confirmed on Windows 11 that it stays the same color when you change the accent). To match the accent color, use `windows_accent`
- Furler reads the accent color from the registry (`HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent\AccentPalette`). Because the value is undocumented, if Furler cannot read it, it shows a warning and uses the default color for that item
- A color change in the Settings app is applied without a restart
- While high contrast is on, Furler uses the OS colors, not the names or the ratio

Filling the selected row with the accent color as it is would be too strong. `[ui.list.selection] background_strength` (0 to 100) specifies the percentage (%) of the selected-row background that is mixed into the list background. 100 means no mixing. If you do not specify it, the value is 20 when the background is a Windows color name and 100 otherwise.

- If you omit `[ui.list.selection] foreground` and the background is `windows_accent`, `windows_accent_base`, or `windows_highlight`, the text keeps its default color. If the contrast against the background is below 4.5, Furler uses whichever of black and white is easier to read. `foreground = "auto"` applies the same rule to a `"#RRGGBB"` background
- `[ui.list.selection] indicator` (`"bar"` or `"none"`) selects the vertical bar at the left edge of the selected row (a look close to the Windows 11 list). If you do not specify it, `"modern"` draws the bar and `"classic"` does not. The color is `[ui.list.selection] indicator_color` (if omitted, the Windows accent color for `"modern"`, or the color of `accent` if you wrote it), and the width is `indicator_width` (1 to 8; pixels at 96 DPI; default 3). The bar is drawn opaque and does not move the text

```toml
# A light fill with the accent color (the ratio is 20)
[ui.list.selection]
background = "windows_accent"

# A fill with the accent color itself (the text gets a readable color)
[ui.list.selection]
background_strength = 100

# A look close to the Windows 11 list (the default of `"modern"`. An example that gives `"classic"` the same look. For dark, use "#FFFFFF" and 6)
[ui.list.selection]
background = "#000000"
background_strength = 4
indicator = "bar"
indicator_color = "windows_accent"
```

The three examples above are separate settings (do not write the same tables on top of each other).


#### Padding and heights

Write padding and gap values in pixels at 96 DPI. They scale with the DPI of the monitor. For a value out of range, Furler uses the inherited value (the default of the style) for that item only and shows a warning. The defaults below are the values of `"modern"`, and the values of `"classic"` are in parentheses.

| Key                                       | Type              | Description                                                                              | Range and default            |
|-------------------------------------------|-------------------|------------------------------------------------------------------------------------------|------------------------------|
| `[ui.input] border_width`                 | Integer           | Thickness of the border of the input box                                                 | 0 to 8, `1` (`1`)            |
| `[ui.input] padding_x`, `padding_y`       | Integer           | Inner padding of the input box, horizontal and vertical                                  | 0 to 32, `8`, `8` (`6`, `6`) |
| `[ui.input] label_gap`                    | Integer           | Gap between the label (`Args: ...`, `Run:`, `External Launcher: ...`) and the typed text | 0 to 32, `8` (`8`)           |
| `[ui.list] row_padding`                   | Integer           | Top and bottom padding of a result row                                                   | 0 to 16, `4` (`3`)           |
| `[ui.list] line_spacing`                  | Integer           | Line spacing of the list (added to the text height)                                      | 0 to 32, `8` (`6`)           |
| `[ui.list] row_height`                    | Integer or string | Height of one result                                                                     | 12 to 128, `"auto"`          |
| `[ui.input] height`                       | Integer or string | Height of the input box (including the border)                                           | 16 to 128, `"auto"`          |
| `[ui.status] row_padding`, `line_spacing` | Integer           | Top and bottom padding and line spacing of the status row                                | `4`, `8` (`3`, `6`)          |

- If you omit `[ui.input] border_width`, the default of the style applies. `[ui.window] border_width` does not change the border of the input box. The ranges of `[ui.status]` are the same as those of `[ui.list]`

The icon size (`[ui.icons] size`) and the heights of rows and the input box are also written in pixels at 96 DPI.

- `row_height = "auto"` uses the larger of the text height plus the line spacing and the icon size
- `height = "auto"` is derived from the text height, the top and bottom padding, and the border
- If the height you specify is too small to draw the text (and, for rows, the icon) without clipping, Furler rounds it up to the required height and shows a warning

`padding`, `border_width`, and `gap` of `[ui.window]` are as in the table in "Window and status row". This is an example that makes the padding minimal.

```toml
[ui.window]
padding = 0
gap = 0

[ui.input]
padding_x = 0
padding_y = 0

[ui.list]
row_padding = 0
line_spacing = 0

[ui.status]
row_padding = 0
line_spacing = 0
```


#### Row and status formats

The result rows and the status row use a format that is a list of elements, so you can rearrange their content and order. If you write no format, the default format is used.

- `[[ui.list.line]]`: the format of the row of one result. Writing several makes one result span several lines
- `[[ui.status.line]]`: the format of the status row. Writing several makes the status span several lines

A line is written with `elements` (an array of elements). An element is a table whose `type` gives its kind.

```toml
[[ui.list.line]]
elements = [
  { type = "mark", suffix = " " },
  { type = "icon" },
  { type = "name", max_width = 60, ellipsis = "..." },
  { type = "fill" },
  { type = "dir", color = "dim", truncate = "start" },
]

[[ui.status.line]]
elements = [
  { type = "mode", suffix = " " },
  { type = "index", prefix = "[", suffix = "]" },
  { type = "fill" },
  { type = "count" },
]
```


##### Element types

| Type        | Description                                                   | Usable in  |
|-------------|---------------------------------------------------------------|------------|
| `mark`      | Selection mark                                                | Result row |
| `icon`      | Icon                                                          | Result row |
| `name`      | File name                                                     | Result row |
| `dir`       | Directory that holds the file                                 | Result row |
| `kind`      | Kind mark (folder, link, and so on)                           | Result row |
| `mode`      | Current search method                                         | Status row |
| `index`     | Name of the index                                             | Status row |
| `count`     | Number of matches                                             | Status row |
| `state`     | State of the index work (being built, and so on)              | Status row |
| `selection` | Number of selected items                                      | Status row |
| `notice`    | Warning                                                       | Status row |
| `filter`    | Kind filter (`Files`, `Folders`)                              | Status row |
| `text`      | A fixed string (written in the `text` key)                    | Both       |
| `space`     | Spaces (`width` is the number of columns; 1 to 200)           | Both       |
| `fill`      | Spaces that fill the remaining columns (one per line at most) | Both       |


##### Element keys

`icon` and `fill` have no key besides `type`. `space` has only `width`. The other types have the following keys.

| Key                                     | Type            | Description                                                          | Value                            | Default |
|-----------------------------------------|-----------------|----------------------------------------------------------------------|----------------------------------|---------|
| `color`                                 | String          | Color                                                                | `"dim"`, `"accent"`, `"#RRGGBB"` | none    |
| `bold`, `italic`, `underline`, `strike` | Boolean         | Applies bold, italic, underline, or strikethrough                    | `true`                           | none    |
| `styles`                                | Array of tables | Array of rules that decorate part of the text under conditions       | Array of rules                   | none    |
| `prefix`, `suffix`                      | String          | Strings shown before and after the value, only when there is a value | String                           | none    |
| `max_width`                             | Integer         | Maximum number of columns. Furler abbreviates the excess             | 1 to 100000                      | none    |
| `ellipsis`                              | String          | Abbreviation mark                                                    | String                           | `"…"`  |
| `truncate`                              | String          | Where to abbreviate                                                  | `"end"`, `"start"`, `"middle"`   | `"end"` |

- `"dim"` for `color` is the inconspicuous color, and `"accent"` is the emphasis color
- For a `name` element, only `truncate = "end"` is valid, so that the extension stays. With `"start"` or `"middle"`, Furler discards the whole format, uses the default, and shows a warning (`ui.row_invalid`)
- `bold`, `italic`, `underline`, and `strike` are the initial values before the rules (see "Text decoration")
- `styles` can be written only for `mark`, `name`, `dir`, `kind`, and `text` of a result row (see "Text decoration")

With the following keys, `kind` can change the string for each kind. Furler concatenates the strings of the kinds that apply in the order `dir`, `link`, `system`, `cloud` (`\@` for a junction). If none applies, it uses the `file` string. If the result is empty, it does not show the prefix and suffix either.

| Key      | Type   | Kind                                       | Default |
|----------|--------|--------------------------------------------|---------|
| `dir`    | String | Folder                                     | `"\\"`  |
| `link`   | String | Symbolic link, junction                    | `"@"`   |
| `system` | String | File with the system attribute             | `""`    |
| `cloud`  | String | File whose content is not local (OneDrive) | `""`    |
| `file`   | String | File to which none of the above applies    | `""`    |

```toml
[[ui.list.line]]
elements = [
  { type = "mark", suffix = " " },
  { type = "icon" },
  { type = "name" },
  { type = "kind", prefix = " " },
  { type = "fill" },
  { type = "dir", color = "dim", truncate = "start" },
]
```

`filter` is not shown while all kinds are shown.

If a format has an error, Furler uses the default format for the whole format and shows a warning. Names and paths are shown with control characters and similar made visible (no setting turns this off). The extension is underlined by default to stand out, and it is kept even when the name is abbreviated (see "Text decoration" below).

The default result row is one line: `mark` (followed by a space), `icon`, `name`, `fill`, and `dir` (inconspicuous color; abbreviated at the start). The default status row is one line: `mode`, `filter`, `index` (enclosed in `[ ]`), `fill`, `notice` (up to 36 columns), `selection`, `count`, and `state`. While `[ui.status] visible = false`, the status row is not shown (except while it has a temporary message).


#### Text decoration

You can specify bold, italic, underline, strikethrough, and color for the text of result rows, under conditions. The element keys (`bold`, `italic`, `underline`, `strike`, `color`) apply to the whole element. Settings for part of the text, or for each kind of item, go in `styles` (an array of rules).

```toml
[[ui.list.line]]
elements = [
  { type = "mark", suffix = " " },
  { type = "icon" },
  { type = "name", styles = [
    { match = "ext", underline = false, color = "#2060C0" },
    { match = "regex", pattern = '^\d{8}_', color = "dim" },
    { match = "hit", bold = true },
    { match = "all", italic = true, strike = true, when = { cloud = true } },
  ] },
  { type = "fill" },
  { type = "dir", color = "dim", truncate = "start" },
]
```

The keys of a rule are as follows.

| Key                                     | Type    | Description                                                     | Value                                               | Default |
|-----------------------------------------|---------|-----------------------------------------------------------------|-----------------------------------------------------|---------|
| `match`                                 | String  | The range the rule applies to                                   | `"all"`, `"ext"`, `"stem"`, `"hit"`, `"regex"`      | `"all"` |
| `pattern`                               | String  | Regular expression, required for `match = "regex"`              | Regular expression (up to 128 characters)           | none    |
| `when`                                  | Table   | Condition on the items the rule applies to                      | `dir`, `link`, `system`, `cloud`, `pinned`, `index` | none    |
| `bold`, `italic`, `underline`, `strike` | Boolean | `true` applies it, and `false` cancels an earlier specification | `true`, `false`                                     | none    |
| `color`                                 | String  | Color                                                           | `"dim"`, `"accent"`, `"#RRGGBB"`, `"default"`       | none    |

The values of `match` are as follows.

| Value     | Range it applies to                          |
|-----------|----------------------------------------------|
| `"all"`   | The whole                                    |
| `"ext"`   | The extension                                |
| `"stem"`  | The name without the extension               |
| `"hit"`   | The part that matches the search text        |
| `"regex"` | The part that matches the regular expression |

The conditions of `when` are as follows. The rule applies only to an item that satisfies all the conditions you write.

| Condition | Type    | Description                                         |
|-----------|---------|-----------------------------------------------------|
| `dir`     | Boolean | `true` for a folder, `false` for a file             |
| `link`    | Boolean | Junction, symbolic link                             |
| `system`  | Boolean | System attribute                                    |
| `cloud`   | Boolean | The content is not local (OneDrive and so on)       |
| `pinned`  | Boolean | Pinned                                              |
| `index`   | String  | Name of the index being searched (case-insensitive) |

- `pattern` is case-insensitive (you cannot write `(?-i)` to turn case sensitivity back on, and the `x` flag such as `(?x)` is not accepted)
- `"default"` for `color` cancels an earlier color specification

For the name (`name`) and the parent directory (`dir`), all `match` values are available. However, `ext` and `stem` apply to the name only. The other elements (`mark`, `kind`, `text`) accept only `"all"`. One element can have up to 16 rules, and up to 4 of them can be regular-expression rules.

Rules apply in the order written. When several rules apply to the same character, a later rule wins over earlier rules and the element settings, attribute by attribute. An attribute a rule does not specify is inherited. A rule error (an unknown key, an unusable `match`, an invalid regular expression, or too many rules) makes the whole result-row format the default and shows a warning.

- A selected row ignores the colors of rules and elements and uses the selection text color. It reflects bold, italic, underline, and strikethrough
- Rules do not apply to the marks that make control characters visible
- The part that matches the search text (`hit`) is determined in the partial-match and regular-expression modes. Because Furler matches again only against the text of the element (the name, or the path of the parent directory), a regular expression that starts with `^` or `$` can differ from the result of matching the whole path. When the search target of the index is the name, the parent directory has no matched part. In the run mode and the argument input mode, there is no matched part
- `hit` and `regex` do not apply to names and paths longer than 256 characters
- During high contrast, Furler does not use fixed colors (`#RRGGBB`) and shows the OS colors. It still uses the decorations


##### Emphasizing extensions

By default, the extension is underlined. This display protects you from a disguised extension (`invoice.pdf.exe`), and the extension is kept even when the name is abbreviated. If the rules would make the extension look the same as the preceding characters (decoration and color), Furler reverses the underline of the extension relative to the preceding characters so that it stays distinguishable. When it does this on a row that is not selected, it warns once for each settings load.

```toml
[ui.list]
default_decoration = true       # false: use none of the default decorations in the results (extension underline, colors of the selection mark and warnings)
allow_plain_extension = false   # true: allows a display that does not distinguish the extension, without compensating

[ui.status]
default_decoration = true       # false: use none of the default decorations in the status row (the color of notices)
```

- Even with `default_decoration = false`, the compensation for the extension works. Only `allow_plain_extension = true` removes it
- A display that does not distinguish the extension makes you miss a disguised extension. Set `true` only if you understand this risk


##### Labels of the input box

You can also decorate the labels `Args: <name>`, `Run:`, and `External Launcher: <name>` (`External Launcher:` uses the setting of `[ui.input.label.args]`). `[ui.input.label]` is the common setting, and `[ui.input.label.args]` and `[ui.input.label.run]` are the per-mode settings (layered over the common one, attribute by attribute). If there is no `color`, the color of `[ui.input.colors] label` is used.

```toml
[ui.input.label]
italic = true
[ui.input.label.args]
bold = true
[ui.input.label.run]
underline = true
color = "accent"
```

A type error or a color format error makes only that item unspecified, with a warning.


### External applications

`[[launch.apps]]` registers applications that Furler starts with the selected target. You call a registered application with a per-name key in `[keys.apps]` (external applications have no default keys).

There are four operations that open a target with an external application or with a file association. The definition of how to start goes in `[[launch.apps]]`, and the mapping to extensions goes in `[[launch.extensions]]` (see "Argument input targets").

| Operation                   | Behavior                                                                        | Settings used                              | Arguments                                   |
|-----------------------------|---------------------------------------------------------------------------------|--------------------------------------------|---------------------------------------------|
| `Enter`                     | Opens with the OS file association. Does not use `[[launch.extensions]]`        | none                                       | none                                        |
| A key in `[keys.apps]`      | Opens the selected targets (several are allowed) with that external application | `[[launch.apps]]`, `[keys.apps]`           | Only the `args` format                      |
| `Tab` (argument input mode) | Runs with the default method for the extension, with the typed arguments        | `[[launch.extensions]]`, `[[launch.apps]]` | The typed text (`{args}`, `{1}`, and so on) |
| `C-Tab` (External Launcher) | Chooses a method for the extension from a list and runs it                      | `[[launch.extensions]]`, `[[launch.apps]]` | none (you can add them with `Tab`)          |

The keys of `[[launch.apps]]` are as follows.

| Key     | Type             | Description                 | Default                              | Notes                                                          |
|---------|------------------|-----------------------------|--------------------------------------|----------------------------------------------------------------|
| `name`  | String           | Name (required)             | none                                 | Becomes the value in `[keys.apps]`                             |
| `exe`   | String           | Executable (required)       | none                                 | Expands `%NAME%`. A bare name is searched in `PATH`            |
| `args`  | Array of strings | Array of argument strings   | none                                 | One argument per element. If omitted, starts without arguments |
| `dir`   | String           | Working directory           | Parent directory of the first target | none                                                           |
| `kinds` | String           | Kinds of targets it accepts | `"any"`                              | `"files"`, `"folders"`                                         |

- `name` must be unique. A definition with no name or a duplicate name is disabled with a warning. `open` and `cmd` are reserved names that point to the built-in methods in `methods`, so you cannot use them (Furler disables such a definition with a warning)
- If `exe` does not exist, Furler shows a warning but keeps the definition valid and checks again when it runs
- In `args`, you can embed the text typed in the argument input mode with `{args}`, `{1}`, and so on (see "Argument input targets"). `{paths}`, `{args}`, `{N}`, and `{N:raw}` can be written only as a whole element (written as part of an element, they are not expanded, and Furler shows a warning)
- For `kinds`, `"any"` accepts everything, `"files"` accepts only files, and `"folders"` accepts only folders. If even one target is of a kind that is not accepted, Furler does not start it and shows that. A junction counts as a folder, and a link to a file counts as a file. An invalid value becomes `"any"` with a warning

You can write the following substitutions in the elements of `args`.

| Substitution | Description                        | Notes                                                          |
|--------------|------------------------------------|----------------------------------------------------------------|
| `{path}`     | Full path of one selected target   | Can be combined with other characters, as in `"--file={path}"` |
| `{paths}`    | Full paths of all selected targets | Write it as an element by itself: `"{paths}"`                  |

When several targets are selected, `{path}` does not run and shows that it cannot accept several.

When you run a `.bat` or `.cmd` and the path of the target contains a special character of `cmd.exe`, Furler does not run it and shows the reason.

```toml
[[launch.apps]]
name = "Editor"
exe = '%ProgramFiles%\Notepad++\notepad++.exe'
args = ["{path}"]
kinds = "files"

[[launch.apps]]
name = "Diff"
exe = 'C:\Tools\diff.exe'
args = ["{paths}"]
dir = 'C:\Work'

[keys.apps]
"C-A-e" = "Editor"
"C-A-d" = "Diff"
```


### Argument input targets

For each extension, you decide which targets can enter the argument input mode (`start_args_input`; default `Tab`) and how to run them with arguments. The settings go in `[[launch.extensions]]`. Even without settings, Furler works with the following defaults.

```toml
[[launch.extensions]]
ext = ["exe", "com", "lnk"]
methods = ["open"]

[[launch.extensions]]
ext = ["bat", "cmd"]
methods = ["cmd"]
```

| Key       | Type                       | Description                                                                                                                             | Default | Notes                       |
|-----------|----------------------------|-----------------------------------------------------------------------------------------------------------------------------------------|---------|-----------------------------|
| `ext`     | String or array of strings | Extension (required)                                                                                                                    | none    | Write without a dot         |
| `methods` | Array of strings           | Array of the methods to start with (required). Each element is the built-in `open` or `cmd`, or the `name` of a `[[launch.apps]]` entry | none    | `[]` disables the extension |

> **Important:** An extension you write in `[[launch.extensions]]` uses only the `methods` you write. Furler does not keep the built-in default method for it. To keep `open` for `exe` and add `Bz`, write `methods = ["open", "Bz"]`.

- Write `ext` without a dot (`"txt"`). Case is ignored. Furler matches it against the last extension of the file name. Folders and files with no extension are not targets. An extension that starts with a dot (`".txt"`) or has a wildcard (`"*.txt"`) is invalid: Furler disables that element of `ext` with a warning
- `methods = []` disables the extension: pressing `Tab` does not enter the argument input mode and shows that it cannot take arguments
- The elements of `methods` are case-insensitive. The first built-in method in the array is the default method; if there is none, the first element is (see "External Launcher" below for how to choose). Only an `[[launch.apps]]` that has `{path}` in `args` and whose `kinds` is not `"folders"` can be used. An `[[launch.apps]]` does not have to be assigned in `[keys.apps]`
- An element of `methods` that is neither `open`, `cmd`, nor the `name` of a `[[launch.apps]]` is ignored with a warning

The built-in methods are as follows.

| Value  | Description                                                                                                                         |
|--------|-------------------------------------------------------------------------------------------------------------------------------------|
| `open` | Runs through the file association, with arguments. For kinds that take arguments, such as `.exe`, `.com`, `.lnk`, `.vbs`, and `.py` |
| `cmd`  | Same as `open`. For kinds that `cmd.exe` interprets (`.bat`, `.cmd`)                                                                |

- `cmd` does not run, and shows the reason, when the path of the target or the typed arguments contain a special character of `cmd.exe` (`& | < > ^ % !`, also inside quotes)

For kinds whose association command does not take arguments (such as `.ps1` and `.txt`, whose default association is an editor), `open` ignores the arguments. Furler cannot detect this. For such kinds, specify an application that takes arguments in `methods`. The arguments of a `.lnk` are appended after the arguments of the shortcut itself. When the target of a `.lnk` is a `.bat`, a `.cmd`, or `cmd.exe`, `open` also rejects the special characters of `cmd.exe` (`& | < > ^ % !`) in the arguments. Furler rejects a `.lnk` whose target it cannot determine (including those not on a fixed drive) the same way. When the target of a shortcut is another interpreter such as PowerShell, Furler does not check it.

`[[launch.extensions]]` entries in the settings file apply after the defaults, in the order written. For the same extension, a later definition replaces the whole definition of that extension. Extensions you do not change stay as they are (you can override or disable the defaults).

```toml
# Use the definitions of external applications as they are (they need not be assigned to keys).
[[launch.apps]]
name = "Notepad"
exe = 'notepad.exe'
args = ["{path}"]

[[launch.apps]]
name = "Vim"
exe = 'vim.exe'
args = ["{path}"]

[[launch.apps]]
name = "PowerShell"
exe = 'powershell.exe'
args = ["-File", "{path}"]

# The default association of `.ps1` is an editor, so `open` does not run the arguments. Use PowerShell instead.
[[launch.extensions]]
ext = "ps1"
methods = ["PowerShell"]

# With several methods, the first built-in method is the default; with none, the first one. You can change the combination for each extension.
[[launch.extensions]]
ext = ["txt", "log"]
methods = ["Notepad", "Vim"]

# Do not let the default `lnk` enter the argument input mode.
[[launch.extensions]]
ext = "lnk"
methods = []
```


#### Number and order of methods

The list of methods for each extension is decided by `[[launch.extensions]]`. The default method is the first built-in method (`open` or `cmd`) in the list. If the list has no built-in method, it is the first method. `Enter` in the argument input mode (`Tab`) runs the default method.

- The built-in defaults are `open` for `exe`, `com`, and `lnk`, and `cmd` for `bat` and `cmd`. Each has one method
- A definition for the same extension replaces the built-in default. If you write `methods = ["Bz"]` for `ext = "exe"`, the only method for `exe` is `Bz`, and `open` is not kept
- If you write `open` or `cmd` in `methods`, you can mix the built-in methods into the same list as external applications (`open` runs through the file association with arguments, and `cmd` runs while rejecting special characters). The order is the order written. The first built-in method is the default, even if an external application is written before it. An external application is the default only when the list has no built-in method; otherwise, choose it with `C-Tab`
- `open` and `cmd` are reserved names that point to the built-in methods, so you cannot use them as the `name` of an `[[launch.apps]]` (Furler disables such a definition with a warning)
- If you write the same method twice, Furler ignores the later one (without a warning)

```toml
# An example that assigns the built-in open and two external applications to exe (open is the default. C-Tab lets you choose from open, Bz, and Vim).
# Enclose a path that contains backslashes in single quotes (the settings file cannot be read with double quotes).
[[launch.apps]]
name = "Bz"
exe = 'D:\app\Bz\Bz64.exe'
args = ["{path}"]

[[launch.apps]]
name = "Vim"
exe = 'vim.exe'
args = ["{path}"]

[[launch.extensions]]
ext = "exe"
methods = ["open", "Bz", "Vim"]
```


#### External Launcher

`C-Tab` (`start_external_launcher`) lets you choose from a list what opens the target (the External Launcher mode). You can enter it from the normal list and from the argument input mode (`Tab`). The target is the one target that can take arguments (the selected one, or the current row if nothing is selected).

1. Press `C-Tab` on the row of the target. The result list is replaced by a list of methods (name and executable). The label becomes `External Launcher: memo.txt`, and the `mode` of the status row becomes `External Launcher`
2. Choose a method with `↑` `↓` and so on, and confirm with `Enter` or another key (table below)

| Mode you entered from | `Enter`                                                                   | `Esc`, `C-Tab`                                                 | `Tab`                                                                          |
|-----------------------|---------------------------------------------------------------------------|----------------------------------------------------------------|--------------------------------------------------------------------------------|
| Normal list           | Runs immediately with the chosen method, without arguments                | Runs nothing and returns to the normal list                    | Enters the argument input mode with the list still showing methods (see below) |
| Argument input mode   | Confirms the method and returns to the argument input mode (does not run) | Returns to the argument input mode without changing the method | Confirms the method and returns to the argument input mode                     |

- The External Launcher mode opens even for a target that has only one method. If the target is not exactly one target that can take arguments (multiple selection, a folder, an extension with `methods = []`, or an extension with no definition in `[[launch.extensions]]`), Furler does not enter the mode and shows the reason in the status row (`No application is available to start this item with.`). It is not available in the run mode
- When you return with `Esc` or `C-Tab`, the window does not close. When you entered from the normal list, the search text and the position in the list stay as they were
- While in the External Launcher mode, mouse clicks change nothing
- The normal `Enter` does not use `[[launch.extensions]]` and opens with the file association. It does not change the default application of each extension. To use an external application, use `C-Tab`, the argument input mode (`Tab`), or a key in `[keys.apps]`


#### Typing arguments with the list of methods still shown

If you press `C-Tab` and then `Tab` from the normal list, Furler enters the argument input mode with the list still showing methods.

- Choose the highlighted method with `↑` `↓`. The label becomes `Args[<method>]: <name>` and changes each time you move the highlight
- Type arguments and press `Enter` to run with the highlighted method and the typed arguments
- You cannot change the target (`Tab` does nothing)
- Press `Esc` or `C-Tab` to return to the very first normal list (the search text and the position in the list stay as they were)


#### How long the chosen method is kept

- The method you choose in the argument input mode is kept only while you stay in that mode. It is kept even if you change the target by pressing `Tab` on another row (if the new extension has no method with the same name, the default method is used)
- It returns to the default method when you leave the mode, close the window, or reload the settings
- A method run immediately from `C-Tab` is not kept. Furler does not remember the last method you chose


#### Embedding typed arguments

With an external application method, you can embed the text typed in the argument input mode into `args` of an `[[launch.apps]]`. The input is split at spaces, and a part enclosed in `"` becomes one argument (the `"` is removed; `\"` is a literal `"`). The following specifications can be used when the whole element consists only of the specification.

- `{args}`: inserts the whole input as it is, at that position
- `{1}` to `{9}`: inserts the Nth part of the input as one argument, enclosed in `"` only when necessary. A value that contains a space is not split
- `{1:raw}` to `{9:raw}`: inserts the Nth part of the input without adding quotes (the behavior of `{1}` up to version 0.1.x). If the value contains a space, the started program splits it into several arguments. If the value contains `"`, Furler does not run it and shows the reason
- `{1:quote}` to `{9:quote}` are no longer supported. Furler disables a definition that contains one, with a warning (`launch.placeholder_quote`). Replace it with `{1}`

An element whose Nth input does not exist is omitted. If none of these appear in `args`, the input follows `args` as it is. `kinds`, `dir`, and the other keys are the same as for `[[launch.apps]]`. When `exe` is a `.bat` or `.cmd`, Furler applies the same check as `cmd` to the input.

- For launches that do not use the argument input mode (`Enter`, a key in `[keys.apps]`, and immediate runs from `C-Tab`), there is no input, so elements such as `{args}` and `{1}` are omitted
- `{paths}`, `{args}`, `{N}`, and `{N:raw}` can be written only as a whole element. If you combine them with other characters, as in `"--opt={1}"`, they are not expanded and are passed as written. So that you notice, Furler shows a warning with the name of the definition (the definition stays valid). Only `{path}` can be combined with other characters, as in `"--file={path}"`

```toml
[[launch.apps]]
name = "Vim"
exe = 'vim.exe'
args = ["{1:raw}", "{path}", "{2}"]   # Input -R "a b" → vim -R <path> "a b"

[[launch.extensions]]
ext = "txt"
methods = ["Vim"]
```


#### Configuration errors and warnings

An error in `[[launch.apps]]` or `[[launch.extensions]]` disables only that definition or element, with a warning. The other settings stay valid. Warnings appear in the status row and in the log (`furler.log`). The log identifiers are as follows.

| Identifier                   | Cause                                                                                                   | Handling                                |
|------------------------------|---------------------------------------------------------------------------------------------------------|-----------------------------------------|
| `launch.name_invalid`        | `name` is missing or duplicated                                                                         | Disables the definition                 |
| `launch.name_reserved`       | `name` is `open` or `cmd` (reserved names of the built-in methods)                                      | Disables the definition                 |
| `launch.exe_missing`         | `exe` is missing                                                                                        | Disables the definition                 |
| `launch.exe_not_found`       | `exe` does not exist                                                                                    | Stays valid. Checked again when it runs |
| `launch.placeholder_quote`   | `{N:quote}` is written in `args`                                                                        | Disables the definition                 |
| `launch.placeholder_partial` | `{paths}`, `{args}`, `{N}`, or `{N:raw}` is written as part of an element of `args`                     | Stays valid. Passed as written          |
| `launch.ext_entry_invalid`   | `ext` or `methods` is missing                                                                           | Disables the definition                 |
| `launch.ext_invalid`         | The extension is invalid (empty, contains a dot or an unusable character, or has 17 or more characters) | Ignores that extension                  |
| `launch.ext_method_unknown`  | An element of `methods` is not in `[[launch.apps]]` (other than `open` and `cmd`)                       | Ignores that element                    |
| `launch.ext_method_unusable` | The definition named in `methods` does not take one `{path}`, or has `kinds = "folders"`                | Ignores that element                    |

Elements of `methods` are matched without regard to case and surrounding spaces. A definition whose elements are all invalid does not let that extension enter the argument input mode (it does not fall back to the built-in default).


### Migrating from version 0.1.x

Version 0.2.0 renames and moves many settings, and it does not read the old names. A setting that uses an old name keeps its default, and Furler shows the warning `config.migrated_key` with the old name and the new name (the status row shows it once; the log has one line for each key). Furler still starts. You can convert a 0.1.x settings file in two steps.

1. Run `furler-inspect.exe --migrate-config <old file>`. It prints the converted settings to the standard output. To write a file, add `--out <new file>`. `--out` accepts only a file that does not exist yet (Furler never overwrites a file), and Furler does not change the old file. For example:

```text
furler-inspect.exe --migrate-config %APPDATA%\Furler\config.toml --out %APPDATA%\Furler\config_new.toml
```

2. Open the result and check every line that starts with `# TODO:`. Those lines mark a setting that Furler could not convert, or a setting whose meaning changed. Then replace `config.toml` with the result and choose "Reload settings".

The converter keeps the comment block at the top of the old file. It does not keep other comments, because the settings move to other places. If the old file has a syntax error, the old file is larger than 1 MiB, or the old file does not exist, the command shows the reason and exits with code 1. A wrong option exits with code 2.

The main changes are as follows.

- `default_index`, `index_exclude` → `[indexes]` `default`, `exclude`
- `[[index]]`, `[index.<name>]` → `[[indexes.index]]` (one form). `match` of a definition is now `match_target`
- `search.regex_and`, `regex_and_bracket` (true or false) → `search.regex_and` = `"off"`, `"space"`, or `"bracket_aware"`
- `[keys]` `"<key>" = ...` → `[keys.bindings]`
- `[keys.external]` → `[keys.apps]`
- `[[external]]` → `[[launch.apps]]`
- `[[args_ext]]` (`use`, `external_name`, `args_input`) → `[[launch.extensions]]` (`ext`, `methods`)
- `ui.icons`, `ui.icon_size`, `icon_min_size`, `icon_scaling`, `icon_cache_entries`, `icon_cache_dir` → `[ui.icons]` `enabled`, `size`, `min_size`, `scaling`, `cache_entries`, `cache_dir`
- `ui.unreadable_warning`, `unreadable_warning_seconds` → `[ui.warnings]` `unreadable`, `unreadable_seconds`
- `ui.rows` → `[ui.list]` `rows`
- `ui.window.backdrop`, `background_opacity`, `margin_opacity`, `window_opacity` → `[ui.backdrop]` `type`, `background_opacity`, `margin_opacity`, `window_opacity`
- `[ui.row]` `defaults`, `allow_plain_extension`, `[[ui.row.line]]` → `[ui.list]` `default_decoration` (and `[ui.status]`), `allow_plain_extension`, `[[ui.list.line]]`
- `selected_background`, `selected_foreground`, `selected_background_opacity`, `selected_background_strength`, `selection_indicator`, `selection_indicator_width`, `colors.indicator` → `[ui.list.selection]` `background`, `foreground`, `background_opacity`, `background_strength`, `indicator`, `indicator_width`, `indicator_color`
- `[ui.list.colors]` `hover` → `[ui.list.colors]` `hover_background`

Some settings changed their meaning, not only their name.

- `"none"` in the key bindings is replaced by two values. `"block"` swallows the key. `"passthrough"` removes the default assignment and passes the key to the input box. The converter writes `"block"` for each `"none"`
- In `args` of `[[launch.apps]]`, `{N}` now expands to the typed text as one quoted argument, and `{N:raw}` expands to it without quotes. In 0.1.x the meanings were reversed (`{N}` without quotes and `{N:quote}` with quotes). The converter rewrites them. A `{N:quote}` inside a longer element has no equivalent, so the converter leaves it and adds a `# TODO:` line
- A background color no longer makes its area opaque. In 0.1.x, when a background material (`mica`, `acrylic`, `mica_alt`) or `transparent` was in use, an area with a background color and without an opacity was painted opaque. Now the area keeps the default opacity, and the material shows through the color. The converter adds `background_opacity = 100` to keep the old look
- `classic` uses the same default layer as `modern` (50 % for light and 30 % for dark) over a background material. In 0.1.x it showed only the material. Without a background material, nothing changes
- `[ui.window] border_width` no longer sets the border of the input box. Use `[ui.input] border_width`
- A value that you choose from a fixed list of words (for example `style` and `regex_and`) ignores the case and the spaces around it. `face` and `cjk_face` accept a font name as a string or an array


## Diagnostic tools

The `tools` folder of the zip (at the same level as `furler.exe`) contains tools that check the contents of the saved files and the state of Furler. Run each of them from Command Prompt or PowerShell. They do not modify files.

| Tool                   | Description                                                                                                                                                                                              |
|------------------------|----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| `furler-report.exe`    | Prints the current state of Furler as text (OS, warnings from reading the settings, the state of the index and history, and a summary and the tail of the log). Attach this output to a bug report       |
| `furler-inspect.exe`   | Shows the contents of the history (`history.bin`) and of index snapshots (`idx_*.snap`)                                                                                                                  |
| `furler-hooktrace.exe` | A build of `furler.exe` that also records the progress of the hotkeys (`hook_keys`). Quit the normal `furler.exe` before you start it. It appends the progress to `%LOCALAPPDATA%\Furler\hook_trace.log` |


### furler-report.exe

```text
furler-report.exe --out report.txt
```

- By default, it replaces the user name, the computer name, and paths under the user profile with `<user>`, `<computer>`, `%USERPROFILE%`, `%LOCALAPPDATA%`, and `%APPDATA%`. It does not output the paths of index items and the paths in the history
- `--full`: includes the paths of index items and the paths in the history, up to the first 20 for each file. Furler still replaces names, but check the content before you send it
- Names of 3 or more characters are replaced wherever they appear. Names of 2 characters are replaced only where they appear as a word. A 1-character user name or computer name is not replaced. In every case, check the output before you send it
- `--no-log`: does not include the log (`furler.log`). The log can contain the names of setting keys and parts of file paths. Replacement applies to the log too
- `--out <file>`: writes to a UTF-8 file. If not specified, it writes to standard output
- `--config <file>`, `--profile-dir <dir>`, `--data-dir <dir>`: give the same values as for `furler.exe` to report on that Furler. The output replaces these places with `<config>`, `<profile-dir>`, and `<data-dir>`


### furler-inspect.exe

```text
furler-inspect.exe
furler-inspect.exe %LOCALAPPDATA%\Furler\history.bin
furler-inspect.exe %LOCALAPPDATA%\Furler\idx_0123456789abcdef.snap --top-dirs --ext --limit 20
furler-inspect.exe --monitors
```

- No arguments: finds the snapshots and the history in `%LOCALAPPDATA%\Furler` and lists the kind, size, version, item count, and verification result
- `--profile-dir <dir>` and `--data-dir <dir>` (only without a file): list the files of the data folder that you give to `furler.exe` with these options
- With a file: shows its contents. For the history, the run count, the last run time (JST), and the ranking value (`--list` shows the entries with the most recent run first). For a snapshot, the header, the verification result, `--list` (items), `--find <string>` (partial match), `--dirs`, `--top-dirs` (directories with many items), and `--ext` (counts per extension)
- Common: `--limit <N>` (number of rows in a list; default 50; 0 for unlimited) and `--out <file>` (writes to a UTF-8 file)
- `--migrate-config <old file>`: converts a 0.1.x settings file to the new syntax (see "Migrating from version 0.1.x"). It cannot be combined with the options above
- `--monitors`: lists the connected monitors in ascending order of number: the number `N` (the display device name `\\.\DISPLAYN`), whether it is the primary monitor, the position and size of the screen and of the work area (in pixels), and the DPI (with the scaling percentage). The number is the one to write in `[ui.window.placement] monitor`. It cannot be combined with a file or the options above, and it does not show the identifiers of the monitor hardware
- While Furler runs, the saved files may be rewritten. To check the contents, copy the file elsewhere and specify the copy
- Control characters and zero-width characters are shown made visible, such as `‹U+200B›`


## Registering at startup

Furler has no feature to register itself for automatic startup. To start it when you log on to Windows, put a shortcut in the Startup folder.

1. Press `Win+R`, type `shell:startup`, and press Enter
2. In the Startup folder that opens, create a shortcut to `furler.exe` (drag `furler.exe` with the right mouse button and choose "Create shortcuts here")

To remove the registration, delete this shortcut.

To start with other settings or data, add options at the end of "Target" in the properties of the shortcut. For example:

```text
"C:\Tools\Furler\furler.exe" --profile-dir "D:\furler\work"
```


## Warnings about the unsigned executable

`furler.exe` has no code signature. At the first run, you may see the following warnings.

- SmartScreen ("Windows protected your PC"): choose "More info", and then "Run anyway". Or open the properties of `furler.exe`, check "Unblock" on the "General" tab, and then run it
- Smart App Control: blocks the execution of unsigned applications. When Smart App Control is "On", you cannot run `furler.exe`. To run it, turn Smart App Control "Off" under "Smart App Control settings" in "App & browser control" in "Windows Security". Turning it back on after turning it off is restricted depending on the Windows build


## License

Furler is licensed under the MIT license (`LICENSE`). The license notices of the libraries it depends on and of the runtime embedded in the executable are in `THIRD_PARTY_LICENSES.txt`.
