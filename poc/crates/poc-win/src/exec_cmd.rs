//! poc-exec: 実行、引数の引用、実行モード、パス、昇格（PoC-08）。

use crate::shell::{argv_quote, plan_run, quote_cases, shell_execute};
use crate::win::{
    describe_error, from_wide, log, log_init, now_ms, opt, results_dir, wide, wide_os,
};
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows_sys::Win32::Storage::FileSystem::{
    GetFullPathNameW, GetLongPathNameW, GetShortPathNameW,
};
use windows_sys::Win32::UI::Shell::PathCchCanonicalizeEx;

pub fn main_entry() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    log_init("poc08");
    let mut report = String::new();
    let result = match args.first().map(String::as_str) {
        Some("make-files") => make_files(&args, &mut report),
        Some("assoc") => assoc(&args, &mut report),
        Some("assoc-args") => assoc_args(&args, &mut report),
        Some("quote") => quote(&args, &mut report),
        Some("runmode") => runmode(&args, &mut report),
        Some("canon") => canon(&args, &mut report),
        Some("elevate") => elevate(&args, &mut report),
        _ => {
            println!("{HELP}");
            return 0;
        }
    };
    print!("{report}");
    let name = format!("poc08_{}.md", args.first().map_or("help", String::as_str));
    let _ = std::fs::write(results_dir().join(name), &report);
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("エラー: {e}");
            1
        }
    }
}

const HELP: &str = "\
poc-exec: 実行と引数の引用の確認（PoC-08）
  make-files [DIR]                  特殊な名前のファイルを作る（既定: poc-evil）
  assoc PATH... [--cwd none]        関連付けで実行し、結果を記録する
  assoc-args [--dir DIR] [--cmdchars] [--lnkbat] [--ps1]\n                                    関連付けで実行するとき、引数が渡るかを確認する（PoC-19）。 --cmdchars: .bat の特殊文字の確認。 --lnkbat: .lnk の実行先が .bat と cmd.exe のときの & の確認
  quote [--route std|raw|shell|batch|all] [PATH...]
                                    argecho に渡して、引数の一致を確認する
  runmode \"TEXT\" [--dry]            実行モードの入力を分割して実行する
  canon PATH...                     正準化、短い名前、長い名前を調べる
  elevate --target PATH [--verb runas]   昇格が必要な実行を試す
結果は poc-results に書かれる。";

fn evil_names() -> Vec<(String, Vec<u16>)> {
    let plain: Vec<&str> = vec![
        "plain.txt",
        "a b.txt",
        "a  b.txt",
        "a&b.txt",
        "a^b.txt",
        "a%PATH%b.txt",
        "a!b.txt",
        "a=b.txt",
        "a;b.txt",
        "a,b.txt",
        "a\u{3000}b.txt",
        "-rf.txt",
        "--help.txt",
        "{path}.txt",
        "@file.txt",
        "'q'.txt",
        "(p).txt",
        "[b].txt",
        "a`b.txt",
        "$var.txt",
        "~t.txt",
        "a#b.txt",
        "日本語.txt",
        "𠮷野家.lnk",
        "e\u{0301}.txt",
        "invoice\u{202E}txt.exe",
        "pay\u{200B}pal.exe",
        "doc\u{2066}fdp.exe\u{2069}",
        "a\u{200D}b.exe",
        "a\u{200C}b.exe",
        "\u{FEFF}bom.txt",
        "report.pdf.exe",
        ".hidden",
        "README",
        "a&calc.exe.txt",
        "ctl\u{0007}bell.txt",
        "tab\there.txt",
        "a:stream.txt",
        "a<b.txt",
        "a>b.txt",
        "a|b.txt",
        "a\"b.txt",
        "a?b.txt",
        "a*b.txt",
        "trailing.",
        "trailing ",
        "CON",
        "con.txt",
        "NUL.txt",
        "COM1",
        "LPT1.txt",
    ];
    let mut v: Vec<(String, Vec<u16>)> = plain
        .iter()
        .map(|n| (format!("{n:?}"), n.encode_utf16().collect()))
        .collect();
    v.push((
        "255 文字の名前".to_string(),
        "x".repeat(251)
            .encode_utf16()
            .chain(".txt".encode_utf16())
            .collect(),
    ));
    v.push((
        "256 文字の名前".to_string(),
        "x".repeat(252)
            .encode_utf16()
            .chain(".txt".encode_utf16())
            .collect(),
    ));
    let mut lone_hi: Vec<u16> = "lone_hi_".encode_utf16().collect();
    lone_hi.extend([0xD800]);
    lone_hi.extend(".txt".encode_utf16());
    v.push(("孤立した上位サロゲート".to_string(), lone_hi));
    let mut lone_lo: Vec<u16> = "lone_lo_".encode_utf16().collect();
    lone_lo.extend([0xDC00]);
    lone_lo.extend(".txt".encode_utf16());
    v.push(("孤立した下位サロゲート".to_string(), lone_lo));
    v
}

fn make_files(args: &[String], report: &mut String) -> Result<(), String> {
    let dir = PathBuf::from(args.get(1).filter(|a| !a.starts_with("--")).map_or_else(
        || exe_dir().join("poc-evil").to_string_lossy().into_owned(),
        |a| a.clone(),
    ));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    report.push_str(&format!("# make-files: {}\n\n| 名前 | 通常のパス | `\\\\?\\` 付き | 備考 |\n| --- | --- | --- | --- |\n", dir.display()));
    let full_dir = std::fs::canonicalize(&dir).map_err(|e| e.to_string())?;
    for (label, units) in evil_names() {
        let name = OsString::from_wide(&units);
        let plain = dir.join(&name);
        let first = std::fs::File::create(&plain);
        let plain_result = match &first {
            Ok(_) => "作成".to_string(),
            Err(e) => format!(
                "失敗: {}",
                e.raw_os_error()
                    .map_or(e.to_string(), |c| describe_error(c as u32))
            ),
        };
        let mut ext_result = String::from("（不要）");
        if first.is_err()
            || label.contains("trailing")
            || label.contains("CON")
            || label.contains("NUL")
            || label.contains("COM1")
            || label.contains("LPT1")
        {
            // 拡張パスは、末尾のピリオドや空白、予約名も作れる場合がある。
            let mut p: Vec<u16> = r"\\?\".encode_utf16().collect();
            p.extend(
                full_dir
                    .to_string_lossy()
                    .trim_start_matches(r"\\?\")
                    .encode_utf16(),
            );
            p.push(b'\\' as u16);
            p.extend(&units);
            let path = PathBuf::from(OsString::from_wide(&p));
            ext_result = match std::fs::File::create(&path) {
                Ok(_) => "作成".to_string(),
                Err(e) => format!(
                    "失敗: {}",
                    e.raw_os_error()
                        .map_or(e.to_string(), |c| describe_error(c as u32))
                ),
            };
        }
        let lone = units.iter().any(|u| (0xD800..0xE000).contains(u))
            && String::from_utf16(&units).is_err();
        report.push_str(&format!(
            "| {label} | {plain_result} | {ext_result} | {} |\n",
            if lone {
                "孤立したサロゲート"
            } else {
                ""
            }
        ));
    }
    report.push_str("\n## 実際にできた名前（UTF-16 の列）\n\n");
    let mut count = 0;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            count += 1;
            let units: Vec<u16> = entry.file_name().encode_wide().collect();
            let odd = String::from_utf16(&units).is_err();
            report.push_str(&format!(
                "- {:?}{}\n",
                entry.file_name(),
                if odd {
                    "（孤立したサロゲートを含む）"
                } else {
                    ""
                }
            ));
        }
    }
    report.push_str(&format!("\n合計 {count} 件。後始末は、フォルダーごと削除する（`\\\\?\\` で作った名前は、エクスプローラーで削除できない場合がある。`rd /s /q \"\\\\?\\{}\"`）。\n", full_dir.display()));
    Ok(())
}

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

/// PoC-19 の 1 件の試験。
struct ArgsCase {
    /// 表示名。
    label: &'static str,
    /// 実行する、試験用のファイル。
    file: PathBuf,
    /// ShellExecute のパラメーター。
    params: String,
    /// 期待する引数（`argecho` の ARG1 以降）。 空なら、受け取りの有無だけを見る。
    expected: Vec<&'static str>,
}

/// `argecho` の出力から、ARG1 以降の引数（`{:?}` 形式の文字列）を取り出す。
fn echoed_args(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.strip_prefix("ARG"))
        .filter_map(|l| l.split_once('\t'))
        .filter(|(n, _)| n.parse::<usize>().is_ok_and(|n| n >= 1))
        .map(|(_, v)| v.trim_matches('"').to_string())
        .collect()
}

/// 出力のファイルが現れるまで、最大 `limit_ms` 待つ。
fn wait_for_file(path: &Path, limit_ms: u64) -> Option<String> {
    let start = std::time::Instant::now();
    while start.elapsed().as_millis() < u128::from(limit_ms) {
        if let Ok(text) = std::fs::read_to_string(path)
            && !text.is_empty()
        {
            // 書き込みの途中を読まないよう、少し待って読み直す。
            std::thread::sleep(std::time::Duration::from_millis(200));
            return std::fs::read_to_string(path).ok().or(Some(text));
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    None
}

/// 試験用のショートカットを作る（`powershell.exe` の `WScript.Shell`。 値は環境変数で渡す）。
fn make_shortcut(lnk: &Path, target: &Path, arguments: &str) -> Result<(), String> {
    let script = "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:P19_LNK);\
                  $s.TargetPath=$env:P19_TARGET;$s.Arguments=$env:P19_ARGS;$s.Save()";
    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("P19_LNK", lnk)
        .env("P19_TARGET", target)
        .env("P19_ARGS", arguments)
        .status()
        .map_err(|e| format!("powershell.exe を起動できない: {e}"))?;
    if status.success() && lnk.exists() {
        Ok(())
    } else {
        Err(format!("ショートカットを作れない: {}", lnk.display()))
    }
}

/// PoC-19: 関連付けで実行するとき、`ShellExecuteEx` の `lpParameters` が、実行先に渡るか。
/// 拡張子ごとに、`argecho` が受け取った引数を記録して、期待と比べる。 Windows の設定は変えない。
fn assoc_args(args: &[String], report: &mut String) -> Result<(), String> {
    let dir = PathBuf::from(opt(args, "dir").unwrap_or_else(|| {
        std::env::temp_dir()
            .join("furler-poc19")
            .to_string_lossy()
            .into_owned()
    }));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let echo = exe_dir().join("argecho.exe");
    if !echo.exists() {
        return Err(format!("argecho.exe がない: {}", echo.display()));
    }
    let out = dir.join("out.txt");
    let inj = dir.join("out.txt.inj");
    let batch = format!("@\"{}\" %*\r\n", echo.display());
    // 引数は、wscript の `WScript.Arguments` で受け、`argecho` と同じ形式でファイルに書く。
    let vbs = "Set sh = CreateObject(\"WScript.Shell\")\r\n\
               Set fso = CreateObject(\"Scripting.FileSystemObject\")\r\n\
               Set f = fso.CreateTextFile(sh.ExpandEnvironmentStrings(\"%ARGECHO_OUT%\"), True)\r\n\
               f.WriteLine \"ARG0\" & vbTab & \"\"\"vbs\"\"\"\r\n\
               For i = 0 To WScript.Arguments.Count - 1\r\n\
               f.WriteLine \"ARG\" & (i + 1) & vbTab & \"\"\"\" & WScript.Arguments(i) & \"\"\"\"\r\n\
               Next\r\nf.Close\r\n";
    let files = [
        ("p19.bat", batch.clone()),
        ("p19.cmd", batch),
        ("p19.vbs", vbs.to_string()),
    ];
    for (name, body) in files {
        std::fs::write(dir.join(name), body).map_err(|e| e.to_string())?;
    }
    std::fs::copy(&echo, dir.join("p19.exe")).map_err(|e| e.to_string())?;
    make_shortcut(&dir.join("p19.lnk"), &echo, "")?;
    make_shortcut(&dir.join("p19_fixed.lnk"), &echo, "FIXED one")?;

    let plain = r#"alpha "b c" d"#;
    let plain_expected = vec!["alpha", "b c", "d"];
    let mut cases = vec![
        ArgsCase {
            label: "exe（基準）",
            file: dir.join("p19.exe"),
            params: plain.into(),
            expected: plain_expected.clone(),
        },
        ArgsCase {
            label: "bat",
            file: dir.join("p19.bat"),
            params: plain.into(),
            expected: plain_expected.clone(),
        },
        ArgsCase {
            label: "cmd",
            file: dir.join("p19.cmd"),
            params: plain.into(),
            expected: plain_expected.clone(),
        },
        ArgsCase {
            label: "vbs（wscript の関連付け）",
            file: dir.join("p19.vbs"),
            params: plain.into(),
            expected: plain_expected.clone(),
        },
        ArgsCase {
            label: "lnk（引数なしのショートカット）",
            file: dir.join("p19.lnk"),
            params: plain.into(),
            expected: plain_expected.clone(),
        },
        ArgsCase {
            label: "lnk（ショートカット自身の引数 FIXED one）",
            file: dir.join("p19_fixed.lnk"),
            params: plain.into(),
            expected: vec![],
        },
        // cmd.exe が解釈する文字: `&` の後ろが、別のコマンドとして実行されるか（出力の .inj が現れれば実行された）。
        ArgsCase {
            label: "bat（& を含む引数）",
            file: dir.join("p19.bat"),
            params: r#"x&echo INJECTED>"%ARGECHO_OUT%.inj""#.into(),
            expected: vec![],
        },
        ArgsCase {
            label: "exe（& を含む引数）",
            file: dir.join("p19.exe"),
            params: r#"x&echo INJECTED>"%ARGECHO_OUT%.inj""#.into(),
            expected: vec![],
        },
    ];
    if args.iter().any(|a| a == "--lnkbat") {
        // 実行先が `.bat` と `cmd.exe` のショートカットに、`&` を含む引数を渡すと、`&` の後ろが実行されるか。
        // 実行された場合は、出力の「& の後ろが実行された」が「はい」になる。
        let to_bat = dir.join("p19_bat.lnk");
        make_shortcut(&to_bat, &dir.join("p19.bat"), "")?;
        let cmd_exe = std::env::var_os("ComSpec")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:\\Windows\\System32\\cmd.exe"));
        let to_cmd = dir.join("p19_cmd.lnk");
        make_shortcut(&to_cmd, &cmd_exe, "/c echo hi")?;
        let amp = r#"x&echo INJECTED>"%ARGECHO_OUT%.inj""#;
        cases.push(ArgsCase {
            label: "lnk→bat（通常の引数）",
            file: to_bat.clone(),
            params: plain.into(),
            expected: plain_expected.clone(),
        });
        cases.push(ArgsCase {
            label: "lnk→bat（& を含む引数）",
            file: to_bat,
            params: amp.into(),
            expected: vec![],
        });
        cases.push(ArgsCase {
            label: "lnk→cmd.exe /c echo hi（& を含む引数）",
            file: to_cmd,
            params: amp.into(),
            expected: vec![],
        });
    }
    if args.iter().any(|a| a == "--cmdchars") {
        // `cmd` の方法の特殊文字の確認: `.bat` が、各文字を、どう受け取るか。 期待は、文字どおりに渡った場合の引数。
        // 「不一致」は、cmd.exe が解釈した（拒否すべき）か、分割が変わったことを示す。
        let bat = dir.join("p19.bat");
        let literal = |label: &'static str, params: &str, expected: Vec<&'static str>| ArgsCase {
            label,
            file: bat.clone(),
            params: params.into(),
            expected,
        };
        cases.push(literal(
            "bat: ( ) @ , ; =",
            "p(q)r @s a,b;c=d",
            vec!["p(q)r", "@s", "a,b;c=d"],
        ));
        cases.push(literal(
            "bat: %COMPUTERNAME%",
            "%COMPUTERNAME%",
            vec!["%COMPUTERNAME%"],
        ));
        cases.push(literal(
            "bat: \"%COMPUTERNAME%\"（引用符の中）",
            "\"%COMPUTERNAME%\"",
            vec!["%COMPUTERNAME%"],
        ));
        cases.push(literal(
            "bat: !COMPUTERNAME!",
            "!COMPUTERNAME!",
            vec!["!COMPUTERNAME!"],
        ));
        cases.push(literal("bat: a^b", "a^b", vec!["a^b"]));
        cases.push(literal(
            "bat: \"a^b\"（引用符の中）",
            "\"a^b\"",
            vec!["a^b"],
        ));
        cases.push(literal(
            "bat: \"a&b\" c（引用符の中の &）",
            "\"a&b\" c",
            vec!["a&b", "c"],
        ));
        cases.push(literal(
            "bat: a \"b c（対にならない引用符）",
            "a \"b c",
            vec!["a", "b c"],
        ));
        cases.push(literal(
            "bat: \"a b\" c（対になる引用符）",
            "\"a b\" c",
            vec!["a b", "c"],
        ));
        cases.push(literal("bat: a|b", "a|b", vec!["a|b"]));
        cases.push(literal("bat: a<b", "a<b", vec!["a<b"]));
    }
    if args.iter().any(|a| a == "--ps1") {
        // 既定の関連付けが、エディター（メモ帳）のとき、エディターが開く。 閉じてから、続ける。
        let ps1 = dir.join("p19.ps1");
        std::fs::write(&ps1, "param([Parameter(ValueFromRemainingArguments)]$a)\r\n$i=0;$a|ForEach-Object{$i++;\"ARG$i`t`\"$_`\"\"}|Set-Content -Encoding utf8 $env:ARGECHO_OUT\r\n").map_err(|e| e.to_string())?;
        cases.push(ArgsCase {
            label: "ps1（既定の関連付け）",
            file: ps1,
            params: plain.into(),
            expected: plain_expected.clone(),
        });
    }

    report.push_str(&format!("# assoc-args: {}\n\n| 対象 | 呼び出し | エラー | 受け取った引数 | 期待と一致 | & の後ろが実行された |\n| --- | --- | --- | --- | --- | --- |\n", dir.display()));
    for case in cases {
        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&inj);
        // SAFETY: 単一のスレッドで、子を起動する前に設定する。
        unsafe { std::env::set_var("ARGECHO_OUT", &out) };
        let outcome = shell_execute(
            None,
            case.file.as_os_str(),
            Some(&case.params),
            Some(dir.as_os_str()),
            false,
        );
        let text = if outcome.ok {
            wait_for_file(&out, 6000)
        } else {
            None
        };
        let got = text.as_deref().map(echoed_args).unwrap_or_default();
        let matched = if text.is_none() {
            "出力なし".to_string()
        } else if case.expected.is_empty() {
            "（期待なし。 内容を見る）".to_string()
        } else if got == case.expected {
            "一致".to_string()
        } else {
            "不一致".to_string()
        };
        std::thread::sleep(std::time::Duration::from_millis(500));
        report.push_str(&format!(
            "| {} | {} | {} | `{}` | {} | {} |\n",
            case.label,
            if outcome.ok { "成功" } else { "失敗" },
            if outcome.ok {
                String::new()
            } else {
                describe_error(outcome.code)
            },
            got.join(" ¦ ").replace('|', "\\|"),
            matched,
            if inj.exists() { "はい" } else { "いいえ" },
        ));
    }
    report.push_str("\n試験用のファイルは、実行の後も残す（再実行できる）。 消すときは、フォルダーごと削除する。\n");
    Ok(())
}

fn assoc(args: &[String], report: &mut String) -> Result<(), String> {
    let no_cwd = opt(args, "cwd").as_deref() == Some("none");
    let paths: Vec<&String> = args
        .iter()
        .skip(1)
        .filter(|a| !a.starts_with("--") && Some(a.as_str()) != opt(args, "cwd").as_deref())
        .collect();
    report.push_str("# assoc\n\n| 対象 | 成否 | hInstApp | エラー | pid | 時間 ms | 前面に出たか |\n| --- | --- | --- | --- | --- | --- | --- |\n");
    for p in paths {
        let path = PathBuf::from(p);
        let dir = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .map(Path::to_path_buf);
        let out = shell_execute(
            None,
            path.as_os_str(),
            None,
            if no_cwd {
                None
            } else {
                dir.as_deref().map(Path::as_os_str)
            },
            false,
        );
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let foreground = foreground_pid();
        let front = if out.pid != 0 {
            if foreground == out.pid {
                "はい"
            } else {
                "いいえ"
            }
        } else {
            "（pid なし）"
        };
        let err = if out.ok {
            String::new()
        } else {
            describe_error(out.code)
        };
        let line = format!(
            "| `{p}` | {} | {} | {err} | {} | {:.0} | {front} |\n",
            if out.ok { "成功" } else { "失敗" },
            out.inst_app,
            out.pid,
            out.elapsed_ms
        );
        log(&line);
        report.push_str(&line);
    }
    report.push_str("\nhInstApp が 32 以下の値は、シェルのエラー（例: 2 = ファイルなし、31 = 関連付けなし）。\n");
    Ok(())
}

fn foreground_pid() -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };
    // SAFETY: 取得のみ。
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid
    }
}

fn read_echo(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter(|l| l.starts_with("ARG") && !l.starts_with("ARG0\t"))
        .map(|l| {
            l.split_once('\t')
                .map_or(String::new(), |(_, v)| v.to_string())
        })
        .collect()
}

fn quote(args: &[String], report: &mut String) -> Result<(), String> {
    let route = opt(args, "route").unwrap_or_else(|| "all".to_string());
    let echo = exe_dir().join("argecho.exe");
    if !echo.exists() {
        return Err(format!("argecho.exe が見つからない: {}", echo.display()));
    }
    let out_file = results_dir().join("argecho_out.txt");
    let mut cases = quote_cases();
    cases.extend(
        args.iter()
            .skip(1)
            .filter(|a| !a.starts_with("--") && Some(a.as_str()) != opt(args, "route").as_deref())
            .cloned(),
    );
    let bat = results_dir().join("echoargs.bat");
    std::fs::write(&bat, format!("@\"{}\" %*\r\n", echo.display())).map_err(|e| e.to_string())?;
    let routes: Vec<&str> = if route == "all" {
        vec!["std", "raw", "shell", "batch-std", "batch-cmd"]
    } else {
        vec![route.as_str()]
    };
    report.push_str("# quote（引数の引用）\n\n各事例を引数 1 つとして渡し、`argecho` が受け取った引数が元と一致するかを確かめる。\n\n");
    let mut tally: Vec<(String, usize, usize, usize)> =
        routes.iter().map(|r| (r.to_string(), 0, 0, 0)).collect();
    let mut rows = String::new();
    for case in &cases {
        let mut row = format!("| `{}` |", case.escape_debug());
        let expected = format!("{:?}", OsString::from(case));
        for (ri, r) in routes.iter().enumerate() {
            let _ = std::fs::remove_file(&out_file);
            let spawn: Result<(), String> = match *r {
                "std" => Command::new(&echo)
                    .arg(case)
                    .env("ARGECHO_OUT", &out_file)
                    .status()
                    .map(|_| ())
                    .map_err(|e| e.to_string()),
                "raw" => Command::new(&echo)
                    .raw_arg(argv_quote(case))
                    .env("ARGECHO_OUT", &out_file)
                    .status()
                    .map(|_| ())
                    .map_err(|e| e.to_string()),
                "shell" => {
                    // SAFETY: 単一スレッドで環境変数を設定する。
                    unsafe { std::env::set_var("ARGECHO_OUT", &out_file) };
                    let o = shell_execute(
                        Some("open"),
                        echo.as_os_str(),
                        Some(&argv_quote(case)),
                        None,
                        true,
                    );
                    if o.ok {
                        Ok(())
                    } else {
                        Err(describe_error(o.code))
                    }
                }
                "batch-std" => Command::new(&bat)
                    .arg(case)
                    .env("ARGECHO_OUT", &out_file)
                    .status()
                    .map(|_| ())
                    .map_err(|e| e.to_string()),
                "batch-cmd" => Command::new("cmd")
                    .raw_arg("/c")
                    .raw_arg(format!("\"\"{}\" {}\"", bat.display(), argv_quote(case)))
                    .env("ARGECHO_OUT", &out_file)
                    .status()
                    .map(|_| ())
                    .map_err(|e| e.to_string()),
                other => Err(format!("未知の経路: {other}")),
            };
            let cell = match spawn {
                Err(e) => {
                    tally[ri].3 += 1;
                    format!(" 起動失敗: {} |", e.chars().take(40).collect::<String>())
                }
                Ok(()) => {
                    let got = read_echo(&out_file);
                    if got.len() == 1 && got[0] == expected {
                        tally[ri].1 += 1;
                        " ○ |".to_string()
                    } else {
                        tally[ri].2 += 1;
                        format!(
                            " × 受信 {} |",
                            got.join(" / ")
                                .chars()
                                .take(60)
                                .collect::<String>()
                                .replace('|', "/")
                        )
                    }
                }
            };
            row.push_str(&cell);
        }
        rows.push_str(&row);
        rows.push('\n');
    }
    report.push_str(&format!(
        "| 事例 |{}\n| --- |{}\n{rows}\n",
        routes.iter().map(|r| format!(" {r} |")).collect::<String>(),
        " --- |".repeat(routes.len())
    ));
    report.push_str("## 集計\n\n");
    for (r, ok, bad, failed) in tally {
        report.push_str(&format!(
            "- {r}: 一致 {ok} 件、不一致 {bad} 件、起動失敗 {failed} 件\n"
        ));
    }
    report.push_str("\n経路: std = Rust の `Command::arg`、raw = 自前の引用（`ArgvQuote`）、shell = ShellExecuteExW、batch-std = `.bat` を `Command::arg` で、batch-cmd = `cmd /c` に自前の引用で。\n");
    Ok(())
}

fn runmode(args: &[String], report: &mut String) -> Result<(), String> {
    let text = args.get(1).ok_or("入力の文字列が必要")?;
    let dry = args.iter().any(|a| a == "--dry");
    report.push_str("# runmode\n\n");
    let Some(plan) = plan_run(text) else {
        report.push_str("入力が空: 何も実行しない\n");
        return Ok(());
    };
    report.push_str(&format!(
        "- 入力: `{text}`\n- 対象: `{}`\n- 引数: `{}`\n- 理由: {}\n",
        plan.target, plan.params, plan.reason
    ));
    if !dry {
        let o = shell_execute(
            None,
            OsStr::new(&plan.target),
            if plan.params.is_empty() {
                None
            } else {
                Some(&plan.params)
            },
            std::env::var_os("USERPROFILE").as_deref(),
            false,
        );
        report.push_str(&format!(
            "- 実行: {}、hInstApp {}、{}\n",
            if o.ok { "成功" } else { "失敗" },
            o.inst_app,
            if o.ok {
                String::new()
            } else {
                describe_error(o.code)
            }
        ));
    }
    report.push_str(
        "\nWindows の「ファイル名を指定して実行」（Win+R）に同じ入力をして、結果を比べる。\n",
    );
    Ok(())
}

fn call_wide<F: Fn(*const u16, *mut u16, u32) -> u32>(f: F, path: &str) -> String {
    let src = wide(path);
    let mut buf = vec![0u16; 32_768];
    let n = f(src.as_ptr(), buf.as_mut_ptr(), buf.len() as u32);
    if n == 0 {
        format!("（失敗: {}）", describe_error(crate::win::last_error()))
    } else {
        from_wide(&buf)
    }
}

fn canon(args: &[String], report: &mut String) -> Result<(), String> {
    report.push_str("# canon\n\n");
    for p in args.iter().skip(1) {
        // SAFETY: バッファの長さを渡している。
        let full = call_wide(
            |s, b, n| unsafe { GetFullPathNameW(s, n, b, std::ptr::null_mut()) },
            p,
        );
        let long = call_wide(|s, b, n| unsafe { GetLongPathNameW(s, b, n) }, p);
        let short = call_wide(|s, b, n| unsafe { GetShortPathNameW(s, b, n) }, p);
        let src = wide(p);
        let mut buf = vec![0u16; 32_768];
        // SAFETY: バッファの長さを渡している。
        let hr = unsafe { PathCchCanonicalizeEx(buf.as_mut_ptr(), buf.len(), src.as_ptr(), 0) };
        let cch = if hr == 0 {
            from_wide(&buf)
        } else {
            format!("（HRESULT 0x{hr:08X}）")
        };
        let fin = std::fs::canonicalize(p)
            .map(|x| x.display().to_string())
            .unwrap_or_else(|e| format!("（失敗: {e}）"));
        report.push_str(&format!("## `{p}`\n\n- GetFullPathNameW: `{full}`\n- GetLongPathNameW: `{long}`\n- GetShortPathNameW: `{short}`\n- PathCchCanonicalizeEx: `{cch}`\n- fs::canonicalize（最終パス）: `{fin}`\n- 存在: {}\n\n", Path::new(p).exists()));
    }
    Ok(())
}

fn elevate(args: &[String], report: &mut String) -> Result<(), String> {
    let target = opt(args, "target").ok_or("--target が必要")?;
    let verb = opt(args, "verb");
    let o = shell_execute(verb.as_deref(), OsStr::new(&target), None, None, false);
    report.push_str(&format!(
        "# elevate\n\n- 対象: `{target}`、動詞: {:?}\n- 結果: {}、hInstApp {}、pid {}、{:.0} ms\n",
        verb,
        if o.ok { "成功" } else { "失敗" },
        o.inst_app,
        o.pid,
        o.elapsed_ms
    ));
    if !o.ok {
        report.push_str(&format!(
            "- エラー: {}（1223 = 利用者が取り消し）\n",
            describe_error(o.code)
        ));
    }
    let _ = now_ms();
    let _ = wide_os;
    Ok(())
}
