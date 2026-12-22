//! 設定ファイル（UTF-8 の TOML）の読み込みと、項目単位の読み取り（`nfr/5`）。
//!
//! - 大きさを先に検査し（上限 1 MiB）、構文の誤りを行番号つきで返す
//! - 各仕様は、[`Section`] で、自分の項目を読む。 型または範囲の誤りは、その項目だけ既定値にして警告する
//! - 読まれなかったキーは、[`ConfigDoc::report_unknown`] が、未知のキーとして警告する
//! - 設定ファイルを書き換えるコードを持たない（`nfr/5.10`）。 再読み込みは、`load` の再実行である

use super::diag::{CommonDiag, Detail, Diag, DiagBag};
use super::env_expand::{ExpandError, expand_env};
use super::limits::CONFIG_MAX_BYTES;
use super::store::{Dir, Storage, StoreError};
use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::RangeInclusive;
use toml::{Table, Value};

/// 設定ファイルの名前（設定用フォルダー）。
pub const CONFIG_FILE: &str = "config.toml";

/// 木をたどる深さの上限。 超える部分は、読まれなかったキーとして扱う。
const WALK_DEPTH_MAX: usize = 64;

/// 設定が既定値になる理由。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// ファイルがない（警告しない）。
    Missing,
    /// 上限を超えている。
    TooLarge {
        /// ファイルの大きさ。
        bytes: u64,
    },
    /// 読めない。
    Unreadable {
        /// OS のエラー番号。
        os_error: u32,
    },
    /// UTF-8 でない。
    NotUtf8,
    /// 構文の誤り。
    Syntax {
        /// 誤りの行（1 始まり。 不明なら 0）。
        line: u32,
    },
}

/// 読み込みの結果。
#[derive(Debug)]
pub enum ConfigLoad {
    /// 読めた。
    Loaded(ConfigDoc),
    /// 内蔵の既定値で動作する。
    Defaulted(ConfigError),
}

/// 解析済みの設定。 1 つのスレッドで使う。
#[derive(Debug)]
pub struct ConfigDoc {
    root: Table,
    used: RefCell<HashSet<String>>,
    /// 配下のキーを、まとめて読み済みとするパス（型を誤った値、読み飛ばした表）。 未知のキーの探索は、その中に入らない（CFG-07）。
    skipped: RefCell<HashSet<String>>,
    /// 旧キーとして報告したパス。 同じパスを新しいキーとして読んだとき、型の誤りを、二重に警告しない。
    legacy: RefCell<HashSet<String>>,
}

/// 配列の要素。
#[derive(Debug)]
pub enum Item<'a> {
    /// 文字列。
    Str(&'a str),
    /// 整数。
    Int(i64),
    /// 真偽。
    Bool(bool),
    /// 表。
    Table(Section<'a>),
    /// 上記以外（小数、日時、入れ子の配列）。
    Other,
}

/// `Section::get_parsed` に渡す値。 `toml` の型を、この module の外へ公開しないための薄い列挙である。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawValue<'a> {
    Int(i64),
    Str(&'a str),
    /// 整数と文字列以外（真偽値、小数、日時、配列、表）。
    Other,
}

/// 設定の 1 つの表（セクション）。
#[derive(Debug)]
pub struct Section<'a> {
    doc: &'a ConfigDoc,
    table: Option<&'a Table>,
    path: String,
}

/// 内部のキーのパスの区切り。 キーの名前に含まれていても、`join` が置き換えるため、`"a.b" = 1` と `[a]` の `b`、
/// 制御文字を含むキー（TOML の基本文字列の `\u001f`）と、`[a]` の `b` が衝突しない（全体レビュー A25、CFG-07）。
const PATH_SEP: char = '\u{1f}';
/// 配列の要素の番号の前の印。 `a[0]` という名前の最上位のキーと、`a` の 0 番目の要素が衝突しない（CFG-07）。
const INDEX_SEP: char = '\u{1e}';

fn join(path: &str, key: &str) -> String {
    let key = key.replace([PATH_SEP, INDEX_SEP], "\u{FFFD}");
    if path.is_empty() {
        key
    } else {
        format!("{path}{PATH_SEP}{key}")
    }
}

/// 配列 `path` の `i` 番目の要素のパス。
fn index_path(path: &str, i: usize) -> String {
    format!("{path}{INDEX_SEP}{i}")
}

/// 診断に出すキーの表記（区切りは `.`、要素の番号は `[i]`）。
fn key_detail(path: &str) -> Detail {
    let mut text = String::new();
    let mut chars = path.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            PATH_SEP => text.push('.'),
            INDEX_SEP => {
                text.push('[');
                while let Some(d) = chars.next_if(char::is_ascii_digit) {
                    text.push(d);
                }
                text.push(']');
            }
            _ => text.push(c),
        }
    }
    super::diag::key_detail(&text)
}

fn line_of(text: &str, offset: usize) -> u32 {
    let upto = text.get(..offset.min(text.len())).unwrap_or("");
    u32::try_from(upto.bytes().filter(|&b| b == b'\n').count() + 1).unwrap_or(0)
}

/// バイト列を解析する。 UTF-8 の BOM は、読み飛ばす。
pub fn parse(bytes: &[u8], bag: &mut DiagBag) -> ConfigLoad {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let Ok(text) = std::str::from_utf8(bytes) else {
        bag.push(Diag::new(CommonDiag::ConfigNotUtf8, Detail::None));
        return ConfigLoad::Defaulted(ConfigError::NotUtf8);
    };
    match toml::from_str::<Table>(text) {
        Ok(root) => ConfigLoad::Loaded(ConfigDoc {
            root,
            used: RefCell::new(HashSet::new()),
            skipped: RefCell::new(HashSet::new()),
            legacy: RefCell::new(HashSet::new()),
        }),
        Err(e) => {
            let line = e.span().map_or(0, |s| line_of(text, s.start));
            bag.push(Diag::new(CommonDiag::ConfigSyntax, Detail::Line(line)));
            ConfigLoad::Defaulted(ConfigError::Syntax { line })
        }
    }
}

/// 設定用フォルダーの設定ファイルを読む。 ファイルがなければ、警告せずに既定値にする（`nfr/5.2`）。
pub fn load(storage: &Storage, bag: &mut DiagBag) -> ConfigLoad {
    match storage.read_limited(Dir::Config, CONFIG_FILE, CONFIG_MAX_BYTES) {
        Ok(None) => ConfigLoad::Defaulted(ConfigError::Missing),
        Ok(Some(bytes)) => parse(&bytes, bag),
        Err(StoreError::TooLarge { bytes }) => {
            bag.push(Diag::new(CommonDiag::ConfigTooLarge, Detail::Count(bytes)));
            ConfigLoad::Defaulted(ConfigError::TooLarge { bytes })
        }
        Err(e) => {
            let os_error = if let StoreError::Io { os_error } = e {
                os_error
            } else {
                0
            };
            bag.push(Diag::new(
                CommonDiag::ConfigUnreadable,
                Detail::OsError(os_error),
            ));
            ConfigLoad::Defaulted(ConfigError::Unreadable { os_error })
        }
    }
}

impl ConfigDoc {
    /// 最上位の表。
    #[must_use]
    pub fn root(&self) -> Section<'_> {
        Section {
            doc: self,
            table: Some(&self.root),
            path: String::new(),
        }
    }

    /// 名前つきのセクション（表）。 なければ、空のセクションを返す。 表でない値は、誤りとして警告する。
    pub fn section(&self, name: &str, bag: &mut DiagBag) -> Section<'_> {
        self.root().subsection(name, bag).unwrap_or(Section {
            doc: self,
            table: None,
            path: name.to_string(),
        })
    }

    /// 最上位から、表だけをたどって、`path`（キーの名前の並び）の値を返す。 配列の中には入らない。 読んだ印は付けない。
    /// 旧キーの検出（`config_legacy`）が使う。
    pub(crate) fn lookup_path(&self, path: &[&str]) -> Option<&Value> {
        let (first, rest) = path.split_first()?;
        let mut value = self.root.get(*first)?;
        for key in rest {
            value = value.as_table()?.get(*key)?;
        }
        Some(value)
    }

    /// `path` の表の直下のキーの名前。 表でなければ空。 読んだ印は付けない。 旧キーの検出（`config_legacy`）が使う。
    pub(crate) fn table_keys(&self, path: &[&str]) -> Vec<String> {
        self.lookup_path(path)
            .and_then(Value::as_table)
            .map_or_else(Vec::new, |t| t.keys().cloned().collect())
    }

    /// `path` を、読み済みにし、配下を未知のキーとして探さない。 旧キーの検出が呼ぶ。
    pub(crate) fn mark_handled(&self, path: &[&str]) {
        let joined = path.iter().fold(String::new(), |acc, key| join(&acc, key));
        self.used.borrow_mut().insert(joined.clone());
        // 親の表も、読み済みにする（親が、読まれたキーを持たないと、未知のキーとして報告されるため）。
        let mut parent = String::new();
        for key in path.iter().take(path.len().saturating_sub(1)) {
            parent = join(&parent, key);
            self.used.borrow_mut().insert(parent.clone());
        }
        self.legacy.borrow_mut().insert(joined.clone());
        self.skipped.borrow_mut().insert(joined);
    }

    /// 読まれなかったキーを、すべて、未知のキーとして警告する。 すべての仕様の読み取りの後に呼ぶ。
    pub fn report_unknown(&self, bag: &mut DiagBag) {
        let used = self.used.borrow();
        let skipped = self.skipped.borrow();
        walk_unknown(&self.root, "", &used, &skipped, 0, bag);
    }
}

fn walk_unknown(
    t: &Table,
    path: &str,
    used: &HashSet<String>,
    skipped: &HashSet<String>,
    depth: usize,
    bag: &mut DiagBag,
) {
    for (k, v) in t {
        let p = join(path, k);
        if depth >= WALK_DEPTH_MAX || !used.contains(&p) {
            bag.push(Diag::new(CommonDiag::ConfigUnknownKey, key_detail(&p)));
            continue;
        }
        if skipped.contains(&p) {
            continue;
        }
        match v {
            Value::Table(sub) => walk_unknown(sub, &p, used, skipped, depth + 1, bag),
            Value::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    let element = index_path(&p, i);
                    if let Value::Table(sub) = item
                        && !skipped.contains(&element)
                    {
                        walk_unknown(sub, &element, used, skipped, depth + 1, bag);
                    }
                }
            }
            _ => {}
        }
    }
}

impl<'a> Section<'a> {
    fn mark(&self, key: &str) -> String {
        let p = join(&self.path, key);
        self.doc.used.borrow_mut().insert(p.clone());
        p
    }

    fn get(&self, key: &str) -> Option<&'a Value> {
        self.table.and_then(|t| t.get(key))
    }

    /// キーが書かれているか。 値の型は問わない。 読んだ印（未知のキーの判定）は付けない。
    /// 必須のキーの欠落と、型の誤り（読み取りが `None` を返す）を区別するために使う。
    #[must_use]
    pub fn contains(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// キーの値が、文字列か。 読み取りの印は付けない。
    #[must_use]
    pub fn is_string(&self, key: &str) -> bool {
        matches!(self.get(key), Some(Value::String(_)))
    }

    /// 値の誤りを警告し、その配下のキーを、未知のキーとして探さない（誤った型の表や配列の中身を、連鎖して報告しない）。
    fn invalid(&self, path: &str, bag: &mut DiagBag) {
        // 旧キーとして報告済みのパス（`config_legacy`）は、型の誤りとして、二重に警告しない。
        if self.doc.legacy.borrow().contains(path) {
            return;
        }
        self.doc.skipped.borrow_mut().insert(path.to_string());
        bag.push(Diag::new(CommonDiag::ConfigInvalidValue, key_detail(path)));
    }

    /// この表の中身を、すべて読み済みにする。 呼び出し側が、この表を、別の理由（名前の重複、上限の超過）で使わないときに呼ぶ。
    pub fn skip_all(&self) {
        self.doc.skipped.borrow_mut().insert(self.path.clone());
    }

    /// 真偽の項目。 誤りは、既定値にして警告する。
    pub fn get_bool(&self, key: &str, default: bool, bag: &mut DiagBag) -> bool {
        let p = self.mark(key);
        match self.get(key) {
            None => default,
            Some(Value::Boolean(b)) => *b,
            Some(_) => {
                self.invalid(&p, bag);
                default
            }
        }
    }

    /// 真偽の項目（省略できる）。 省略は `None`（引き継ぎ先、または、スタイルの既定を使う）。 型の誤りは、`None` にして警告する。
    pub fn get_opt_bool(&self, key: &str, bag: &mut DiagBag) -> Option<bool> {
        let p = self.mark(key);
        match self.get(key) {
            None => None,
            Some(Value::Boolean(b)) => Some(*b),
            Some(_) => {
                self.invalid(&p, bag);
                None
            }
        }
    }

    /// 範囲つきの整数の項目。 型または範囲の誤りは、既定値にして警告する。
    pub fn get_int(
        &self,
        key: &str,
        range: RangeInclusive<i64>,
        default: i64,
        bag: &mut DiagBag,
    ) -> i64 {
        let p = self.mark(key);
        match self.get(key) {
            None => default,
            Some(Value::Integer(n)) if range.contains(n) => *n,
            Some(_) => {
                self.invalid(&p, bag);
                default
            }
        }
    }

    /// 範囲つきの整数の項目（省略できる）。 省略は `None`。 型または範囲の誤りは、`None` にして警告する
    /// （引き継ぎ先の値を使うため）。
    pub fn get_opt_int(
        &self,
        key: &str,
        range: RangeInclusive<i64>,
        bag: &mut DiagBag,
    ) -> Option<i64> {
        let p = self.mark(key);
        match self.get(key) {
            None => None,
            Some(Value::Integer(n)) if range.contains(n) => Some(*n),
            Some(_) => {
                self.invalid(&p, bag);
                None
            }
        }
    }

    /// 0.1 単位の数の項目（省略できる）。 整数と小数を受け付け、10 倍して四捨五入（0 から遠い方へ）した整数を返す。
    /// `range` は、10 倍した値の範囲。 有限でない値（`nan`、`inf`）、型の誤り、丸めた後の範囲外は、`None` にして
    /// 警告する。
    pub fn get_opt_tenths(
        &self,
        key: &str,
        range: RangeInclusive<i64>,
        bag: &mut DiagBag,
    ) -> Option<i64> {
        let p = self.mark(key);
        let tenths = match self.get(key) {
            None => return None,
            Some(Value::Integer(n)) => n.checked_mul(10),
            // `as` は、範囲外を飽和させる。 範囲の確認は、丸めた後に行う。
            Some(Value::Float(f)) if f.is_finite() => Some((f * 10.0).round() as i64),
            Some(_) => None,
        };
        match tenths {
            Some(v) if range.contains(&v) => Some(v),
            _ => {
                self.invalid(&p, bag);
                None
            }
        }
    }

    /// `"auto"` または範囲つきの整数の項目。 `None` は `"auto"`（省略を含む）。 範囲外、型の誤り、`"auto"` 以外の
    /// 文字列は、`"auto"` にして警告する。
    pub fn get_auto_or_int(
        &self,
        key: &str,
        range: RangeInclusive<i64>,
        bag: &mut DiagBag,
    ) -> Option<i64> {
        let p = self.mark(key);
        match self.get(key) {
            None => None,
            Some(Value::String(s)) if s.trim().eq_ignore_ascii_case("auto") => None,
            Some(Value::Integer(n)) if range.contains(n) => Some(*n),
            Some(_) => {
                self.invalid(&p, bag);
                None
            }
        }
    }

    /// 値を呼び出し側が解釈する項目。 省略は、警告なしの `None`。 `parse` が `None` を返した値
    /// （型の誤り、範囲外、未知の形式）は、その項目だけを `None` にして、`config.invalid_value` を警告する。
    /// 整数でも文字列でもない値（真偽値、小数、配列、表）は、`RawValue::Other` として渡す。
    pub fn get_parsed<T>(
        &self,
        key: &str,
        parse: impl FnOnce(RawValue<'_>) -> Option<T>,
        bag: &mut DiagBag,
    ) -> Option<T> {
        let p = self.mark(key);
        let raw = match self.get(key) {
            None => return None,
            Some(Value::Integer(n)) => RawValue::Int(*n),
            Some(Value::String(s)) => RawValue::Str(s),
            Some(_) => RawValue::Other,
        };
        let parsed = parse(raw);
        if parsed.is_none() {
            self.invalid(&p, bag);
        }
        parsed
    }

    /// 固定の語彙の列挙値の項目。 前後の空白を除き、ASCII の大文字と小文字を区別せずに、`names` と照合する
    /// （`config-redesign/11.1`）。 省略は `None`（警告なし）。 文字列でない値と、未知の名前は、その項目だけを
    /// `None`（呼び出し側が既定値にする）にして、`config.invalid_value` を出す（`11.5`）。
    pub fn get_enum<T: Copy>(
        &self,
        key: &str,
        names: &[(&str, T)],
        bag: &mut DiagBag,
    ) -> Option<T> {
        let p = self.mark(key);
        match self.get(key) {
            None => None,
            Some(Value::String(s)) => {
                let wanted = s.trim();
                let found = names
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
                    .map(|(_, value)| *value);
                if found.is_none() {
                    self.invalid(&p, bag);
                }
                found
            }
            Some(_) => {
                self.invalid(&p, bag);
                None
            }
        }
    }

    /// 文字列の項目。 誤りは、既定値にして警告する。
    pub fn get_str(&self, key: &str, default: &str, bag: &mut DiagBag) -> String {
        self.get_opt_str(key, bag)
            .unwrap_or_else(|| default.to_string())
    }

    /// 文字列の項目（省略できる）。 型の誤りは、`None` にして警告する。
    pub fn get_opt_str(&self, key: &str, bag: &mut DiagBag) -> Option<String> {
        let p = self.mark(key);
        match self.get(key) {
            None => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => {
                self.invalid(&p, bag);
                None
            }
        }
    }

    /// パスの項目。 環境変数を展開する。 未定義の変数を含む場合は、警告して `None` を返す（呼び出し側は、その定義を無効にする。 `nfr/5.9`）。
    pub fn get_path(
        &self,
        key: &str,
        lookup: &dyn Fn(&str) -> Option<String>,
        bag: &mut DiagBag,
    ) -> Option<String> {
        let p = self.mark(key);
        match self.get(key) {
            None => None,
            Some(Value::String(s)) => match expand_env(s, lookup) {
                Ok(v) => Some(v),
                Err(ExpandError::Undefined(_)) => {
                    bag.push(Diag::new(CommonDiag::ConfigEnvUndefined, key_detail(&p)));
                    None
                }
                Err(ExpandError::TooLong) => {
                    self.invalid(&p, bag);
                    None
                }
            },
            Some(_) => {
                self.invalid(&p, bag);
                None
            }
        }
    }

    /// 文字列だけの配列の項目。 要素に文字列でないものがあれば、警告して `None` を返す。
    pub fn get_str_array(&self, key: &str, bag: &mut DiagBag) -> Option<Vec<String>> {
        let p = self.mark(key);
        match self.get(key) {
            None => None,
            Some(Value::Array(a)) => {
                let strs: Option<Vec<String>> = a
                    .iter()
                    .map(|v| {
                        if let Value::String(s) = v {
                            Some(s.clone())
                        } else {
                            None
                        }
                    })
                    .collect();
                if strs.is_none() {
                    self.invalid(&p, bag);
                }
                strs
            }
            Some(_) => {
                self.invalid(&p, bag);
                None
            }
        }
    }

    /// 項目 `key` の値を、不正として警告する（`config.invalid_value`）。 読み取りの側で見つけた誤り（空の文字列など）に使う。
    pub fn warn_invalid(&self, key: &str, bag: &mut DiagBag) {
        let p = join(&self.path, key);
        self.invalid(&p, bag);
    }

    /// 文字列、または文字列だけの配列の項目。 文字列は、要素が 1 つの配列として返す。 型の誤り（配列に文字列でないものがある場合を含む）は、
    /// 警告して `None` を返す。 キーがなければ、警告せずに `None` を返す（`contains` で区別する）。
    pub fn get_str_or_array(&self, key: &str, bag: &mut DiagBag) -> Option<Vec<String>> {
        if let Some(Value::String(s)) = self.get(key) {
            self.mark(key);
            return Some(vec![s.clone()]);
        }
        self.get_str_array(key, bag)
    }

    /// 配列の項目（要素の型が混在してよい）。 配列でなければ、警告して `None` を返す。
    pub fn get_array(&self, key: &str, bag: &mut DiagBag) -> Option<Vec<Item<'a>>> {
        let p = self.mark(key);
        match self.get(key) {
            None => None,
            Some(Value::Array(a)) => Some(
                a.iter()
                    .enumerate()
                    .map(|(i, v)| self.item(&p, i, v))
                    .collect(),
            ),
            Some(_) => {
                self.invalid(&p, bag);
                None
            }
        }
    }

    fn item(&self, p: &str, i: usize, v: &'a Value) -> Item<'a> {
        match v {
            Value::String(s) => Item::Str(s),
            Value::Integer(n) => Item::Int(*n),
            Value::Boolean(b) => Item::Bool(*b),
            Value::Table(t) => {
                let path = index_path(p, i);
                self.doc.used.borrow_mut().insert(path.clone());
                Item::Table(Section {
                    doc: self.doc,
                    table: Some(t),
                    path,
                })
            }
            _ => Item::Other,
        }
    }

    /// 入れ子の表。 なければ `None`。 表でなければ、警告して `None`。
    pub fn subsection(&self, key: &str, bag: &mut DiagBag) -> Option<Section<'a>> {
        let p = self.mark(key);
        match self.get(key) {
            None => None,
            Some(Value::Table(t)) => Some(Section {
                doc: self.doc,
                table: Some(t),
                path: p,
            }),
            Some(_) => {
                self.invalid(&p, bag);
                None
            }
        }
    }

    /// 子の表。 なければ、空の表として返す（既定値を読ませるため）。 表でない値は、誤りとして警告し、空の表にする。
    pub fn subsection_or_empty(&self, key: &str, bag: &mut DiagBag) -> Section<'a> {
        self.subsection(key, bag).unwrap_or_else(|| Section {
            doc: self.doc,
            table: None,
            path: join(&self.path, key),
        })
    }

    /// 表の配列（`[[name]]`）。 配列でない、または表でない要素があれば、その要素を飛ばして警告する。
    pub fn items(&self, key: &str, bag: &mut DiagBag) -> Vec<Section<'a>> {
        let p = self.mark(key);
        match self.get(key) {
            None => Vec::new(),
            Some(Value::Array(a)) => {
                let mut out = Vec::new();
                for (i, v) in a.iter().enumerate() {
                    if let Item::Table(s) = self.item(&p, i, v) {
                        out.push(s);
                    } else {
                        self.invalid(&index_path(&p, i), bag);
                    }
                }
                out
            }
            Some(Value::Table(t)) => {
                // `[name]` と書かれた場合は、1 要素の配列として扱わず、誤りにする。
                let _ = t;
                self.invalid(&p, bag);
                Vec::new()
            }
            Some(_) => {
                self.invalid(&p, bag);
                Vec::new()
            }
        }
    }

    /// このセクションの直下のキーの名前（`keybindings-modes` が、未知の機能名を検出するために使う）。 読んだ印は付けない。
    #[must_use]
    pub fn key_names(&self) -> Vec<String> {
        self.table
            .map_or_else(Vec::new, |t| t.keys().cloned().collect())
    }

    /// このセクションの中で、読まれなかったキーを、警告する。
    pub fn finish(&self, bag: &mut DiagBag) {
        if let Some(t) = self.table {
            let used = self.doc.used.borrow();
            let skipped = self.doc.skipped.borrow();
            walk_unknown(t, &self.path, &used, &skipped, 0, bag);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::store::StorageLayout;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn get_opt_int_is_none_when_missing_and_warns_only_on_errors() {
        let (d, _) = doc("a = 3\nb = 9\nc = \"x\"\n");
        let mut bag = DiagBag::new();
        let s = d.root();
        assert_eq!(s.get_opt_int("a", 0..=8, &mut bag), Some(3));
        assert_eq!(s.get_opt_int("z", 0..=8, &mut bag), None);
        assert!(bag.all().is_empty());
        assert_eq!(s.get_opt_int("b", 0..=8, &mut bag), None);
        assert_eq!(s.get_opt_int("c", 0..=8, &mut bag), None);
        assert_eq!(bag.all().len(), 2);
    }

    /// window-placement/1.2: 呼び出し側の解釈で読む。 省略は警告なし。 解釈できない値は、その項目だけ `None` にして警告する。
    #[test]
    fn window_placement_1_2_get_parsed_passes_raw_values_and_warns_on_rejection() {
        let (d, _) = doc("i = 5\ns = \"abc\"\nb = true\nf = 1.5\na = [1]\nbad = 9\n");
        let mut bag = DiagBag::new();
        let s = d.root();
        let describe = |raw: RawValue<'_>| match raw {
            RawValue::Int(n) => Some(format!("int {n}")),
            RawValue::Str(t) => Some(format!("str {t}")),
            RawValue::Other => Some("other".to_string()),
        };
        assert_eq!(
            s.get_parsed("i", describe, &mut bag).as_deref(),
            Some("int 5")
        );
        assert_eq!(
            s.get_parsed("s", describe, &mut bag).as_deref(),
            Some("str abc")
        );
        for key in ["b", "f", "a"] {
            assert_eq!(
                s.get_parsed(key, describe, &mut bag).as_deref(),
                Some("other"),
                "{key}"
            );
        }
        assert_eq!(s.get_parsed("missing", |_| Some(0), &mut bag), None);
        assert!(bag.all().is_empty(), "{:?}", bag.all());
        assert_eq!(s.get_parsed("bad", |_| None::<u8>, &mut bag), None);
        assert_eq!(bag.all().len(), 1);
        assert_eq!(bag.all()[0].id, "config.invalid_value");
    }

    /// window-placement/1.3: 解釈の失敗の警告は、その項目の 1 件だけで、読んだキーは、未知のキーの警告に出ない。
    #[test]
    fn window_placement_1_3_get_parsed_marks_the_key_as_used() {
        let (d, _) = doc("x = 1\ny = \"q\"\n");
        let mut bag = DiagBag::new();
        let s = d.root();
        assert_eq!(s.get_parsed("x", |_| Some(1), &mut bag), Some(1));
        assert_eq!(s.get_parsed("y", |_| None::<u8>, &mut bag), None);
        let before = bag.all().len();
        d.report_unknown(&mut bag);
        assert_eq!(bag.all().len(), before, "x and y are known keys");
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Mode {
        Off,
        On,
    }

    const MODES: &[(&str, Mode)] = &[("off", Mode::Off), ("on", Mode::On)];

    /// config-redesign/11.1: 列挙値は、前後の空白を除き、ASCII の大文字と小文字を区別せずに読む。
    #[test]
    fn config_redesign_11_1_get_enum_trims_and_ignores_ascii_case() {
        let (d, _) = doc("a = \"on\"\nb = \"  ON \"\nc = \"\\tOff\\n\"\n");
        let mut bag = DiagBag::new();
        let s = d.root();
        assert_eq!(s.get_enum("a", MODES, &mut bag), Some(Mode::On));
        assert_eq!(s.get_enum("b", MODES, &mut bag), Some(Mode::On));
        assert_eq!(s.get_enum("c", MODES, &mut bag), Some(Mode::Off));
        assert!(bag.all().is_empty(), "{:?}", bag.all());
    }

    /// config-redesign/11.5: 省略は警告なしの `None`。 未知の値と型の誤りは、その項目だけ `None` にして警告する。
    #[test]
    fn config_redesign_11_5_get_enum_warns_only_on_unknown_values_and_type_errors() {
        let (d, _) = doc("unknown = \"maybe\"\ntyped = 1\nempty = \"\"\nfull = \"ＯＮ\"\n");
        let mut bag = DiagBag::new();
        let s = d.root();
        assert_eq!(s.get_enum("missing", MODES, &mut bag), None);
        assert!(bag.all().is_empty());
        for key in ["unknown", "typed", "empty", "full"] {
            assert_eq!(s.get_enum(key, MODES, &mut bag), None, "{key}");
        }
        assert_eq!(bag.all().len(), 4, "one warning per bad item");
        assert!(bag.all().iter().all(|d| d.id == "config.invalid_value"));
    }

    /// config-redesign/11.1: 「auto」も、前後の空白と大文字小文字を区別しない。 整数と範囲の規則は、変わらない。
    #[test]
    fn config_redesign_11_1_auto_is_trimmed_and_case_insensitive() {
        let (d, _) = doc("a = \"auto\"\nb = \" AUTO \"\nc = \"automatic\"\nd = 20\ne = 99\n");
        let mut bag = DiagBag::new();
        let s = d.root();
        assert_eq!(s.get_auto_or_int("a", 12..=64, &mut bag), None);
        assert_eq!(s.get_auto_or_int("b", 12..=64, &mut bag), None);
        assert!(bag.all().is_empty());
        assert_eq!(s.get_auto_or_int("c", 12..=64, &mut bag), None);
        assert_eq!(s.get_auto_or_int("d", 12..=64, &mut bag), Some(20));
        assert_eq!(s.get_auto_or_int("e", 12..=64, &mut bag), None);
        assert_eq!(
            bag.all().len(),
            2,
            "an unknown word and an out-of-range number"
        );
    }

    #[test]
    fn get_opt_bool_is_none_when_missing_and_warns_only_on_type_errors() {
        let (d, _) = doc("t = true\nf = false\nbad = 1\n");
        let mut bag = DiagBag::new();
        let s = d.root();
        assert_eq!(s.get_opt_bool("t", &mut bag), Some(true));
        assert_eq!(s.get_opt_bool("f", &mut bag), Some(false));
        assert_eq!(s.get_opt_bool("z", &mut bag), None);
        assert!(bag.all().is_empty());
        assert_eq!(s.get_opt_bool("bad", &mut bag), None);
        assert_eq!(bag.all().len(), 1);
    }

    #[test]
    fn get_opt_tenths_rounds_then_checks_the_range_and_rejects_non_finite_values() {
        let (d, _) = doc(
            "i = 10\nf = 10.5\nlow = 5.94\nlow_ok = 5.96\nhigh_ok = 72.04\nhigh = 72.06\nneg = -10.0\n\
             n = nan\np = inf\nm = -inf\ns = \"10\"\nbig = 1e300\n",
        );
        let s = d.root();
        let mut ok = DiagBag::new();
        let r = 60..=720;
        assert_eq!(s.get_opt_tenths("i", r.clone(), &mut ok), Some(100));
        assert_eq!(s.get_opt_tenths("f", r.clone(), &mut ok), Some(105));
        assert_eq!(s.get_opt_tenths("low_ok", r.clone(), &mut ok), Some(60));
        assert_eq!(s.get_opt_tenths("high_ok", r.clone(), &mut ok), Some(720));
        assert_eq!(s.get_opt_tenths("missing", r.clone(), &mut ok), None);
        assert!(ok.all().is_empty());
        // 0 を含む範囲でも、`nan` を 0 として受け付けない（有限でない値は、丸める前に拒む）。
        for key in ["n", "p", "m"] {
            let mut bag = DiagBag::new();
            assert_eq!(s.get_opt_tenths(key, -10..=10, &mut bag), None, "{key}");
            assert_eq!(bag.all().len(), 1, "{key}");
        }
        for key in ["low", "high", "neg", "n", "p", "m", "s", "big"] {
            let mut bag = DiagBag::new();
            assert_eq!(s.get_opt_tenths(key, r.clone(), &mut bag), None, "{key}");
            assert_eq!(bag.all().len(), 1, "{key}");
        }
    }

    fn doc(text: &str) -> (ConfigDoc, DiagBag) {
        let mut bag = DiagBag::new();
        match parse(text.as_bytes(), &mut bag) {
            ConfigLoad::Loaded(d) => (d, bag),
            ConfigLoad::Defaulted(e) => panic!("parse failed: {e:?}"),
        }
    }

    fn ids(bag: &DiagBag) -> Vec<&'static str> {
        bag.all().iter().map(|d| d.id).collect()
    }

    #[test]
    fn nfr_5_1_parses_utf8_toml_including_bom_and_japanese() {
        let (d, mut bag) = doc("\u{FEFF}name = \"日本語\"\n[ui]\nrows = 12\n");
        assert_eq!(d.root().get_str("name", "", &mut bag), "日本語");
        let ui = d.section("ui", &mut bag);
        assert_eq!(ui.get_int("rows", 1..=30, 10, &mut bag), 12);
        assert!(bag.all().is_empty());
    }

    #[test]
    fn nfr_5_5_contains_tells_missing_from_wrong_type() {
        let (d, mut bag) = doc("a = 1\n");
        let r = d.root();
        assert!(r.contains("a"));
        assert!(!r.contains("b"));
        assert_eq!(r.get_opt_str("a", &mut bag), None);
        assert_eq!(bag.all().len(), 1);
    }

    #[test]
    fn nfr_5_2_empty_file_loads_and_gives_defaults() {
        let (d, mut bag) = doc("");
        assert_eq!(
            d.section("ui", &mut bag)
                .get_int("rows", 1..=30, 10, &mut bag),
            10
        );
        d.report_unknown(&mut bag);
        assert!(bag.all().is_empty());
    }

    #[test]
    fn nfr_5_4_syntax_error_reports_the_line() {
        let mut bag = DiagBag::new();
        let r = parse(b"a = 1\nb = 2\nc = = 3\n", &mut bag);
        assert!(
            matches!(r, ConfigLoad::Defaulted(ConfigError::Syntax { line: 3 })),
            "{r:?}"
        );
        assert_eq!(ids(&bag), vec!["config.syntax"]);
        assert_eq!(
            bag.all().first().map(|d| d.detail.clone()),
            Some(Detail::Line(3))
        );
    }

    #[test]
    fn nfr_5_1_not_utf8_is_rejected() {
        let mut bag = DiagBag::new();
        let r = parse(&[0x61, 0x3D, 0xFF, 0xFE], &mut bag);
        assert!(matches!(r, ConfigLoad::Defaulted(ConfigError::NotUtf8)));
        assert_eq!(ids(&bag), vec!["config.not_utf8"]);
    }

    #[test]
    fn nfr_5_5_unknown_keys_are_reported_with_their_path() {
        let (d, mut bag) =
            doc("top = 1\n[ui]\nrows = 5\nbogus = 1\n[ui.sub]\nx = 1\n[other]\ny = 2\n");
        let ui = d.section("ui", &mut bag);
        let _ = ui.get_int("rows", 1..=30, 10, &mut bag);
        d.report_unknown(&mut bag);
        let paths: Vec<String> = bag
            .all()
            .iter()
            .filter_map(|x| {
                if let Detail::Key { key, .. } = &x.detail {
                    Some(key.as_str().to_string())
                } else {
                    None
                }
            })
            .collect();
        for want in ["top", "ui.bogus", "ui.sub", "other"] {
            assert!(paths.iter().any(|p| p == want), "{want} in {paths:?}");
        }
        assert!(!paths.iter().any(|p| p == "ui.rows"));
    }

    /// 名前に `.` を含む最上位のキーと、表の中のキーを、区別する（読んだ印が衝突しない）。
    #[test]
    fn nfr_5_5_a_dotted_key_does_not_hide_an_unknown_key_with_the_same_joined_path() {
        let (d, mut bag) = doc("\"a.b\" = 1\n[a]\nb = 2\n");
        let a = d.section("a", &mut bag);
        assert_eq!(a.get_int("b", 0..=9, 0, &mut bag), 2);
        d.report_unknown(&mut bag);
        let paths: Vec<String> = bag.all().iter().map(|x| x.render()).collect();
        assert_eq!(paths.len(), 1, "{paths:?}");
        assert!(paths.iter().any(|p| p.contains("a.b")), "{paths:?}");
    }

    #[test]
    fn nfr_5_5_section_finish_reports_only_its_scope() {
        let (d, mut bag) = doc("[a]\nx = 1\n[b]\ny = 2\n");
        let a = d.section("a", &mut bag);
        a.finish(&mut bag);
        assert_eq!(bag.all().len(), 1);
    }

    #[test]
    fn nfr_5_6_type_and_range_errors_fall_back_to_the_default_for_that_item_only() {
        let (d, mut bag) = doc("rows = \"ten\"\nbig = 99\nflag = 1\nname = 5\nok = 7\n");
        let r = d.root();
        assert_eq!(r.get_int("rows", 1..=30, 10, &mut bag), 10);
        assert_eq!(r.get_int("big", 1..=30, 10, &mut bag), 10);
        assert!(r.get_bool("flag", true, &mut bag));
        assert_eq!(r.get_str("name", "dflt", &mut bag), "dflt");
        assert_eq!(r.get_int("ok", 1..=30, 10, &mut bag), 7);
        assert_eq!(ids(&bag), vec!["config.invalid_value"; 4]);
    }

    #[test]
    fn nfr_5_6_huge_and_negative_integers_do_not_panic() {
        let (d, mut bag) = doc("a = 9223372036854775807\nb = -9223372036854775808\n");
        let r = d.root();
        assert_eq!(r.get_int("a", 0..=100, 5, &mut bag), 5);
        assert_eq!(r.get_int("b", 0..=100, 5, &mut bag), 5);
    }

    #[test]
    fn nfr_5_8_nfr_5_9_paths_expand_env_and_undefined_is_reported() {
        let (d, mut bag) = doc("a = '%HOME%\\x'\nb = '%NOPE%\\x'\n");
        let lookup = |n: &str| (n == "HOME").then(|| r"C:\h".to_string());
        assert_eq!(
            d.root().get_path("a", &lookup, &mut bag).as_deref(),
            Some(r"C:\h\x")
        );
        assert_eq!(d.root().get_path("b", &lookup, &mut bag), None);
        assert_eq!(ids(&bag), vec!["config.env_undefined"]);
    }

    #[test]
    fn actions_6_9_a_string_or_an_array_of_strings_is_read_as_a_list() {
        let (d, mut bag) =
            doc("one = \"a\"\nmany = [\"a\", \"b\"]\nnone = []\nbad = [\"a\", 1]\nnum = 3\n");
        let r = d.root();
        let s = |v: &[&str]| Some(v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>());
        assert_eq!(r.get_str_or_array("one", &mut bag), s(&["a"]));
        assert_eq!(r.get_str_or_array("many", &mut bag), s(&["a", "b"]));
        assert_eq!(r.get_str_or_array("none", &mut bag), s(&[]));
        assert!(bag.all().is_empty(), "no warning for the valid forms");
        // キーがなければ、警告せずに `None`。
        assert_eq!(r.get_str_or_array("absent", &mut bag), None);
        assert!(bag.all().is_empty());
        // 型の誤りは、警告して `None`。
        assert_eq!(r.get_str_or_array("bad", &mut bag), None);
        assert_eq!(r.get_str_or_array("num", &mut bag), None);
        assert_eq!(
            ids(&bag),
            vec!["config.invalid_value", "config.invalid_value"]
        );
    }

    #[test]
    fn nfr_5_6_arrays_and_tables_of_arrays_are_read() {
        let (d, mut bag) = doc(
            "list = [\"a\", \"b\"]\nbad = [\"a\", 1]\nmix = [\"x\", 2, true, { k = 1 }, 1.5]\n[[index]]\nname = \"one\"\n[[index]]\nname = \"two\"\n",
        );
        let r = d.root();
        assert_eq!(
            r.get_str_array("list", &mut bag),
            Some(vec!["a".to_string(), "b".to_string()])
        );
        assert_eq!(r.get_str_array("bad", &mut bag), None);
        let mix = r.get_array("mix", &mut bag).unwrap();
        assert!(matches!(
            mix.as_slice(),
            [
                Item::Str("x"),
                Item::Int(2),
                Item::Bool(true),
                Item::Table(_),
                Item::Other
            ]
        ));
        let names: Vec<String> = r
            .items("index", &mut bag)
            .iter()
            .map(|s| s.get_str("name", "", &mut bag))
            .collect();
        assert_eq!(names, vec!["one", "two"]);
        d.report_unknown(&mut bag);
        // `mix` の中の表の `k` は、読まれていないため、未知のキーになる。
        assert_eq!(
            ids(&bag),
            vec!["config.invalid_value", "config.unknown_key"]
        );
    }

    #[test]
    fn nfr_5_6_items_rejects_non_array_and_non_table_elements() {
        let (d, mut bag) = doc("a = 1\nb = [1, 2]\n[c]\nk = 1\n");
        assert!(d.root().items("a", &mut bag).is_empty());
        assert!(d.root().items("b", &mut bag).is_empty());
        assert!(d.root().items("c", &mut bag).is_empty());
        assert_eq!(bag.all().len(), 4);
    }

    #[test]
    fn nfr_7_2_deeply_nested_input_does_not_crash() {
        for text in [
            format!("a = {}1{}", "[".repeat(100_000), "]".repeat(100_000)),
            format!("a = {}", "{ b = ".repeat(50_000)),
            "[".repeat(1_000_000),
        ] {
            let mut bag = DiagBag::new();
            match parse(text.as_bytes(), &mut bag) {
                ConfigLoad::Loaded(d) => {
                    d.report_unknown(&mut bag);
                }
                ConfigLoad::Defaulted(_) => {}
            }
        }
    }

    fn unknown_keys(
        text: &str,
        read: impl FnOnce(&ConfigDoc, &mut DiagBag),
    ) -> (Vec<String>, Vec<String>) {
        let (d, mut bag) = doc(text);
        read(&d, &mut bag);
        d.report_unknown(&mut bag);
        let pick = |id: &str| {
            bag.all()
                .iter()
                .filter(|x| x.id == id)
                .map(Diag::render)
                .collect::<Vec<_>>()
        };
        (pick("config.invalid_value"), pick("config.unknown_key"))
    }

    /// 型を誤った表の中身は、未知のキーとして連鎖して報告しない（CFG-07）。
    #[test]
    fn cfg_07_a_table_written_where_an_array_of_tables_is_expected_reports_only_the_type_error() {
        let (invalid, unknown) = unknown_keys("[external]\nname = \"Ed\"\n", |d, bag| {
            let _ = d.root().items("external", bag);
        });
        assert_eq!(invalid.len(), 1, "{invalid:?}");
        assert!(unknown.is_empty(), "{unknown:?}");
    }

    #[test]
    fn cfg_07_a_table_written_where_a_scalar_is_expected_reports_only_the_type_error() {
        let (invalid, unknown) = unknown_keys("ui = { a = 1 }\n", |d, bag| {
            assert!(!d.root().get_bool("ui", false, bag));
        });
        assert_eq!(invalid.len(), 1);
        assert!(unknown.is_empty(), "{unknown:?}");
    }

    /// 読み飛ばした要素は、その中身を、未知のキーとして報告しない。 読み飛ばしていない要素は、報告する。
    #[test]
    fn cfg_07_a_skipped_item_hides_its_keys_and_a_neighbour_still_reports_them() {
        let (_, unknown) = unknown_keys("[[a]]\nx = 1\n[[a]]\ny = 2\n", |d, bag| {
            let items = d.root().items("a", bag);
            items[0].skip_all();
        });
        assert_eq!(unknown, vec!["Unknown setting ignored. [key: a[1].y]"]);
    }

    /// 制御文字を含むキー名と、配列の添字に似たキー名は、読んだキーと衝突せず、未知のキーになる（CFG-07）。
    #[test]
    fn cfg_07_keys_that_look_like_the_internal_path_syntax_are_reported_as_unknown() {
        let (_, unknown) = unknown_keys(
            "[ui]\nrows = 1\n\"ui\\u001frows\" = 99\n[\"index[0]\"]\nname = \"Ghost\"\n[[index]]\nname = \"A\"\n",
            |d, bag| {
                let ui = d.root().subsection("ui", bag).unwrap();
                let _ = ui.get_int("rows", 0..=9, 0, bag);
                for sec in d.root().items("index", bag) {
                    let _ = sec.get_opt_str("name", bag);
                }
            },
        );
        assert_eq!(unknown.len(), 2, "{unknown:?}");
        assert!(
            unknown.iter().any(|u| u.contains("index[0]")),
            "{unknown:?}"
        );
    }

    /// 深さの上限に達したキーは、読んだ印があっても、未知のキーとして報告し、それより下を見ない（表の中と、表の配列の中）。
    /// 上限の 1 つ手前から始めて、2 段の入れ子で確かめる。
    #[test]
    fn nfr_7_2_keys_at_the_walk_depth_limit_are_reported_even_if_read() {
        let t: Table = toml::from_str("a = { b = 1 }\nx = [{ y = 1 }]\n").unwrap();
        let used: HashSet<String> = ["a", "x"]
            .into_iter()
            .map(String::from)
            .chain([join("a", "b"), join(&index_path("x", 0), "y")])
            .collect();
        let mut bag = DiagBag::new();
        walk_unknown(&t, "", &used, &HashSet::new(), WALK_DEPTH_MAX - 1, &mut bag);
        // `toml::Table` は、キーの辞書順に並ぶ。
        let keys: Vec<Detail> = bag.all().iter().map(|d| d.detail.clone()).collect();
        assert_eq!(
            keys,
            vec![
                key_detail(&join("a", "b")),
                key_detail(&join(&index_path("x", 0), "y"))
            ]
        );
    }

    fn storage_with(tag: &str, content: Option<&[u8]>) -> (Storage, PathBuf) {
        let root = std::env::temp_dir().join(format!("furler-cfg-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mut s = Storage::new(StorageLayout {
            config_dir: root.join("c"),
            local_dir: root.join("l"),
        });
        s.ensure_dirs(&mut DiagBag::new());
        if let Some(c) = content {
            fs::write(root.join("c").join(CONFIG_FILE), c).unwrap();
        }
        (s, root)
    }

    #[test]
    fn nfr_5_2_missing_file_is_defaulted_without_warning() {
        let (s, root) = storage_with("missing", None);
        let mut bag = DiagBag::new();
        assert!(matches!(
            load(&s, &mut bag),
            ConfigLoad::Defaulted(ConfigError::Missing)
        ));
        assert!(bag.all().is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn nfr_5_7_exactly_one_mib_is_read_and_one_byte_more_is_not() {
        let limit = usize::try_from(CONFIG_MAX_BYTES).unwrap();
        let mut ok = b"a = 1\n#".to_vec();
        ok.resize(limit, b'x');
        let (s, root) = storage_with("limit_ok", Some(&ok));
        let mut bag = DiagBag::new();
        assert!(matches!(load(&s, &mut bag), ConfigLoad::Loaded(_)));
        let _ = fs::remove_dir_all(root);

        ok.push(b'x');
        let (s, root) = storage_with("limit_over", Some(&ok));
        let mut bag = DiagBag::new();
        assert!(matches!(
            load(&s, &mut bag),
            ConfigLoad::Defaulted(ConfigError::TooLarge { bytes }) if bytes == CONFIG_MAX_BYTES + 1
        ));
        assert_eq!(ids(&bag), vec!["config.too_large"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn nfr_5_2_unreadable_config_path_is_defaulted_with_warning() {
        let (s, root) = storage_with("unreadable", None);
        fs::create_dir(root.join("c").join(CONFIG_FILE)).unwrap();
        let mut bag = DiagBag::new();
        assert!(matches!(
            load(&s, &mut bag),
            ConfigLoad::Defaulted(ConfigError::Unreadable { .. })
        ));
        assert_eq!(ids(&bag), vec!["config.unreadable"]);
        let _ = fs::remove_dir_all(root);
    }
}
