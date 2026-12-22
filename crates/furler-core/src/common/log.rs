//! 警告とエラーのログ（`nfr/6`）。
//!
//! 1 行 1 件の `YYYY-MM-DDThh:mm:ssZ LEVEL id detail`。 時刻は UTC で、呼び出し側が渡す（試験で注入できる）。
//! 検索語、検索結果のファイル名、履歴の内容を受け取る引数を持たない（診断の型で担保する）。
//! 書き込みに失敗しても、動作を続ける。

use super::config_read::ConfigDoc;
use super::diag::{Diag, DiagBag, Severity};
use super::limits::{LOG_GENERATIONS, LOG_MAX_BYTES};
use super::store::{Dir, Storage};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// ログのファイル名（ローカル用フォルダー）。
pub const LOG_FILE: &str = "furler.log";

/// 1970-01-01 からの日数を、(年, 月, 日) にする（グレゴリオ暦）。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// UNIX 時刻（秒）を、UTC の `YYYY-MM-DDThh:mm:ssZ` にする。
#[must_use]
pub fn format_utc(secs: u64) -> String {
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn unix_secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// `[log] level` の値の名前。
const LEVEL_NAMES: [(&str, Severity); 3] = [
    ("info", Severity::Info),
    ("warn", Severity::Warn),
    ("error", Severity::Error),
];

/// ログの下限 `[log] level`（`nfr/6.6`、`6.7`）を読む。 省略は `Info`。 誤った値は `Info` にして警告する。
///
/// 起動の最初の追記の前にも呼ぶ。 その呼び出しは、`bag` を捨てる（警告は、全体の設定の読み取りが出す）。
pub fn read_level(doc: &ConfigDoc, bag: &mut DiagBag) -> Severity {
    doc.section("log", bag)
        .get_enum("level", &LEVEL_NAMES, bag)
        .unwrap_or(Severity::Info)
}

/// ログの書き手。 複数のスレッドから使える。
#[derive(Debug)]
pub struct LogWriter {
    storage: Arc<Mutex<Storage>>,
    max_bytes: u64,
    generations: u8,
    failures: AtomicU64,
    /// 追記する重大度の下限（`Severity` の番号）。
    level: AtomicU8,
}

impl LogWriter {
    /// 既定の上限（1 MiB、2 世代）で作る。
    #[must_use]
    pub fn new(storage: Arc<Mutex<Storage>>) -> Self {
        Self::with_limits(storage, LOG_MAX_BYTES, LOG_GENERATIONS)
    }

    /// 上限を指定して作る（試験用）。
    #[must_use]
    pub fn with_limits(storage: Arc<Mutex<Storage>>, max_bytes: u64, generations: u8) -> Self {
        Self {
            storage,
            max_bytes,
            generations,
            failures: AtomicU64::new(0),
            level: AtomicU8::new(Severity::Info as u8),
        }
    }

    /// 追記する重大度の下限を変える（`nfr/6.6`、`6.8`）。 これより低い診断は、書かない。
    pub fn set_level(&self, level: Severity) {
        self.level.store(level as u8, Ordering::Relaxed);
    }

    /// 書き込みに失敗した回数。
    #[must_use]
    pub fn failures(&self) -> u64 {
        self.failures.load(Ordering::Relaxed)
    }

    /// 診断を 1 行で追記する。 追記の前に、上限を超えるなら、世代を退避する。 失敗しても、何も返さず、続行する。
    pub fn append(&self, now: SystemTime, d: &Diag) {
        let Ok(storage) = self.storage.lock() else {
            self.failures.fetch_add(1, Ordering::Relaxed);
            return;
        };
        self.append_locked(&storage, now, d);
    }

    /// `append` の、待たない版。 保存先のロックを取れないときは、書かずに失敗の回数を増やす。
    /// パニックのフックは、保存先のロックを持つ処理の中でのパニックでも、同じロックを取り直して止まらないよう、こちらを使う
    /// （標準の `Mutex` は、同じスレッドが再び取ると、停止またはパニックしうる。 全体レビュー A7）。
    pub fn append_without_blocking(&self, now: SystemTime, d: &Diag) {
        let Ok(storage) = self.storage.try_lock() else {
            self.failures.fetch_add(1, Ordering::Relaxed);
            return;
        };
        self.append_locked(&storage, now, d);
    }

    fn append_locked(&self, storage: &Storage, now: SystemTime, d: &Diag) {
        if (d.severity as u8) < self.level.load(Ordering::Relaxed) {
            return;
        }
        let line = format!("{} {}\n", format_utc(unix_secs(now)), d.log_text());
        let size = storage.size(Dir::Local, LOG_FILE).unwrap_or(0);
        if size > 0 && size.saturating_add(line.len() as u64) > self.max_bytes {
            // 退避の失敗は、追記を妨げない（上限を、一時的に超えることを許す）。
            let _ = storage.rotate(Dir::Local, LOG_FILE, self.generations);
        }
        if storage
            .append(Dir::Local, LOG_FILE, line.as_bytes())
            .is_err()
        {
            self.failures.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// 複数の診断を追記する。
    pub fn append_all(&self, now: SystemTime, diags: &[Diag]) {
        for d in diags {
            self.append(now, d);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::config_read::{ConfigLoad, parse};
    use super::super::diag::{CommonDiag, Detail, DiagBag, SafeText};
    use super::super::store::StorageLayout;
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::Duration;

    struct Tmp(PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn setup(tag: &str) -> (Tmp, Arc<Mutex<Storage>>, PathBuf) {
        let root = std::env::temp_dir().join(format!("furler-log-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let layout = StorageLayout {
            config_dir: root.join("c"),
            config_file: None,
            local_dir: root.join("l"),
        };
        let local = layout.local_dir.clone();
        let mut s = Storage::new(layout);
        s.ensure_dirs(&mut DiagBag::new());
        (Tmp(root), Arc::new(Mutex::new(s)), local)
    }

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn diag(n: u32) -> Diag {
        Diag::new(
            CommonDiag::ConfigUnknownKey,
            Detail::Key {
                key: SafeText::from_config("ui.x"),
                line: Some(n),
            },
        )
    }

    fn of(severity: Severity) -> Diag {
        Diag {
            severity,
            ..diag(1)
        }
    }

    /// 重大度ごとに 1 件ずつ追記して、書かれた重大度の列を返す。
    fn written(level: Option<Severity>, tag: &str, blocking: bool) -> Vec<String> {
        let (_t, storage, local) = setup(tag);
        let log = LogWriter::new(storage);
        if let Some(level) = level {
            log.set_level(level);
        }
        for s in [Severity::Info, Severity::Warn, Severity::Error] {
            if blocking {
                log.append(at(0), &of(s));
            } else {
                log.append_without_blocking(at(0), &of(s));
            }
        }
        assert_eq!(log.failures(), 0);
        fs::read_to_string(local.join(LOG_FILE))
            .unwrap_or_default()
            .lines()
            .map(|l| l.split(' ').nth(1).unwrap().to_string())
            .collect()
    }

    #[test]
    fn nfr_6_6_records_below_the_level_are_not_written() {
        assert_eq!(written(None, "lv-default", true), ["INFO", "WARN", "ERROR"]);
        let levels = [
            (Severity::Info, &["INFO", "WARN", "ERROR"][..]),
            (Severity::Warn, &["WARN", "ERROR"][..]),
            (Severity::Error, &["ERROR"][..]),
        ];
        for (i, (level, expected)) in levels.into_iter().enumerate() {
            assert_eq!(written(Some(level), &format!("lv-{i}"), true), expected);
            assert_eq!(written(Some(level), &format!("lv-nb-{i}"), false), expected);
        }
    }

    #[test]
    fn nfr_6_8_the_level_can_be_changed_back() {
        let (_t, storage, local) = setup("lv-back");
        let log = LogWriter::new(storage);
        log.set_level(Severity::Error);
        log.append(at(0), &of(Severity::Info));
        log.set_level(Severity::Info);
        log.append(at(0), &of(Severity::Info));
        let text = fs::read_to_string(local.join(LOG_FILE)).unwrap();
        assert_eq!(text.lines().count(), 1);
    }

    fn level(text: &str) -> (Severity, Vec<&'static str>) {
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(text.as_bytes(), &mut bag) else {
            panic!("{text}")
        };
        let level = read_level(&doc, &mut bag);
        (level, bag.all().iter().map(|d| d.id).collect())
    }

    #[test]
    fn nfr_6_6_the_level_is_read_from_the_log_table() {
        for (text, expected) in [
            ("", Severity::Info),
            ("[log]\n", Severity::Info),
            ("[log]\nlevel = \"info\"\n", Severity::Info),
            ("[log]\nlevel = \"warn\"\n", Severity::Warn),
            ("[log]\nlevel = \"error\"\n", Severity::Error),
            // 列挙値の読み方は、他の設定と同じ（`config-redesign/11.1`）。
            ("[log]\nlevel = \" Error \"\n", Severity::Error),
        ] {
            assert_eq!(level(text), (expected, vec![]), "{text}");
        }
    }

    #[test]
    fn nfr_6_7_a_wrong_level_becomes_info_with_a_warning() {
        for text in [
            "[log]\nlevel = \"debug\"\n",
            "[log]\nlevel = 1\n",
            "[log]\nlevel = [\"warn\"]\n",
        ] {
            assert_eq!(
                level(text),
                (Severity::Info, vec!["config.invalid_value"]),
                "{text}"
            );
        }
    }

    #[test]
    fn nfr_6_1_format_utc_known_dates() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(format_utc(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(format_utc(4_102_444_800), "2100-01-01T00:00:00Z");
        assert_eq!(format_utc(1_709_164_799), "2024-02-28T23:59:59Z");
        assert_eq!(format_utc(1_709_164_800), "2024-02-29T00:00:00Z");
        // 400 年周期の先頭（3 月 1 日）と、その 100 年後（周期の中の、100 年ごとの補正の境界）。
        assert_eq!(format_utc(951_868_800), "2000-03-01T00:00:00Z");
        assert_eq!(format_utc(4_107_542_400), "2100-03-01T00:00:00Z");
        assert_eq!(
            format_utc(u64::MAX).len(),
            format_utc(u64::MAX).trim().len()
        );
    }

    #[test]
    fn nfr_6_1_line_has_time_level_id_and_detail() {
        let (_t, storage, local) = setup("line");
        let log = LogWriter::new(storage);
        log.append(at(1_700_000_000), &diag(3));
        let text = fs::read_to_string(local.join(LOG_FILE)).unwrap();
        assert_eq!(
            text,
            "2023-11-14T22:13:20Z WARN config.unknown_key Unknown setting ignored. [key: ui.x, line 3]\n"
        );
        assert_eq!(text.lines().count(), 1);
    }

    #[test]
    fn nfr_6_2_rotates_at_the_limit_and_keeps_two_generations() {
        let (_t, storage, local) = setup("rot");
        let log = LogWriter::with_limits(storage, 300, 2);
        for i in 0..30 {
            log.append(at(1_700_000_000 + u64::from(i)), &diag(i));
        }
        let sizes: Vec<u64> = [LOG_FILE, "furler.log.1", "furler.log.2"]
            .iter()
            .map(|n| fs::metadata(local.join(n)).map(|m| m.len()).unwrap_or(0))
            .collect();
        assert!(sizes.iter().all(|&s| s > 0), "{sizes:?}");
        assert!(sizes.iter().all(|&s| s <= 300), "{sizes:?}");
        assert!(!local.join("furler.log.3").exists());
        let newest = fs::read_to_string(local.join(LOG_FILE)).unwrap();
        assert!(newest.contains("line 29"));
    }

    /// 既定の上限は、1 MiB と 2 世代（要件 nfr/6.2）。
    #[test]
    fn nfr_6_2_the_default_limit_is_one_mib_and_two_generations() {
        let (_t, storage, _local) = setup("default");
        let log = LogWriter::new(storage);
        assert_eq!((log.max_bytes, log.generations), (1_048_576, 2));
    }

    /// 次の行で上限を超えるときだけ退避する。 上限ちょうどまでは、同じファイルに追記する。
    #[test]
    fn nfr_6_2_rotates_only_when_the_next_line_would_exceed_the_limit() {
        let (_t, storage, local) = setup("exact");
        LogWriter::new(Arc::clone(&storage)).append(at(1_700_000_000), &diag(1));
        // 同じ長さの行（行番号が 1 桁）を、もう 1 行だけ追記できる上限にする。
        let line_len = fs::metadata(local.join(LOG_FILE)).unwrap().len();
        let log = LogWriter::with_limits(storage, line_len * 2, 2);
        log.append(at(1_700_000_000), &diag(2));
        assert_eq!(
            fs::metadata(local.join(LOG_FILE)).unwrap().len(),
            line_len * 2
        );
        assert!(!local.join("furler.log.1").exists());
        log.append(at(1_700_000_000), &diag(3));
        assert_eq!(fs::metadata(local.join(LOG_FILE)).unwrap().len(), line_len);
        assert_eq!(
            fs::metadata(local.join("furler.log.1")).unwrap().len(),
            line_len * 2
        );
    }

    /// 空のログ ファイルは、上限より長い行でも、退避しない（空の世代を作らない）。
    #[test]
    fn nfr_6_2_an_empty_log_file_is_not_rotated() {
        let (_t, storage, local) = setup("empty");
        fs::write(local.join(LOG_FILE), b"").unwrap();
        let log = LogWriter::with_limits(storage, 10, 2);
        log.append(at(0), &diag(1));
        assert!(!local.join("furler.log.1").exists());
    }

    #[test]
    fn nfr_6_2_first_line_is_written_even_if_larger_than_the_limit() {
        let (_t, storage, local) = setup("big");
        let log = LogWriter::with_limits(storage, 10, 2);
        log.append(at(0), &diag(1));
        assert!(fs::metadata(local.join(LOG_FILE)).unwrap().len() > 10);
        assert!(!local.join("furler.log.1").exists());
    }

    #[test]
    fn nfr_6_5_write_failure_is_counted_and_does_not_panic() {
        let (_t, storage, local) = setup("fail");
        let log = LogWriter::new(storage);
        fs::remove_dir_all(&local).unwrap();
        log.append(at(0), &diag(1));
        log.append_all(at(0), &[diag(2), diag(3)]);
        assert_eq!(log.failures(), 3);
    }

    #[test]
    fn nfr_6_5_read_only_storage_does_not_stop_the_caller() {
        let (_t, storage, _local) = setup("ro");
        let mut bag = DiagBag::new();
        {
            let mut s = storage.lock().unwrap();
            let layout = StorageLayout {
                config_dir: PathBuf::from("/dev/null/x"),
                config_file: None,
                local_dir: PathBuf::from("/dev/null/y"),
            };
            *s = Storage::new(layout);
            s.ensure_dirs(&mut bag);
        }
        let log = LogWriter::new(storage);
        log.append(at(0), &diag(1));
        assert_eq!(log.failures(), 1);
    }

    /// 保存先のロックを持つスレッドが、待たない版で追記しても止まらず、失敗の回数だけが増える（全体レビュー A7）。
    #[test]
    fn nfr_6_4_append_without_blocking_does_not_wait_for_a_held_lock() {
        let (_t, storage, local) = setup("noblock");
        let log = LogWriter::new(Arc::clone(&storage));
        let guard = storage.lock().unwrap();
        log.append_without_blocking(at(1_700_000_000), &diag(1));
        drop(guard);
        assert_eq!(log.failures(), 1);
        assert!(!local.join(LOG_FILE).exists());
        log.append_without_blocking(at(1_700_000_000), &diag(2));
        assert_eq!(
            fs::read_to_string(local.join(LOG_FILE))
                .unwrap()
                .lines()
                .count(),
            1
        );
    }
}
