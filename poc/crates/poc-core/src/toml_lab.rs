//! 設定ファイルの解析方式の比較（PoC-05）。`toml`、`basic-toml`、自作の 3 通り。

use serde::Deserialize;
use std::collections::BTreeMap;

/// 設定の内容（PoC 用の簡略版）。
#[derive(Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Config {
    pub modes: Vec<String>,
    pub regex_and: bool,
    pub rows: u32,
    pub index: Vec<IndexDef>,
    pub keys: BTreeMap<String, Vec<String>>,
}

/// インデックスの定義。
#[derive(Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct IndexDef {
    pub name: String,
    pub directories: Vec<String>,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub match_target: String,
}

const TOP_KEYS: &[&str] = &["modes", "regex_and", "rows", "index", "keys"];
const INDEX_KEYS: &[&str] = &["name", "directories", "include", "exclude", "match_target"];

/// 解析の結果。
pub struct Outcome {
    pub config: Option<Config>,
    /// エラーの文（位置を含むか）。
    pub error: Option<String>,
    /// 未知のキー。検出できない方式では None。
    pub unknown_keys: Option<Vec<String>>,
}

fn as_text(bytes: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(bytes).map_err(|e| format!("UTF-8 でない（位置 {}）", e.valid_up_to()))
}

/// `toml` クレートで解析する。
pub fn parse_toml_crate(bytes: &[u8]) -> Outcome {
    let text = match as_text(bytes) {
        Ok(t) => t,
        Err(e) => return Outcome { config: None, error: Some(e), unknown_keys: None },
    };
    let unknown = toml::from_str::<toml::Table>(text).ok().map(|t| {
        let mut out = Vec::new();
        for (k, v) in &t {
            if !TOP_KEYS.contains(&k.as_str()) {
                out.push(k.clone());
            }
            if k == "index" {
                if let Some(arr) = v.as_array() {
                    for item in arr.iter().filter_map(|i| i.as_table()) {
                        out.extend(item.keys().filter(|k| !INDEX_KEYS.contains(&k.as_str())).map(|k| format!("index.{k}")));
                    }
                }
            }
        }
        out
    });
    match toml::from_str::<Config>(text) {
        Ok(c) => Outcome { config: Some(c), error: None, unknown_keys: unknown },
        Err(e) => Outcome { config: None, error: Some(e.to_string().replace('\n', " ")), unknown_keys: unknown },
    }
}

/// `basic-toml` クレートで解析する。
pub fn parse_basic_toml(bytes: &[u8]) -> Outcome {
    let text = match as_text(bytes) {
        Ok(t) => t,
        Err(e) => return Outcome { config: None, error: Some(e), unknown_keys: None },
    };
    match basic_toml::from_str::<Config>(text) {
        Ok(c) => Outcome { config: Some(c), error: None, unknown_keys: None },
        Err(e) => Outcome { config: None, error: Some(e.to_string().replace('\n', " ")), unknown_keys: None },
    }
}

#[derive(Debug, Clone)]
enum Val {
    Str(String),
    Bool(bool),
    Int(i64),
    List(Vec<Val>),
}

/// 自作の部分集合の解析器で解析する。表、表の配列、文字列、真偽値、整数、1 行の配列のみ。
pub fn parse_hand(bytes: &[u8]) -> Outcome {
    let text = match as_text(bytes) {
        Ok(t) => t.strip_prefix('\u{FEFF}').unwrap_or(t),
        Err(e) => return Outcome { config: None, error: Some(e), unknown_keys: None },
    };
    if text.len() > (1 << 20) {
        return Outcome { config: None, error: Some("ファイルが上限 1 MiB を超える".to_string()), unknown_keys: None };
    }
    let mut config = Config::default();
    let mut unknown: Vec<String> = Vec::new();
    // 現在の節: "" (最上位)、"keys"、"index" (表の配列の末尾)。
    let mut section = String::new();
    let mut seen: Vec<String> = Vec::new();
    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let fail = |msg: &str| Outcome {
            config: None,
            error: Some(format!("{line_no} 行目: {msg}")),
            unknown_keys: None,
        };
        let line = strip_comment(raw_line).trim().to_string();
        if line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix("[[").and_then(|l| l.strip_suffix("]]")) {
            section = name.trim().to_string();
            seen.clear();
            if section == "index" {
                config.index.push(IndexDef::default());
            } else {
                unknown.push(format!("[[{section}]]"));
            }
            continue;
        }
        if let Some(name) = line.strip_prefix('[') {
            let Some(name) = name.strip_suffix(']') else { return fail("表の見出しが閉じていない") };
            section = name.trim().to_string();
            seen.clear();
            if section != "keys" {
                unknown.push(format!("[{section}]"));
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { return fail("`=` がない") };
        let key = key.trim().to_string();
        if key.is_empty() {
            return fail("キーが空");
        }
        let scoped = format!("{section}.{key}");
        if seen.contains(&scoped) {
            return fail("キーが重複している");
        }
        seen.push(scoped);
        let value = match parse_value(value.trim()) {
            Ok(v) => v,
            Err(m) => return fail(&m),
        };
        if let Err(m) = assign(&mut config, &mut unknown, &section, &key, value) {
            return fail(&m);
        }
    }
    Outcome { config: Some(config), error: None, unknown_keys: Some(unknown) }
}

fn assign(config: &mut Config, unknown: &mut Vec<String>, section: &str, key: &str, value: Val) -> Result<(), String> {
    let strings = |v: Val| -> Result<Vec<String>, String> {
        match v {
            Val::List(items) => items
                .into_iter()
                .map(|i| match i {
                    Val::Str(s) => Ok(s),
                    _ => Err("配列の要素が文字列でない".to_string()),
                })
                .collect(),
            _ => Err("配列が必要".to_string()),
        }
    };
    match (section, key) {
        ("", "modes") => config.modes = strings(value)?,
        ("", "regex_and") => match value {
            Val::Bool(b) => config.regex_and = b,
            _ => return Err("真偽値が必要".to_string()),
        },
        ("", "rows") => match value {
            Val::Int(n) if (0..=u32::MAX as i64).contains(&n) => config.rows = n as u32,
            _ => return Err("0 以上の整数が必要".to_string()),
        },
        ("keys", k) => {
            config.keys.insert(k.to_string(), strings(value)?);
        }
        ("index", k) => {
            let entry = config.index.last_mut().ok_or("表の配列がない")?;
            match (k, value) {
                ("name", Val::Str(s)) => entry.name = s,
                ("match_target", Val::Str(s)) => entry.match_target = s,
                ("directories", v) => entry.directories = strings(v)?,
                ("include", v) => entry.include = strings(v)?,
                ("exclude", v) => entry.exclude = strings(v)?,
                (k, _) if INDEX_KEYS.contains(&k) => return Err("型が合わない".to_string()),
                (k, _) => unknown.push(format!("index.{k}")),
            }
        }
        ("", k) => unknown.push(k.to_string()),
        (s, k) => unknown.push(format!("{s}.{k}")),
    }
    Ok(())
}

fn strip_comment(line: &str) -> &str {
    let mut in_string = false;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        match c {
            '\\' if in_string => escaped = !escaped,
            '"' if !escaped => in_string = !in_string,
            '#' if !in_string => return &line[..i],
            _ => escaped = false,
        }
        if c != '\\' {
            escaped = false;
        }
    }
    line
}

fn parse_value(text: &str) -> Result<Val, String> {
    if let Some(inner) = text.strip_prefix('[') {
        let inner = inner.strip_suffix(']').ok_or("配列が閉じていない")?;
        let mut items = Vec::new();
        let mut rest = inner.trim();
        while !rest.is_empty() {
            let (item, tail) = take_item(rest)?;
            items.push(item);
            rest = tail.trim_start();
            if let Some(t) = rest.strip_prefix(',') {
                rest = t.trim_start();
            } else if !rest.is_empty() {
                return Err("配列の要素の区切りが不正".to_string());
            }
        }
        return Ok(Val::List(items));
    }
    let (v, tail) = take_item(text)?;
    if !tail.trim().is_empty() {
        return Err("値の後ろに余りがある".to_string());
    }
    Ok(v)
}

fn take_item(text: &str) -> Result<(Val, &str), String> {
    let text = text.trim_start();
    if let Some(body) = text.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = body.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => return Ok((Val::Str(out), &body[i + 1..])),
                '\\' => match chars.next().map(|(_, e)| e) {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('\\') => out.push('\\'),
                    Some('"') => out.push('"'),
                    _ => return Err("文字列のエスケープが不正".to_string()),
                },
                c => out.push(c),
            }
        }
        return Err("文字列が閉じていない".to_string());
    }
    let end = text.find([',', ']']).unwrap_or(text.len());
    let (word, tail) = text.split_at(end);
    match word.trim() {
        "true" => Ok((Val::Bool(true), tail)),
        "false" => Ok((Val::Bool(false), tail)),
        w => w.parse::<i64>().map(|n| (Val::Int(n), tail)).map_err(|_| format!("値を解釈できない: {w}")),
    }
}

/// 設定の事例。
pub struct ConfigCase {
    pub id: &'static str,
    pub desc: &'static str,
    pub bytes: Vec<u8>,
    /// 解析に成功すべきか。
    pub should_parse: bool,
}

/// 設定の事例の一覧。
pub fn config_cases() -> Vec<ConfigCase> {
    let good = "# 設定\nmodes = [\"partial\", \"wildcard\", \"regex\"]\nregex_and = false\nrows = 10\n\n[[index]]\nname = \"programs\"\ndirectories = [\"%APPDATA%\\\\Microsoft\"]\ninclude = [\"*.lnk\"]\nexclude = [\"node_modules\"]\nmatch_target = \"name\"\n\n[keys]\nexecute = [\"Enter\"]\nclose = [\"Esc\", \"Ctrl+G\"]\n";
    let mk = |id, desc, text: &str, should_parse| ConfigCase { id, desc, bytes: text.as_bytes().to_vec(), should_parse };
    let mut v = vec![
        mk("C01", "正常", good, true),
        mk("C02", "空のファイル", "", true),
        mk("C03", "コメントのみ", "# comment\n", true),
        mk("C04", "`=` がない", "rows 10\n", false),
        mk("C05", "文字列が閉じていない", "modes = [\"a]\n", false),
        mk("C06", "配列が閉じていない", "modes = [\"a\"\n", false),
        mk("C07", "表の見出しが閉じていない", "[keys\nexecute = [\"Enter\"]\n", false),
        mk("C08", "キーの重複", "rows = 1\nrows = 2\n", false),
        mk("C09", "型の誤り（rows が文字列）", "rows = \"ten\"\n", false),
        mk("C10", "未知のキー", "rows = 10\nunknown_key = 1\n", true),
        mk("C11", "未知のキー（index 内）", "[[index]]\nname = \"a\"\nbogus = 1\n", true),
        mk("C12", "負の整数", "rows = -1\n", false),
        mk("C13", "真偽値の誤り", "regex_and = yes\n", false),
        mk("C14", "CRLF", &good.replace('\n', "\r\n"), true),
        mk("C15", "BOM つき", &format!("\u{FEFF}{good}"), true),
        mk("C16", "文字列のエスケープの誤り", "modes = [\"\\q\"]\n", false),
        mk("C17", "日本語の値", "[[index]]\nname = \"業務\"\ninclude = [\"報告書*\"]\n", true),
        mk("C18", "インライン テーブル", "keys = { execute = [\"Enter\"] }\n", true),
        mk("C19", "複数行の配列", "modes = [\n  \"partial\",\n  \"regex\",\n]\n", true),
    ];
    let mut utf16 = vec![0xFF, 0xFE];
    utf16.extend(good.encode_utf16().flat_map(u16::to_le_bytes));
    v.push(ConfigCase { id: "C20", desc: "UTF-16 のファイル", bytes: utf16, should_parse: false });
    let mut huge = String::from("modes = [");
    huge.push_str(&"\"x\",".repeat(400_000));
    huge.push_str("]\n");
    v.push(ConfigCase { id: "C21", desc: "巨大（約 1.6 MB）", bytes: huge.into_bytes(), should_parse: false });
    let deep = format!("a = {}{}\n", "[".repeat(100_000), "]".repeat(100_000));
    v.push(ConfigCase { id: "C22", desc: "深い入れ子の配列（10 万段）", bytes: deep.into_bytes(), should_parse: false });
    v
}
