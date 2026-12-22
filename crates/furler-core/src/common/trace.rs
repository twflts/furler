//! 計測用の記録（`timing-trace` 機能を有効にしたビルドだけ。 `nfr/3.3`〜`nfr/3.5` の V2 の検証に使う）。
//!
//! 時刻と経過時間だけを `%LOCALAPPDATA%\Furler\timing.csv` に追記する。 検索語とファイル名を含めない。
//! 機能を有効にしないビルドでは、すべての関数が空になり、記録の処理も、保存先の参照も、含まれない。

#[cfg(feature = "timing-trace")]
use super::store::{Dir, Storage};
#[cfg(feature = "timing-trace")]
use std::sync::{Arc, Mutex, OnceLock};
#[cfg(feature = "timing-trace")]
use std::time::Instant;

/// 計測する区間。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// ホットキーの受信から、入力できる状態まで（`nfr/3.3`）。
    HotkeyToReady,
    /// プロセスの開始から、検索できる状態まで（`nfr/3.4`）。
    StartToSearchable,
    /// 入力から、候補の更新まで（`nfr/3.5`）。
    InputToUpdate,
}

impl Kind {
    /// CSV の区間の名前。
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::HotkeyToReady => "hotkey_to_ready",
            Self::StartToSearchable => "start_to_searchable",
            Self::InputToUpdate => "input_to_update",
        }
    }
}

/// CSV の 1 行。 プロセスの開始からの経過時間（マイクロ秒）、区間、区間の長さ（マイクロ秒）。
#[must_use]
pub fn format_row(since_start_us: u128, kind: Kind, elapsed_us: u128) -> String {
    format!("{since_start_us},{},{elapsed_us}\n", kind.label())
}

/// CSV の見出し行。
pub const HEADER: &str = "since_start_us,kind,elapsed_us\n";

/// ファイル名（ローカル用フォルダー）。
pub const TRACE_FILE: &str = "timing.csv";

#[cfg(feature = "timing-trace")]
struct Sink {
    storage: Arc<Mutex<Storage>>,
    origin: Instant,
}

#[cfg(feature = "timing-trace")]
static SINK: OnceLock<Sink> = OnceLock::new();

/// 記録の出力先を設定する。 機能が無効なビルドでは、何もしない。
#[allow(unused_variables)]
pub fn init(storage: &std::sync::Arc<std::sync::Mutex<super::store::Storage>>) {
    #[cfg(feature = "timing-trace")]
    {
        let sink = Sink {
            storage: Arc::clone(storage),
            origin: Instant::now(),
        };
        if let Ok(s) = sink.storage.lock()
            && s.size(Dir::Local, TRACE_FILE).unwrap_or(0) == 0
        {
            let _ = s.append(Dir::Local, TRACE_FILE, HEADER.as_bytes());
        }
        let _ = SINK.set(sink);
    }
}

/// 区間の計測。 `end` で記録する。
#[derive(Debug)]
pub struct Span {
    #[cfg(feature = "timing-trace")]
    start: Instant,
    #[cfg(feature = "timing-trace")]
    kind: Kind,
}

/// 区間の計測を始める。
#[must_use]
#[allow(unused_variables)]
pub fn start(kind: Kind) -> Span {
    Span {
        #[cfg(feature = "timing-trace")]
        start: Instant::now(),
        #[cfg(feature = "timing-trace")]
        kind,
    }
}

/// プロセスの開始（`init` の時刻）からの区間の計測を始める。 `init` の前、または機能が無効なビルドでは、現在からの計測になる。
#[must_use]
pub fn start_at_origin(kind: Kind) -> Span {
    #[allow(unused_mut)]
    let mut span = start(kind);
    #[cfg(feature = "timing-trace")]
    if let Some(sink) = SINK.get() {
        span.start = sink.origin;
    }
    span
}

impl Span {
    /// 区間を終え、記録する。 機能が無効なビルドでは、何もしない。
    pub fn end(self) {
        #[cfg(feature = "timing-trace")]
        if let Some(sink) = SINK.get() {
            let now = Instant::now();
            let row = format_row(
                now.duration_since(sink.origin).as_micros(),
                self.kind,
                now.duration_since(self.start).as_micros(),
            );
            if let Ok(s) = sink.storage.lock() {
                let _ = s.append(Dir::Local, TRACE_FILE, row.as_bytes());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nfr_3_5_row_has_only_time_kind_and_elapsed() {
        assert_eq!(
            format_row(1500, Kind::InputToUpdate, 320),
            "1500,input_to_update,320\n"
        );
        assert_eq!(
            format_row(0, Kind::HotkeyToReady, 0),
            "0,hotkey_to_ready,0\n"
        );
        for k in [
            Kind::HotkeyToReady,
            Kind::StartToSearchable,
            Kind::InputToUpdate,
        ] {
            let row = format_row(1, k, 2);
            assert_eq!(row.trim_end().split(',').count(), 3);
            assert!(
                row.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == ',' || c == '_' || c == '\n')
            );
        }
    }

    #[test]
    fn nfr_3_5_disabled_build_span_is_a_noop() {
        let s = start(Kind::InputToUpdate);
        s.end();
    }

    #[cfg(feature = "timing-trace")]
    #[test]
    fn nfr_3_5_enabled_build_writes_a_csv_without_names() {
        use crate::common::diag::DiagBag;
        use crate::common::store::StorageLayout;
        let root = std::env::temp_dir().join(format!("furler-trace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut s = Storage::new(StorageLayout {
            config_dir: root.join("c"),
            config_file: None,
            local_dir: root.join("l"),
        });
        s.ensure_dirs(&mut DiagBag::new());
        let storage = Arc::new(Mutex::new(s));
        init(&storage);
        start(Kind::StartToSearchable).end();
        start(Kind::InputToUpdate).end();
        let text = std::fs::read_to_string(root.join("l").join(TRACE_FILE)).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.first(), Some(&"since_start_us,kind,elapsed_us"));
        assert_eq!(lines.len(), 3);
        assert!(
            lines
                .get(1)
                .is_some_and(|l| l.contains("start_to_searchable"))
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
