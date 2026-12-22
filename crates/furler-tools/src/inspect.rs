//! 保存ファイルの内容を表示する（`furler-inspect`。 `nfr/10.5`）。 スナップショット（`idx_*.snap`）と履歴（`history.bin`）を読む。
//!
//! ファイルの種類は、先頭のマジック（`FSNP`、`FHST`）で判定する。 読み取りだけを行い、ファイルを書き換えない。
//! パスと名前は、制御文字と幅のない文字を `‹U+xxxx›` に可視化して表示する。

use furler_core::common::cli;
use furler_core::common::crc32::crc32;
use furler_core::history::codec::{
    FORMAT_VERSION as HISTORY_VERSION, HistoryLimits, decode as decode_history,
};
use furler_core::history::score::score;
use furler_core::index::data::IndexData;
use furler_core::index::snapshot::{
    FORMAT_VERSION as SNAPSHOT_VERSION, HEADER_LEN, SnapshotLimits, decode as decode_snapshot,
};
use furler_core::ui::monitors::{MonitorInfo, format_listing};
use furler_core::ui::safe_text::render_dir;
use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

/// 使い方の文。
pub const USAGE: &str = "\
使い方: furler-inspect [<ファイル>] [オプション]
  ファイルは、スナップショット（idx_*.snap）または履歴（history.bin）。 種類は先頭のマジックで判定する。
  ファイルを指定しないとき、保存先（%LOCALAPPDATA%\\Furler）の保存ファイルを探して、一覧にする。

共通:
  --out <ファイル>     標準出力でなく、UTF-8 のファイルに書く（コンソールの文字コードに依存しない）。
                       --migrate-config では、存在しないファイルだけを指定できる（既存のファイルは上書きしない）
  --limit <N>          一覧の件数の上限（既定 50。 0 で無制限）
  --help               この説明

保存先の一覧（ファイルを指定しない場合）:
  --profile-dir <フォルダー>  本体に指定したプロファイルのフォルダー
  --data-dir <フォルダー>     本体に指定したデータのフォルダー

スナップショット:
  --list               項目のフルパスを、先頭から --limit 件
  --find <文字列>      フルパスに文字列を含む項目（大文字小文字を区別しない）を、--limit 件
  --dirs               ディレクトリのパスを、--limit 件
  --top-dirs           項目の多いディレクトリを、--limit 件
  --ext                拡張子ごとの件数を、多い順に --limit 件

履歴:
  （引数なしで、順位の値の降順に、--limit 件）
  --list               最終実行日時の新しい順に、--limit 件

設定の変換:
  --migrate-config <旧ファイル>
                       0.1.x の設定（config.toml）を、新しい構文に変換して、標準出力か --out に書く。
                       旧ファイルは書き換えない。 確認が要る箇所に、`# TODO:` のコメントを付ける。
                       他のファイル用のオプションとは、同時に使えない

モニター:
  --monitors           接続しているモニターの一覧を、番号の昇順に表示する（Windows だけ）。
                       番号 n は、表示デバイスの名前 \\\\.\\DISPLAYn の n で、設定 [ui.window.placement] の
                       monitor に整数で指定する番号と同じ。 主モニターが 1 とは限らない。
                       ファイルの指定と、他の処理のオプションとは、同時に使えない
";

#[derive(Debug, Default)]
pub struct Options {
    /// 入力のファイル。
    pub path: String,
    /// 出力先のファイル。
    pub out: Option<String>,
    /// 一覧の件数の上限（0 は無制限）。
    pub limit: usize,
    /// 項目の一覧。
    pub list: bool,
    /// 部分一致の検索語。
    pub find: Option<String>,
    /// ディレクトリの一覧。
    pub dirs: bool,
    /// 項目の多いディレクトリ。
    pub top_dirs: bool,
    /// 拡張子ごとの件数。
    pub ext: bool,
    /// 旧設定（0.1.x）の変換元のファイル（`--migrate-config`）。
    pub migrate_config: Option<String>,
    /// 接続しているモニターの一覧（`--monitors`。 `window-placement/8`）。
    pub monitors: bool,
    /// 保存先の指定（`--profile-dir`、`--data-dir`。 `command-line/6.2`）。 ファイルを指定しない一覧で使う。
    pub locations: cli::Options,
    /// 使い方の表示（`--help`、`-h`。 オプションの位置にあるときだけ。 `--find` の値などは含まない）。
    pub help: bool,
}

/// 保存先の一覧の見出し（指定した場所の実際のパスは、出力しない）。
#[must_use]
pub fn data_label(locations: &cli::Options) -> &'static str {
    if locations.data_dir.is_some() {
        "<data-dir>"
    } else if locations.profile_dir.is_some() {
        "<profile-dir>\\data"
    } else {
        "%LOCALAPPDATA%\\Furler"
    }
}

/// 引数を解析する。
///
/// # Errors
/// 未知のオプション、値の欠落、余分な引数のとき。 ファイルの指定がないときは、`path` が空（保存先の一覧を表示する）。
pub fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut o = Options {
        limit: 50,
        ..Options::default()
    };
    let mut locations = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--profile-dir" | "--data-dir" => {
                locations.push(OsString::from(a));
                locations.extend(it.next().map(OsString::from));
            }
            "--out" => o.out = Some(it.next().ok_or("--out に値がない")?.clone()),
            "--limit" => {
                o.limit = it
                    .next()
                    .ok_or("--limit に値がない")?
                    .parse()
                    .map_err(|_| "--limit は数値")?
            }
            "--find" => o.find = Some(it.next().ok_or("--find に値がない")?.clone()),
            "--migrate-config" => {
                o.migrate_config = Some(it.next().ok_or("--migrate-config に値がない")?.clone());
            }
            "--monitors" => o.monitors = true,
            "--list" => o.list = true,
            "--dirs" => o.dirs = true,
            "--top-dirs" => o.top_dirs = true,
            "--ext" => o.ext = true,
            "--help" | "-h" => o.help = true,
            s if s.starts_with("--") => return Err(format!("未知のオプション: {s}")),
            s if o.path.is_empty() => o.path = s.to_string(),
            s => return Err(format!("余分な引数: {s}")),
        }
    }
    o.locations = cli::parse_args(&locations).map_err(|e| e.message())?;
    let file_options =
        !o.path.is_empty() || o.list || o.find.is_some() || o.dirs || o.top_dirs || o.ext;
    if !locations.is_empty() && (!o.path.is_empty() || o.monitors || o.migrate_config.is_some()) {
        return Err("--profile-dir と --data-dir は、保存先の一覧でだけ使える".to_string());
    }
    if o.monitors && (file_options || o.migrate_config.is_some()) {
        return Err(
            "--monitors は、ファイルの指定と、他の処理のオプションとは、同時に使えない".to_string(),
        );
    }
    if o.migrate_config.is_some() && file_options {
        return Err("--migrate-config は、ファイルの指定と、--list などの表示のオプションとは、同時に使えない".to_string());
    }
    Ok(o)
}

/// `--monitors` の出力。 `monitors` は、列挙の結果（失敗したとき `None`）。 一覧が得られないときは、原因を返す。
///
/// # Errors
/// 列挙に失敗した、または接続しているモニターが 1 つも得られないとき。
pub fn render_monitors(monitors: Option<&[MonitorInfo]>) -> Result<String, String> {
    match monitors {
        Some(list) if !list.is_empty() => Ok(format_listing(list)),
        _ => Err(
            "モニターの情報を得られない（接続しているモニターが 1 つも得られなかった）".to_string(),
        ),
    }
}

pub fn safe(s: &str) -> String {
    render_dir(s).text()
}

fn le_u16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn le_u32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn le_u64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// UNIX 時刻（秒）を、日本標準時の `yyyy-mm-dd hh:mm:ss` にする。
pub fn jst(secs: i64) -> String {
    let t = secs.saturating_add(9 * 3600);
    let days = t.div_euclid(86_400);
    let rem = t.rem_euclid(86_400);
    // 1970-01-01 からの日数を、暦の日付にする（Howard Hinnant の civil_from_days）。
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn limited<T>(items: impl Iterator<Item = T>, limit: usize) -> Vec<T> {
    if limit == 0 {
        items.collect()
    } else {
        items.take(limit).collect()
    }
}

fn ok(b: bool) -> &'static str {
    if b { "一致" } else { "不一致" }
}

fn inspect_snapshot(bytes: &[u8], o: &Options, out: &mut String) {
    let _ = writeln!(out, "種類: スナップショット（FSNP）");
    let _ = writeln!(out, "ファイルの大きさ: {} バイト", bytes.len());
    if bytes.len() < HEADER_LEN {
        let _ = writeln!(
            out,
            "ヘッダー（{HEADER_LEN} バイト）に足りない。 破損している"
        );
        return;
    }
    let (version, layout, codec) = (
        le_u16(bytes, 4).unwrap_or(0),
        bytes.get(6).copied().unwrap_or(0),
        bytes.get(7).copied().unwrap_or(0),
    );
    let items = le_u64(bytes, 8).unwrap_or(0);
    let raw_len = le_u64(bytes, 16).unwrap_or(0);
    let comp_len = le_u64(bytes, 24).unwrap_or(0);
    let body_crc = le_u32(bytes, 32).unwrap_or(0);
    let fingerprint = le_u64(bytes, 36).unwrap_or(0);
    let header_crc = le_u32(bytes, 44).unwrap_or(0);
    let header_ok = bytes.get(..44).is_some_and(|h| crc32(h) == header_crc);
    let payload = bytes.get(HEADER_LEN..).unwrap_or(&[]);
    let _ = writeln!(out, "\n## ヘッダー（{HEADER_LEN} バイト）");
    let _ = writeln!(
        out,
        "- 形式の版: {version}（このツールが対応する版: {SNAPSHOT_VERSION}）"
    );
    let _ = writeln!(
        out,
        "- 並び: {layout}（1 = ディレクトリ表）、圧縮方式: {codec}（1 = zstd）"
    );
    let _ = writeln!(out, "- 項目数（宣言）: {items}");
    let _ = writeln!(
        out,
        "- 圧縮前の長さ: {raw_len} バイト、圧縮後の長さ（宣言）: {comp_len} バイト、実際の本体の長さ: {} バイト",
        payload.len()
    );
    if raw_len > 0 {
        let _ = writeln!(
            out,
            "- 圧縮率: {:.1}%",
            comp_len as f64 * 100.0 / raw_len as f64
        );
    }
    let _ = writeln!(out, "- 本体の CRC-32（宣言）: {body_crc:08x}");
    let _ = writeln!(out, "- 定義の指紋: {fingerprint:016x}");
    let _ = writeln!(
        out,
        "- ヘッダーの CRC-32: {header_crc:08x}（計算値と{}）",
        ok(header_ok)
    );
    let _ = writeln!(out, "\n## 検証と復号");
    let data = match decode_snapshot(bytes, fingerprint, &SnapshotLimits::default(), false) {
        Ok(d) => {
            let _ = writeln!(
                out,
                "- 結果: 成功（長さ、マジック、版、CRC、上限、構造のすべてに合格）"
            );
            d
        }
        Err(e) => {
            let _ = writeln!(
                out,
                "- 結果: 失敗 {e:?}（アプリケーションは、このファイルを使わず、作り直す）"
            );
            return;
        }
    };
    print_index(&data, o, out);
}

fn print_index(data: &IndexData, o: &Options, out: &mut String) {
    let _ = writeln!(out, "\n## 内容");
    let _ = writeln!(
        out,
        "- 生存する項目: {}、ディレクトリ: {}",
        data.live_items(),
        data.live_dirs()
    );
    let _ = writeln!(
        out,
        "- 項目の領域: {}、ディレクトリの領域: {}",
        data.item_slots(),
        data.dir_slots()
    );
    let _ = writeln!(
        out,
        "- 孤立したサロゲートを含む名前（側表）の項目: {}",
        data.lossy_item_count()
    );
    let lists = data.child_lists();
    let roots: Vec<u32> = data
        .dirs_parent_first()
        .into_iter()
        .filter(|&d| data.dir_parent(d).is_none())
        .collect();
    let _ = writeln!(out, "- 根のディレクトリ: {}", roots.len());
    for r in limited(roots.iter(), o.limit) {
        let _ = writeln!(
            out,
            "  - {}（直下 {} 項目、{} ディレクトリ）",
            safe(&data.dir_path(*r)),
            lists.items_of(*r).len(),
            lists.dirs_of(*r).len()
        );
    }
    let paths = || data.alive_items().filter_map(|id| data.item_full_path(id));
    if o.list {
        let _ = writeln!(out, "\n## 項目（先頭から）");
        for p in limited(paths(), o.limit) {
            let _ = writeln!(out, "{}", safe(&p));
        }
    }
    if let Some(needle) = &o.find {
        let n = needle.to_lowercase();
        let _ = writeln!(out, "\n## 「{}」を含む項目", safe(needle));
        let hits: Vec<String> = paths().filter(|p| p.to_lowercase().contains(&n)).collect();
        let _ = writeln!(out, "一致: {} 件", hits.len());
        for p in limited(hits.iter(), o.limit) {
            let _ = writeln!(out, "{}", safe(p));
        }
    }
    if o.dirs {
        let _ = writeln!(out, "\n## ディレクトリ");
        for d in limited(
            data.dirs_parent_first()
                .into_iter()
                .filter(|&d| data.is_dir_alive(d)),
            o.limit,
        ) {
            let _ = writeln!(out, "{}", safe(&data.dir_path(d)));
        }
    }
    if o.top_dirs {
        let _ = writeln!(out, "\n## 項目の多いディレクトリ");
        let mut v: Vec<(usize, u32)> = data
            .dirs_parent_first()
            .into_iter()
            .filter(|&d| data.is_dir_alive(d))
            .map(|d| (lists.items_of(d).len(), d))
            .collect();
        v.sort_by_key(|(n, d)| (std::cmp::Reverse(*n), *d));
        for (n, d) in limited(v.iter(), o.limit) {
            let _ = writeln!(out, "{n:>8}  {}", safe(&data.dir_path(*d)));
        }
    }
    if o.ext {
        let _ = writeln!(out, "\n## 拡張子ごとの件数");
        let mut counts: HashMap<String, usize> = HashMap::new();
        for id in data.alive_items() {
            let name = data.item_name(id);
            let ext = name
                .rsplit_once('.')
                .filter(|(stem, _)| !stem.is_empty())
                .map_or_else(|| "（なし）".to_string(), |(_, e)| e.to_lowercase());
            *counts.entry(ext).or_default() += 1;
        }
        let mut v: Vec<(String, usize)> = counts.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for (e, n) in limited(v.iter(), o.limit) {
            let _ = writeln!(out, "{n:>8}  {}", safe(e));
        }
    }
}

/// 履歴のヘッダーの大きさ（バイト）。
const HISTORY_HEADER_LEN: usize = 20;

fn inspect_history(bytes: &[u8], o: &Options, out: &mut String) {
    let _ = writeln!(out, "種類: 履歴（FHST）");
    let _ = writeln!(out, "ファイルの大きさ: {} バイト", bytes.len());
    if bytes.len() < HISTORY_HEADER_LEN {
        // 存在しない欄を、`0` と表示しない（全体レビュー CFG-09）。
        let _ = writeln!(
            out,
            "ヘッダー（{HISTORY_HEADER_LEN} バイト）に足りない。 破損している"
        );
        return;
    }
    let _ = writeln!(out, "\n## ヘッダー（20 バイト）");
    let _ = writeln!(
        out,
        "- 形式の版: {}（このツールが対応する版: {HISTORY_VERSION}）",
        le_u16(bytes, 4).unwrap_or(0)
    );
    let _ = writeln!(out, "- 件数（宣言）: {}", le_u32(bytes, 8).unwrap_or(0));
    let _ = writeln!(
        out,
        "- 本体の CRC-32（宣言）: {:08x}",
        le_u32(bytes, 12).unwrap_or(0)
    );
    let header_ok = bytes
        .get(..16)
        .is_some_and(|h| crc32(h) == le_u32(bytes, 16).unwrap_or(1));
    let _ = writeln!(
        out,
        "- ヘッダーの CRC-32: {:08x}（計算値と{}）",
        le_u32(bytes, 16).unwrap_or(0),
        ok(header_ok)
    );
    let entries = match decode_history(bytes, &HistoryLimits::default()) {
        Ok(e) => {
            let _ = writeln!(out, "\n## 検証と復号\n- 結果: 成功");
            e
        }
        Err(e) => {
            let _ = writeln!(
                out,
                "\n## 検証と復号\n- 結果: 失敗 {e:?}（アプリケーションは、履歴を空にして起動する）"
            );
            return;
        }
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0);
    let total_runs: u64 = entries.iter().map(|e| u64::from(e.count)).sum();
    let _ = writeln!(
        out,
        "- 項目: {} 件、実行回数の合計: {total_runs}",
        entries.len()
    );
    let mut rows: Vec<(u64, &furler_core::history::store::HistoryEntry)> = entries
        .iter()
        .map(|e| (score(e.count, e.last, now), e))
        .collect();
    if o.list {
        rows.sort_by_key(|(_, e)| std::cmp::Reverse(e.last));
        let _ = writeln!(out, "\n## 履歴（最終実行が新しい順）");
    } else {
        rows.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
        let _ = writeln!(
            out,
            "\n## 履歴（順位の値の降順。 値は、このツールの実行時刻で計算）"
        );
    }
    let _ = writeln!(
        out,
        "{:>4} {:>6}  {:<19}  {:>16}  パス",
        "順", "回数", "最終実行（JST）", "順位の値"
    );
    for (i, (s, e)) in limited(rows.iter(), o.limit).into_iter().enumerate() {
        let _ = writeln!(
            out,
            "{:>4} {:>6}  {:<19}  {s:>16}  {}",
            i + 1,
            e.count,
            jst(e.last),
            safe(&e.path)
        );
    }
}

/// 読み込むファイルの大きさの上限（バイト）。 スナップショットの本体の上限（256 MiB）に、ヘッダーの余裕を足した値。
pub const MAX_INPUT_BYTES: u64 = 257 * 1024 * 1024;

fn inspect_lnk(bytes: &[u8], out: &mut String) {
    let _ = writeln!(out, "種類: ショートカット（.lnk）");
    let _ = writeln!(out, "ファイルの大きさ: {} バイト", bytes.len());
    match furler_core::actions::lnk::local_target(bytes) {
        Some(t) => {
            let _ = writeln!(out, "リンク先（LinkInfo の LocalBasePath）: {}", safe(&t));
            let _ = writeln!(
                out,
                "判定: できる。 リンク先がなければ、OS の画面を許して実行する（OS が、追跡と、見つからないときの表示を行う）"
            );
        }
        None => {
            let _ = writeln!(
                out,
                "判定: できない（LinkInfo がない、ネットワーク、非 ASCII など）。 実行は、従来どおり OS に任せる"
            );
        }
    }
}

/// 入力の内容を、種類に応じて表示する文字列にする。 `label` は、見出しに出す名前。
///
/// # Errors
/// 先頭のマジックが、スナップショット、履歴、`.lnk` のいずれでもないとき。
pub fn inspect_bytes(label: &str, bytes: &[u8], o: &Options) -> Result<String, String> {
    let mut out = String::new();
    let _ = writeln!(out, "# {}", safe(label));
    match bytes.get(..4) {
        Some(b"FSNP") => inspect_snapshot(bytes, o, &mut out),
        Some(b"FHST") => inspect_history(bytes, o, &mut out),
        // `.lnk`（`HeaderSize` = 0x4C）。 実行前のリンク先の確認（`actions/5.9`）が、判定できるかを示す。
        Some([0x4C, 0, 0, 0]) => inspect_lnk(bytes, &mut out),
        _ => return Err("未知の形式（先頭が FSNP、FHST、.lnk のいずれでもない）".to_string()),
    }
    Ok(out)
}

/// 保存ファイルの種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// インデックスのスナップショット（`idx_*.snap`）。
    Snapshot,
    /// 実行履歴（`history.bin`）。
    History,
}

/// 保存ファイルの検証の結果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// アプリケーションが、使える内容である。
    Valid,
    /// 破損または未対応の版。 アプリケーションは、使わずに作り直す（スナップショット）、または空で起動する（履歴）。
    Invalid(String),
    /// 読まなかった（大きすぎる、読めない、未知の形式）。
    Skipped(String),
}

/// 保存ファイル 1 件の要約（一覧と、レポートに使う）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSummary {
    /// ファイル名。
    pub name: String,
    /// 種類。 判定できなかったとき `None`。
    pub kind: Option<FileKind>,
    /// ファイルの大きさ（バイト）。
    pub bytes: u64,
    /// 更新時刻（UNIX 時刻の秒）。
    pub modified: Option<i64>,
    /// 形式の版（ヘッダーの値）。
    pub format_version: Option<u16>,
    /// 項目数（検証に成功したときだけ）。
    pub items: Option<u64>,
    /// 検証の結果。
    pub verdict: Verdict,
}

/// 内容を検証して、要約にする。 `bytes` は、ファイルの全体。
#[must_use]
pub fn summarize(name: &str, bytes: &[u8], modified: Option<i64>) -> FileSummary {
    let mut s = FileSummary {
        name: name.to_string(),
        kind: None,
        bytes: bytes.len() as u64,
        modified,
        format_version: le_u16(bytes, 4),
        items: None,
        verdict: Verdict::Skipped("未知の形式".to_string()),
    };
    match bytes.get(..4) {
        Some(b"FSNP") => {
            s.kind = Some(FileKind::Snapshot);
            // 定義の指紋は、ヘッダーの値を使う（現在の設定との一致は、見ない。 構造と CRC の検証だけを行う）。
            let fingerprint = le_u64(bytes, 36).unwrap_or(0);
            match decode_snapshot(bytes, fingerprint, &SnapshotLimits::default(), false) {
                Ok(d) => {
                    s.items = Some(d.live_items());
                    s.verdict = Verdict::Valid;
                }
                Err(e) => s.verdict = Verdict::Invalid(format!("{e:?}")),
            }
        }
        Some(b"FHST") => {
            s.kind = Some(FileKind::History);
            match decode_history(bytes, &HistoryLimits::default()) {
                Ok(entries) => {
                    s.items = Some(entries.len() as u64);
                    s.verdict = Verdict::Valid;
                }
                Err(e) => s.verdict = Verdict::Invalid(format!("{e:?}")),
            }
        }
        _ => {}
    }
    s
}

/// ファイルを読み、要約にする。 大きすぎる、または読めないとき、`Skipped` にする。
#[must_use]
pub fn summarize_file(path: &std::path::Path) -> FileSummary {
    summarize_file_limited(path, MAX_INPUT_BYTES)
}

/// `summarize_file` の、読む大きさの上限を指定できる版（試験用に分けた）。
fn summarize_file_limited(path: &std::path::Path, max_bytes: u64) -> FileSummary {
    summarize_and_sample(path, max_bytes, None).0
}

/// ファイルを、上限の大きさまでだけ、1 回読み、要約にする。 `sample_limit` があれば、同じ内容から、パスの見本も取り出す
/// （`furler-report --full`。 読み直し、復号のやり直しをしない。 全体レビュー CFG-02）。 大きすぎる、または読めないファイルは、
/// 要約を `Skipped` にして、見本は空にする。
fn summarize_and_sample(
    path: &std::path::Path,
    max_bytes: u64,
    sample_limit: Option<usize>,
) -> (FileSummary, Vec<String>) {
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let skipped = |bytes: u64, why: String| {
        (
            FileSummary {
                name: name.clone(),
                kind: None,
                bytes,
                modified: None,
                format_version: None,
                items: None,
                verdict: Verdict::Skipped(why),
            },
            Vec::new(),
        )
    };
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) => return skipped(0, format!("読めない（{:?}）", e.kind())),
    };
    if meta.len() > max_bytes {
        return skipped(meta.len(), "大きすぎる".to_string());
    }
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_secs()).ok());
    // 確認の後に大きくなったファイルも、上限を超えて読まない。
    let read = std::fs::File::open(path).and_then(|f| read_bounded(f, max_bytes));
    match read {
        Ok(None) => skipped(meta.len(), "大きすぎる".to_string()),
        Ok(Some(bytes)) => {
            let samples = sample_limit.map_or_else(Vec::new, |n| sample_paths(&bytes, n));
            (summarize(&name, &bytes, modified), samples)
        }
        Err(e) => skipped(meta.len(), format!("読めない（{:?}）", e.kind())),
    }
}

/// 上限（`max_bytes`）までを読む。 上限を超える内容は、超えた分を読まず、`None`（大きすぎる）。
fn read_bounded(r: impl std::io::Read, max_bytes: u64) -> std::io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(r, max_bytes + 1), &mut bytes)?;
    Ok((bytes.len() as u64 <= max_bytes).then_some(bytes))
}

/// 保存ファイルの要約と、ファイルごとのパスの見本（名前、パスの一覧）。 `sample_limit` が `None` なら、見本は空。
pub type StorageReport = (Vec<FileSummary>, Vec<(String, Vec<String>)>);

/// `summarize_storage` に、パスの見本を加えた版。 各ファイルを、1 回だけ、`MAX_INPUT_BYTES` までを読む。
#[must_use]
pub fn summarize_storage_with_samples(
    dir: &std::path::Path,
    sample_limit: Option<usize>,
) -> StorageReport {
    summarize_storage_limited(dir, MAX_INPUT_BYTES, sample_limit)
}

fn summarize_storage_limited(
    dir: &std::path::Path,
    max_bytes: u64,
    sample_limit: Option<usize>,
) -> StorageReport {
    let mut summaries = Vec::new();
    let mut samples = Vec::new();
    for p in storage_paths(dir) {
        let (s, found) = summarize_and_sample(&p, max_bytes, sample_limit);
        if sample_limit.is_some() {
            samples.push((s.name.clone(), found));
        }
        summaries.push(s);
    }
    (summaries, samples)
}

/// 保存先のフォルダーにある、スナップショットと履歴のパス（名前の順）。 フォルダーがなければ、空。
fn storage_paths(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<std::path::PathBuf> = read
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                n == "history.bin" || (n.starts_with("idx_") && n.ends_with(".snap"))
            })
        })
        .collect();
    paths.sort();
    paths
}

/// 保存先のフォルダーにある、スナップショットと履歴を、名前の順に要約する。 フォルダーがなければ、空。
#[must_use]
pub fn summarize_storage(dir: &std::path::Path) -> Vec<FileSummary> {
    storage_paths(dir)
        .iter()
        .map(|p| summarize_file(p))
        .collect()
}

/// 要約の一覧を、表示する文字列にする。
#[must_use]
pub fn render_summaries(dir_label: &str, list: &[FileSummary]) -> String {
    let mut out = format!("# 保存ファイル（{}）\n", safe(dir_label));
    if list.is_empty() {
        out.push_str("スナップショットと履歴は、見つからない\n");
        return out;
    }
    for s in list {
        let kind = match s.kind {
            Some(FileKind::Snapshot) => "スナップショット",
            Some(FileKind::History) => "履歴",
            None => "不明",
        };
        let when = s.modified.map_or_else(|| "不明".to_string(), jst);
        let verdict = match &s.verdict {
            Verdict::Valid => "検証に成功".to_string(),
            Verdict::Invalid(e) => format!("検証に失敗 {e}"),
            Verdict::Skipped(e) => format!("読まなかった: {e}"),
        };
        let items = s.items.map_or_else(String::new, |n| format!("、項目 {n}"));
        let version = s
            .format_version
            .map_or_else(String::new, |v| format!("、版 {v}"));
        let _ = writeln!(
            out,
            "- {}: {kind}、{} バイト、更新 {when} JST{version}{items}、{verdict}",
            safe(&s.name),
            s.bytes
        );
    }
    out.push_str(
        "\n内容は、ファイルを指定して表示する（例: furler-inspect <ファイル> --top-dirs）\n",
    );
    out
}

/// 内容のパスを、先頭から最大 `limit` 件取り出す（`furler-report --full`）。 スナップショットは項目のフルパス、履歴は最終実行の新しい順。
/// 検証に失敗するファイル、種類の不明なファイルは、空。 表示用に、制御文字を可視化する。
#[must_use]
pub fn sample_paths(bytes: &[u8], limit: usize) -> Vec<String> {
    match bytes.get(..4) {
        Some(b"FSNP") => {
            let fingerprint = le_u64(bytes, 36).unwrap_or(0);
            decode_snapshot(bytes, fingerprint, &SnapshotLimits::default(), false)
                .map(|d| {
                    d.alive_items()
                        .filter_map(|id| d.item_full_path(id))
                        .take(limit)
                        .map(|p| safe(&p))
                        .collect()
                })
                .unwrap_or_default()
        }
        Some(b"FHST") => decode_history(bytes, &HistoryLimits::default())
            .map(|mut entries| {
                entries.sort_by_key(|e| std::cmp::Reverse(e.last));
                entries.iter().take(limit).map(|e| safe(&e.path)).collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use furler_core::history::codec::encode as encode_history;
    use furler_core::history::store::HistoryEntry;
    use furler_core::index::cap::CapCounter;
    use furler_core::index::flags::ItemFlags;
    use furler_core::index::snapshot::encode as encode_snapshot;
    use furler_core::ui::layout::Rect;
    use std::sync::Arc;

    /// 項目 2 件のスナップショット。
    pub(crate) fn snapshot_bytes() -> Vec<u8> {
        let mut data = IndexData::new(Arc::new(CapCounter::new(100)), false);
        let dir = data
            .ensure_dir("C:\\data", None)
            .expect("ディレクトリを作れる");
        data.add_item(dir, "a.txt", None, ItemFlags::EMPTY);
        data.add_item(dir, "b\u{200B}.md", None, ItemFlags::EMPTY);
        encode_snapshot(&data, 7)
    }

    pub(crate) fn history_bytes() -> Vec<u8> {
        encode_history(&[
            HistoryEntry {
                path: "C:\\old.exe".to_string(),
                count: 2,
                last: 1_000,
            },
            HistoryEntry {
                path: "C:\\new.exe".to_string(),
                count: 1,
                last: 2_000,
            },
        ])
    }

    /// `nfr/10.5`: スナップショットを検証し、項目数を数える。
    #[test]
    fn command_line_6_2_the_listing_accepts_the_location_options() {
        let o = parse_args(&args(&["--profile-dir", "p", "--data-dir", "d"])).unwrap();
        assert_eq!(o.locations.profile_dir.as_deref(), Some("p"));
        assert_eq!(o.locations.data_dir.as_deref(), Some("d"));
        assert_eq!(data_label(&o.locations), "<data-dir>");
        let o = parse_args(&args(&["--profile-dir", "p"])).unwrap();
        assert_eq!(data_label(&o.locations), "<profile-dir>\\data");
        assert_eq!(
            data_label(&parse_args(&args(&[])).unwrap().locations),
            "%LOCALAPPDATA%\\Furler"
        );
        for bad in [
            &["--config", "c"][..],
            &["--data-dir"],
            &["--data-dir", "d", "file.snap"],
            &["--data-dir", "d", "--monitors"],
            &["--profile-dir", "p", "--migrate-config", "c"],
        ] {
            assert!(parse_args(&args(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn nfr_10_5_a_valid_snapshot_is_summarized_with_its_item_count() {
        let s = summarize("idx_x.snap", &snapshot_bytes(), Some(0));
        assert_eq!(s.kind, Some(FileKind::Snapshot));
        assert_eq!(s.verdict, Verdict::Valid);
        assert_eq!(s.items, Some(2));
        assert_eq!(s.format_version, Some(SNAPSHOT_VERSION));
    }

    #[test]
    fn nfr_10_5_a_valid_history_is_summarized_with_its_entry_count() {
        let s = summarize("history.bin", &history_bytes(), None);
        assert_eq!(s.kind, Some(FileKind::History));
        assert_eq!(s.verdict, Verdict::Valid);
        assert_eq!(s.items, Some(2));
        assert_eq!(s.format_version, Some(HISTORY_VERSION));
    }

    /// 本体を 1 バイト書き換えると、検証に失敗する（破損を、成功と誤らない）。
    #[test]
    fn nfr_10_5_a_damaged_or_unknown_file_is_not_reported_valid() {
        for (name, mut bytes) in [("s", snapshot_bytes()), ("h", history_bytes())] {
            // 本体の中ほどの 1 バイトを書き換える。
            let mid = bytes.len() * 3 / 4;
            bytes[mid] ^= 0xFF;
            let s = summarize(name, &bytes, None);
            assert!(matches!(s.verdict, Verdict::Invalid(_)), "{name}: {s:?}");
            assert_eq!(s.items, None);
            // 短く切り詰めた場合も、失敗する。
            let s = summarize(name, &bytes[..10], None);
            assert!(
                matches!(s.verdict, Verdict::Invalid(_)),
                "{name} 切り詰め: {s:?}"
            );
        }
        let s = summarize("x", b"hello world", None);
        assert_eq!(
            (s.kind, &s.verdict),
            (None, &Verdict::Skipped("未知の形式".to_string()))
        );
        let s = summarize("empty", b"", None);
        assert_eq!(s.kind, None);
    }

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    /// window-placement/8.4: `--monitors` は単独で解釈する。 ファイル、`--list` など、ほかの処理のオプションとは同時に使えない。
    #[test]
    fn window_placement_8_4_monitors_option_excludes_other_actions() {
        assert!(parse_args(&args(&["--monitors"])).unwrap().monitors);
        assert!(!parse_args(&args(&[])).unwrap().monitors);
        let ok = parse_args(&args(&["--monitors", "--out", "x.txt", "--limit", "3"])).unwrap();
        assert!(ok.monitors && ok.out.as_deref() == Some("x.txt"));
        for other in [
            vec!["--monitors", "file.snap"],
            vec!["file.snap", "--monitors"],
            vec!["--monitors", "--list"],
            vec!["--monitors", "--find", "a"],
            vec!["--monitors", "--dirs"],
            vec!["--monitors", "--top-dirs"],
            vec!["--monitors", "--ext"],
            vec!["--monitors", "--migrate-config", "old.toml"],
            vec!["--migrate-config", "old.toml", "--monitors"],
        ] {
            let e = parse_args(&args(&other)).expect_err(&format!("{other:?}"));
            assert!(e.contains("--monitors"), "{other:?}: {e}");
        }
        // 既存の組み合わせの検査は、変わらない。
        assert!(parse_args(&args(&["--migrate-config", "a", "--list"])).is_err());
    }

    /// window-placement/8.3: 列挙に失敗、または 0 件のとき、原因を返す。 得られたときは、一覧を返す。
    #[test]
    fn window_placement_8_3_render_monitors_reports_failure_and_lists_monitors() {
        assert!(render_monitors(None).is_err());
        assert!(render_monitors(Some(&[])).is_err());
        let one = MonitorInfo {
            device: r"\\.\DISPLAY1".to_string(),
            number: Some(1),
            primary: true,
            bounds: Rect {
                left: 0,
                top: 0,
                right: 100,
                bottom: 50,
            },
            work: Rect {
                left: 0,
                top: 0,
                right: 100,
                bottom: 40,
            },
            dpi: 96,
        };
        let text = render_monitors(Some(&[one])).unwrap();
        assert!(text.starts_with("Number  Device"), "{text}");
        assert!(text.contains("primary"), "{text}");
        assert!(text.lines().count() == 2, "{text}");
    }

    #[test]
    fn nfr_10_5_inspect_bytes_shows_each_kind_and_rejects_unknown() {
        let o = Options {
            limit: 50,
            list: true,
            ..Options::default()
        };
        let text = inspect_bytes("snap", &snapshot_bytes(), &o).expect("スナップショット");
        assert!(text.contains("種類: スナップショット"), "{text}");
        assert!(text.contains("C:\\data\\a.txt"), "{text}");
        // 幅のない文字は、可視化する。
        assert!(text.contains("‹U+200B›"), "{text}");
        let text = inspect_bytes("hist", &history_bytes(), &o).expect("履歴");
        assert!(text.contains("種類: 履歴"), "{text}");
        assert!(
            text.find("new.exe") < text.find("old.exe"),
            "最終実行の新しい順: {text}"
        );
        assert!(inspect_bytes("x", b"zzzz", &o).is_err());
        assert!(inspect_bytes("x", b"", &o).is_err());
    }

    #[test]
    fn nfr_10_5_sample_paths_are_limited_and_empty_for_unreadable_input() {
        assert_eq!(sample_paths(&snapshot_bytes(), 1).len(), 1);
        assert_eq!(sample_paths(&snapshot_bytes(), 10).len(), 2);
        assert_eq!(
            sample_paths(&history_bytes(), 10),
            ["C:\\new.exe", "C:\\old.exe"]
        );
        assert!(sample_paths(&history_bytes(), 0).is_empty());
        assert!(sample_paths(b"junk", 5).is_empty());
        let mut broken = history_bytes();
        let last = broken.len() - 1;
        broken[last] ^= 0xFF;
        assert!(sample_paths(&broken, 5).is_empty());
    }

    #[test]
    fn nfr_10_5_parse_args_accepts_no_file_and_rejects_bad_options() {
        let v = |a: &[&str]| a.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        assert!(parse_args(&[]).expect("引数なし").path.is_empty());
        let o = parse_args(&v(&[
            "f.snap",
            "--limit",
            "3",
            "--find",
            "x",
            "--out",
            "o.txt",
            "--top-dirs",
        ]))
        .expect("全部");
        assert_eq!(
            (
                o.path.as_str(),
                o.limit,
                o.find.as_deref(),
                o.out.as_deref(),
                o.top_dirs
            ),
            ("f.snap", 3, Some("x"), Some("o.txt"), true)
        );
        assert_eq!(parse_args(&[]).expect("既定").limit, 50);
        assert!(parse_args(&v(&["--nope"])).is_err());
        assert!(parse_args(&v(&["a", "b"])).is_err());
        assert!(parse_args(&v(&["--limit"])).is_err());
        assert!(parse_args(&v(&["--limit", "x"])).is_err());
    }

    /// 保存先の一覧: 保存ファイルだけを、名前の順に。 フォルダーがなければ空。
    #[test]
    fn nfr_10_5_storage_listing_picks_only_saved_files_in_name_order() {
        let dir = std::env::temp_dir().join(format!("furler-tools-inspect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("作成");
        std::fs::write(dir.join("idx_b.snap"), snapshot_bytes()).expect("書き込み");
        std::fs::write(dir.join("idx_a.snap"), b"broken").expect("書き込み");
        std::fs::write(dir.join("history.bin"), history_bytes()).expect("書き込み");
        std::fs::write(dir.join("furler.log"), b"x").expect("書き込み");
        std::fs::write(dir.join("idx_c.tmp"), b"x").expect("書き込み");
        let list = summarize_storage(&dir);
        let names: Vec<&str> = list.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["history.bin", "idx_a.snap", "idx_b.snap"]);
        assert!(matches!(
            list[1].verdict,
            Verdict::Invalid(_) | Verdict::Skipped(_)
        ));
        assert_eq!(list[2].verdict, Verdict::Valid);
        assert!(list.iter().all(|f| f.modified.is_some()));
        let text = render_summaries("dir", &list);
        assert!(text.contains("history.bin: 履歴"), "{text}");
        assert!(text.contains("検証に成功"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(summarize_storage(&dir).is_empty());
        assert!(render_summaries("dir", &[]).contains("見つからない"));
    }

    /// 暦の境界（うるう日、世紀の年、年の初め、1970 年より前）で、日付が合う。 期待値は、Python の datetime（UTC+9）で求めた。
    #[test]
    fn nfr_10_5_jst_formats_calendar_boundaries() {
        for (secs, want) in [
            (0, "1970-01-01 09:00:00"),
            (1_700_000_000, "2023-11-15 07:13:20"),
            (-1, "1970-01-01 08:59:59"),
            (-31_536_000, "1969-01-01 09:00:00"),
            (68_169_600, "1972-02-29 09:00:00"),
            (951_696_000, "2000-02-28 09:00:00"),
            (951_782_400, "2000-02-29 09:00:00"),
            (951_868_800, "2000-03-01 09:00:00"),
            (1_000_000_000, "2001-09-09 10:46:40"),
            (1_709_164_800, "2024-02-29 09:00:00"),
            (1_735_689_600, "2025-01-01 09:00:00"),
            (4_107_542_400, "2100-03-01 09:00:00"),
        ] {
            assert_eq!(jst(secs), want, "{secs}");
        }
    }

    /// 上限ちょうどのファイルは読み、1 バイトでも超えると読まない。
    #[test]
    fn nfr_10_5_a_file_over_the_size_limit_is_skipped() {
        let dir = std::env::temp_dir().join(format!("furler-tools-limit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("作成");
        let path = dir.join("history.bin");
        let bytes = history_bytes();
        std::fs::write(&path, &bytes).expect("書き込み");
        let n = bytes.len() as u64;
        assert_eq!(summarize_file_limited(&path, n).verdict, Verdict::Valid);
        let over = summarize_file_limited(&path, n - 1);
        assert_eq!(over.verdict, Verdict::Skipped("大きすぎる".to_string()));
        assert_eq!(over.bytes, n);
        let missing = summarize_file(&dir.join("none.bin"));
        assert!(
            matches!(missing.verdict, Verdict::Skipped(ref e) if e.contains("読めない")),
            "{missing:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 全体レビュー CFG-02: 要約と見本は、上限までの 1 回の読み込みから作る。 上限を超えるファイルは、見本も空（読まない）。
    #[test]
    fn nfr_10_5_samples_come_from_the_same_bounded_read_as_the_summary() {
        let dir = std::env::temp_dir().join(format!("furler-tools-samples-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("作成");
        let hist = history_bytes();
        std::fs::write(dir.join("history.bin"), &hist).expect("書き込み");
        let n = hist.len() as u64;
        // 上限ちょうど: 要約も見本もある。
        let (sums, samples) = summarize_storage_limited(&dir, n, Some(5));
        assert_eq!(sums.len(), 1);
        assert_eq!(sums[0].verdict, Verdict::Valid);
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].0, "history.bin");
        assert!(!samples[0].1.is_empty(), "{samples:?}");
        // 上限を 1 バイト超える: 読まない。 要約は Skipped、見本は空（ファイル全体を読み込まない）。
        let (sums, samples) = summarize_storage_limited(&dir, n - 1, Some(5));
        assert_eq!(sums[0].verdict, Verdict::Skipped("大きすぎる".to_string()));
        assert_eq!(samples, vec![("history.bin".to_string(), Vec::new())]);
        // 見本を求めなければ、見本の一覧は空。
        let (_, none) = summarize_storage_limited(&dir, n, None);
        assert!(none.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 全体レビュー CFG-09: `--help` は、オプションの位置にあるときだけ使い方を求める。 `--find` の値は、検索語として扱う。
    #[test]
    fn nfr_10_5_help_is_an_option_but_not_a_value() {
        let v = |a: &[&str]| a.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        assert!(parse_args(&v(&["--help"])).expect("help").help);
        assert!(parse_args(&v(&["-h"])).expect("help").help);
        assert!(
            parse_args(&v(&["f.snap", "--list", "-h"]))
                .expect("help")
                .help
        );
        let o = parse_args(&v(&["f.snap", "--find", "--help"])).expect("find");
        assert!(!o.help);
        assert_eq!(o.find.as_deref(), Some("--help"));
        let o = parse_args(&v(&["f.snap", "--out", "-h"])).expect("out");
        assert!(!o.help);
        assert_eq!(o.out.as_deref(), Some("-h"));
        assert!(!parse_args(&v(&["f.snap"])).expect("plain").help);
    }

    /// 全体レビュー CFG-09: ヘッダーに足りない履歴は、存在しない欄を `0` と表示せず、破損と表示する。
    #[test]
    fn nfr_10_5_a_truncated_history_is_reported_as_corrupt() {
        let o = Options::default();
        for bytes in [&b"FHST"[..], &history_bytes()[..HISTORY_HEADER_LEN - 1]] {
            let mut out = String::new();
            inspect_history(bytes, &o, &mut out);
            assert!(out.contains("ヘッダー（20 バイト）に足りない"), "{out}");
            assert!(!out.contains("件数（宣言）"), "{out}");
        }
        // ちょうどの長さからは、通常の表示（ヘッダーの欄を出す）。
        let full = history_bytes();
        let mut out = String::new();
        inspect_history(&full[..HISTORY_HEADER_LEN], &o, &mut out);
        assert!(out.contains("件数（宣言）"), "{out}");
    }

    /// 全体レビュー CFG-02: 上限ちょうどは読み、1 バイトでも超えれば、上限 + 1 バイトまでで読むのをやめる。
    #[test]
    fn nfr_10_5_read_bounded_stops_one_byte_past_the_limit() {
        let data = vec![7u8; 10];
        assert_eq!(
            read_bounded(&data[..], 10).expect("読む"),
            Some(data.clone())
        );
        assert_eq!(read_bounded(&data[..], 9).expect("読む"), None);
        // 実際に読んだ量が、上限 + 1 バイトである（無制限に読まない）。
        let mut r = &data[..];
        let _ = read_bounded(&mut r, 3).expect("読む");
        assert_eq!(r.len(), 10 - 4);
    }

    /// 公開の入口は、既定の上限で、要約と見本を返す。
    #[test]
    fn nfr_10_5_summarize_storage_with_samples_uses_the_default_limit() {
        let dir = std::env::temp_dir().join(format!("furler-tools-public-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("作成");
        std::fs::write(dir.join("history.bin"), history_bytes()).expect("書き込み");
        let (sums, samples) = summarize_storage_with_samples(&dir, Some(3));
        assert_eq!(sums.len(), 1);
        assert_eq!(sums[0].verdict, Verdict::Valid);
        assert!(!samples[0].1.is_empty(), "{samples:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 履歴のヘッダーの CRC は、正しければ「一致」、壊れていれば「不一致」と表示する。
    #[test]
    fn nfr_10_5_history_header_crc_is_reported() {
        let o = Options::default();
        let mut out = String::new();
        inspect_history(&history_bytes(), &o, &mut out);
        assert!(out.contains("（計算値と一致）"), "{out}");
        let mut bad = history_bytes();
        bad[16] ^= 0xFF;
        let mut out = String::new();
        inspect_history(&bad, &o, &mut out);
        assert!(out.contains("（計算値と不一致）"), "{out}");
    }
}
