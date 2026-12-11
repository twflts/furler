//! Markdown のレポートの生成と保存。

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// 測定のレポート。標準出力と、指定したフォルダーのファイルに出す。
pub struct Report {
    id: String,
    body: String,
}

impl Report {
    /// レポートを作り、実行環境の節を先頭に書く。
    ///
    /// Args:
    ///     id: PoC の識別（例: poc01）。ファイル名に使う。
    ///     title: 見出し。
    ///     tag: 実行した機器を区別する短い名前。個人を特定する値は使わない。
    pub fn new(id: &str, title: &str, tag: &str) -> Self {
        let mut body = String::new();
        let _ = writeln!(body, "# {title}\n");
        let _ = writeln!(body, "## 実行環境\n");
        let _ = writeln!(body, "- 機器の識別: {tag}");
        let _ = writeln!(body, "- 日時（UTC）: {}", utc_stamp(true));
        let _ = writeln!(
            body,
            "- OS と CPU: {} / {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
        let _ = writeln!(body, "- 論理 CPU: {cores}");
        let _ = writeln!(
            body,
            "- 物理メモリ: {}",
            crate::stats::human_bytes(crate::mem::total_physical())
        );
        let profile = if cfg!(debug_assertions) { "debug（性能の判定に使えない）" } else { "release" };
        let _ = writeln!(body, "- ビルド: {profile}\n");
        Self { id: id.to_string(), body }
    }

    /// 見出し（第 2 階層）を足す。
    pub fn heading(&mut self, text: &str) {
        let _ = writeln!(self.body, "\n## {text}\n");
    }

    /// 小見出し（第 3 階層）を足す。
    pub fn subheading(&mut self, text: &str) {
        let _ = writeln!(self.body, "\n### {text}\n");
    }

    /// 1 行の文を足す。
    pub fn line(&mut self, text: &str) {
        let _ = writeln!(self.body, "{text}");
    }

    /// 箇条書きの項目を足す。
    pub fn item(&mut self, text: &str) {
        let _ = writeln!(self.body, "- {text}");
    }

    /// 表を足す。
    pub fn table(&mut self, headers: &[&str], rows: &[Vec<String>]) {
        let _ = writeln!(self.body, "\n| {} |", headers.join(" | "));
        let _ = writeln!(self.body, "|{}|", vec![" --- "; headers.len()].join("|"));
        for row in rows {
            let _ = writeln!(self.body, "| {} |", row.join(" | "));
        }
        self.body.push('\n');
    }

    /// 標準出力に出し、`out_dir` があればファイルにも保存する。
    ///
    /// Returns:
    ///     保存したファイルのパス。保存しなかった場合は None。
    pub fn finish(self, out_dir: Option<&Path>) -> Option<PathBuf> {
        print!("{}", self.body);
        let dir = out_dir?;
        if let Err(e) = std::fs::create_dir_all(dir) {
            eprintln!("出力先を作れない: {e}");
            return None;
        }
        let path = dir.join(format!("{}_{}.md", utc_stamp(false), self.id));
        match std::fs::write(&path, &self.body) {
            Ok(()) => {
                eprintln!("保存した: {}", path.display());
                Some(path)
            }
            Err(e) => {
                eprintln!("保存できない: {e}");
                None
            }
        }
    }
}

/// 現在の UTC の日時を文字列にする。
///
/// Args:
///     readable: true なら `2026-11-11 01:02:03`、false なら `20261111_010203`。
pub fn utc_stamp(readable: bool) -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil_from_days(days as i64);
    let (hh, mm, ss) = (rem / 3600, rem % 3600 / 60, rem % 60);
    if readable {
        format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02}")
    } else {
        format!("{y:04}{m:02}{d:02}_{hh:02}{mm:02}{ss:02}")
    }
}

/// 1970-01-01 からの日数を、グレゴリオ暦の年月日にする。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}
