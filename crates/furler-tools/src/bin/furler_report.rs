//! `furler-report`: Furler の現在の状態を、テキストで出力する（`nfr/10.6`、`nfr/10.7`）。 読み取りだけを行う。
//!
//! サポートに送る情報の採取に使う。 既定で、ユーザー名、コンピューター名、プロファイル配下のパスを置き換え、
//! インデックスの項目のパスと履歴のパスを出力しない。 使い方は `--help`。

#![allow(clippy::print_stdout, clippy::print_stderr)]

use furler_tools::report::{ReportArgs, USAGE, parse_report_args};
use std::process::ExitCode;

#[cfg(windows)]
mod gather {
    use furler_core::appconfig::ReadEnv;
    use furler_core::common::cli::Options;
    use furler_core::common::config_read::CONFIG_FILE;
    use furler_core::common::limits::CONFIG_MAX_BYTES;
    use furler_core::common::log::LOG_FILE;
    use furler_core::common::store::StorageLayout;
    use furler_tools::inspect::summarize_storage_with_samples;
    use furler_tools::redact::Redactor;
    use furler_tools::report::{
        ConfigState, OsFacts, ReportInput, SAMPLE_PATHS, collect_config, collect_log,
        drop_partial_first_line, location_rules,
    };
    use furler_win::cli::Prepared;
    use furler_win::env_lookup::get_env;
    use std::io::{Read, Seek, SeekFrom};
    use std::path::Path;
    use std::time::UNIX_EPOCH;

    /// ログを読む大きさの上限（末尾から）。 ログの上限（1 MiB）の数世代分。
    const LOG_READ_MAX: u64 = 4 * 1024 * 1024;

    fn unix_secs(t: std::time::SystemTime) -> Option<i64> {
        t.duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|d| i64::try_from(d.as_secs()).ok())
    }

    fn modified_secs(path: &Path) -> Option<i64> {
        std::fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(unix_secs)
    }

    fn read_tail(path: &Path, max: u64) -> Option<(String, u64)> {
        let mut f = std::fs::File::open(path).ok()?;
        let len = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(max))).ok()?;
        let mut buf = Vec::new();
        f.take(max).read_to_end(&mut buf).ok()?;
        let text = String::from_utf8_lossy(&buf);
        // 末尾だけを読んだときは、先頭の、途中で切れた行を捨てる。
        Some((drop_partial_first_line(&text, len > max).to_string(), len))
    }

    /// 指定と既定から、保存先を決める。
    pub fn prepare(locations: &Options) -> Result<(StorageLayout, Prepared), String> {
        let mut prepared = furler_win::cli::prepare(locations).map_err(|e| e.message())?;
        let layout = std::mem::replace(&mut prepared.layout, Err(0))
            .map_err(|code| format!("保存先を解決できない（OS エラー {code}）"))?;
        Ok((layout, prepared))
    }

    pub fn run(
        full: bool,
        with_log: bool,
        locations: &Options,
    ) -> Result<(ReportInput, Redactor), String> {
        let (layout, prepared) = prepare(locations)?;
        let env = ReadEnv {
            lookup: &get_env,
            fs: &furler_win::actions::WinFs,
            root: &furler_win::root_probe::WinRootProbe,
        };
        // 設定。
        let config_path = layout
            .config_file
            .clone()
            .unwrap_or_else(|| layout.config_dir.join(CONFIG_FILE));
        let meta = std::fs::metadata(&config_path);
        let config_len = meta.as_ref().ok().map(std::fs::Metadata::len);
        // ファイルがない（`NotFound`）と、権限などで調べられない（それ以外）を区別する。
        let meta_failed = matches!(&meta, Err(e) if e.kind() != std::io::ErrorKind::NotFound);
        let raw = match config_len {
            // 確認の後に大きくなっても、上限を超えて読まない。
            Some(n) if n <= CONFIG_MAX_BYTES => {
                std::fs::File::open(&config_path).ok().and_then(|f| {
                    let mut buf = Vec::new();
                    f.take(CONFIG_MAX_BYTES + 1).read_to_end(&mut buf).ok()?;
                    (buf.len() as u64 <= CONFIG_MAX_BYTES).then_some(buf)
                })
            }
            _ => None,
        };
        let mut config = collect_config(raw.as_deref(), &env);
        config.bytes = config_len;
        config.modified = modified_secs(&config_path);
        if meta_failed {
            config.state = ConfigState::Defaulted("Unreadable".to_string());
        }
        if let Some(n) = config_len {
            if n > CONFIG_MAX_BYTES {
                config.state = ConfigState::Defaulted(format!("TooLarge {{ bytes: {n} }}"));
            } else if raw.is_none() {
                config.state = ConfigState::Defaulted("Unreadable".to_string());
            }
        }
        // 保存ファイル。
        let (files, samples) =
            summarize_storage_with_samples(&layout.local_dir, full.then_some(SAMPLE_PATHS));
        // ログ。
        let log = if with_log {
            read_tail(&layout.local_dir.join(LOG_FILE), LOG_READ_MAX)
                .map(|(text, len)| collect_log(&text, len))
        } else {
            None
        };
        let ver = furler_win::sysinfo::os_version();
        let os = OsFacts {
            product_name: ver.product_name,
            build: ver.build,
            revision: ver.revision,
            display_version: ver.display_version,
            dpi: Some(furler_win::sysinfo::system_dpi()),
            apps_dark: Some(furler_win::ui::gdi::os_apps_use_dark()),
            transparency: furler_win::sysinfo::transparency_enabled(),
            high_contrast: Some(furler_win::ui::gdi::high_contrast()),
            furler_running: furler_win::sysinfo::furler_running(prepared.suffix.as_deref()),
        };
        // 既定のフォルダーの置き換えは、指定した保存先でなく、既定の保存先から作る。
        let default = furler_win::known_folders::resolve_storage().ok();
        let local_parent = default
            .as_ref()
            .and_then(|d| d.local_dir.parent().map(Path::to_path_buf));
        let config_parent = default
            .as_ref()
            .and_then(|d| d.config_dir.parent().map(Path::to_path_buf));
        let path_rule = |p: Option<std::path::PathBuf>, to: &str| {
            p.map(|p| (p.to_string_lossy().into_owned(), to.to_string()))
        };
        let env_rule = |name: &str, to: &str| get_env(name).map(|v| (v, to.to_string()));
        let rules: Vec<(String, String)> = [
            path_rule(local_parent, "%LOCALAPPDATA%"),
            path_rule(config_parent, "%APPDATA%"),
            env_rule("LOCALAPPDATA", "%LOCALAPPDATA%"),
            env_rule("APPDATA", "%APPDATA%"),
            furler_win::known_folders::profile_dir()
                .ok()
                .map(|p| (p, "%USERPROFILE%".to_string())),
            env_rule("USERPROFILE", "%USERPROFILE%"),
            env_rule("OneDrive", "%OneDrive%"),
            env_rule("OneDriveConsumer", "%OneDrive%"),
            env_rule("OneDriveCommercial", "%OneDrive%"),
            env_rule("USERNAME", "<user>"),
            env_rule("COMPUTERNAME", "<computer>"),
            env_rule("USERDOMAIN", "<domain>"),
            env_rule("USERDNSDOMAIN", "<domain>"),
        ]
        .into_iter()
        .flatten()
        .chain(location_rules(
            layout.config_file.as_deref(),
            prepared.profile_dir.as_deref(),
            locations
                .data_dir
                .as_ref()
                .map(|_| layout.local_dir.as_path()),
        ))
        .collect();
        let input = ReportInput {
            tool_version: env!("CARGO_PKG_VERSION").to_string(),
            generated_at: unix_secs(std::time::SystemTime::now()).unwrap_or(0),
            os,
            config_dir: layout.config_dir.to_string_lossy().into_owned(),
            config_file: layout
                .config_file
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            local_dir: layout.local_dir.to_string_lossy().into_owned(),
            config,
            files,
            log,
            samples,
            full,
        };
        Ok((input, Redactor::new(&rules)))
    }

    /// 出力先が、保存先のフォルダーの中なら、拒否する（設定、履歴、スナップショット、ログを、上書きせず、保存先に、ファイルを作らない）。
    /// 出力先がまだないときは、置き先のフォルダーで判定する。
    pub fn check_out_path(out: &str, locations: &Options) -> Result<(), String> {
        let (layout, _) = prepare(locations)?;
        let path = Path::new(out);
        let resolved = std::fs::canonicalize(path).ok().or_else(|| {
            let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
            let name = path.file_name()?;
            std::fs::canonicalize(parent.unwrap_or_else(|| Path::new(".")))
                .ok()
                .map(|d| d.join(name))
        });
        let Some(target) = resolved else {
            return Ok(());
        };
        // `--config` のファイルそのものも、上書きしない。
        for dir in [&layout.config_dir, &layout.local_dir]
            .into_iter()
            .chain(layout.config_file.as_ref())
        {
            if let Ok(d) = std::fs::canonicalize(dir)
                && target.starts_with(&d)
            {
                return Err("--out に、Furler の保存先のフォルダーの中は指定できない".to_string());
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
fn run(a: &ReportArgs) -> Result<(), String> {
    use furler_tools::report::render;
    if let Some(out) = &a.out {
        gather::check_out_path(out, &a.locations)?;
    }
    let (input, redactor) = gather::run(a.full, !a.no_log, &a.locations)?;
    let text = render(&input, &redactor);
    match &a.out {
        Some(path) => std::fs::write(path, text.as_bytes()).map_err(|e| format!("書けない: {e}")),
        None => {
            print!("{text}");
            Ok(())
        }
    }
}

#[cfg(not(windows))]
fn run(_: &ReportArgs) -> Result<(), String> {
    Err("furler-report は、Windows だけで使える".to_string())
}

fn main() -> ExitCode {
    // DLL の探索先を、他の処理より先に、System32 に限る（`nfr/1.7`。 本体 `furler.exe` と同じ。 全体レビュー ACT-09）。 失敗しても続行する。
    #[cfg(windows)]
    let _ = furler_win::dll_search::restrict_to_system32();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let parsed = match parse_report_args(&args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("エラー: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if parsed.help {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match run(&parsed) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("エラー: {e}");
            ExitCode::from(1)
        }
    }
}
