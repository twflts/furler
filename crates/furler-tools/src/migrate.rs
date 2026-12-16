//! 旧い版（0.1.x）の設定の、新しい構文への変換（`config-redesign` の要件 3）。
//!
//! 旧設定を、`toml` の値として読み、新しい配置の木に組み替えて、自前の書き出し（[`emit`]）で文字列にする。
//! 書き出しは、`toml` の表示の機能（`display`）に依存しない。 旧設定の読み取りと、設定ファイルへの書き込みは、
//! 呼び出し側が行う（この関数は、文字列から文字列を作るだけである）。
//!
//! 変換できない設定、利用者の確認が要る設定には、その箇所に `# TODO:` のコメントを付ける。 変換の規則は、
//! 設計書の「設定の対応表」である。

use furler_core::common::limits::CONFIG_MAX_BYTES;
use furler_core::keys::chord::parse_chord;
use furler_core::ui::wincolor::parse_color_value;
use toml::{Table, Value};

/// 変換の結果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Converted {
    /// 新しい構文の設定（`# TODO:` のコメントを含む）。
    pub text: String,
    /// `# TODO:` の本文（出力にも書く）。
    pub todos: Vec<String>,
}

/// 変換できない理由。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConvertError {
    /// 構文の誤り（行番号つき。 分からないときは 0）。
    Syntax {
        /// 誤りの行（1 から）。
        line: u32,
    },
    /// 大きさが上限（1 MiB）を超える。
    TooLarge,
}

/// 変換の注釈の位置。 `at` は、注釈を付ける表（`[a.b]`、配列の表は `[[a.b]]`）またはキー（`a.b.c`）のパス。
/// 空のパスは、先頭に置く。
#[derive(Clone, Debug)]
struct Todo {
    at: String,
    text: String,
}

/// 変換の作業状態。
struct Ctx {
    todos: Vec<Todo>,
}

impl Ctx {
    fn todo(&mut self, at: &str, text: impl Into<String>) {
        self.todos.push(Todo {
            at: at.to_string(),
            text: text.into(),
        });
    }
}

/// 旧設定の文字列を、新しい構文の設定にする。
///
/// # Errors
/// 大きさが 1 MiB を超える（[`ConvertError::TooLarge`]）、構文の誤り（[`ConvertError::Syntax`]）。
pub fn convert(old_text: &str) -> Result<Converted, ConvertError> {
    convert_limited(old_text, CONFIG_MAX_BYTES)
}

/// [`convert`] の、大きさの上限を指定できる版（試験が、小さい値で上限の境界を確かめるため）。
fn convert_limited(old_text: &str, max_bytes: u64) -> Result<Converted, ConvertError> {
    if u64::try_from(old_text.len()).unwrap_or(u64::MAX) > max_bytes {
        return Err(ConvertError::TooLarge);
    }
    let text = old_text.strip_prefix('\u{feff}').unwrap_or(old_text);
    let mut old: Table = toml::from_str(text).map_err(|e| ConvertError::Syntax {
        line: e.span().map_or(0, |s| line_of(text, s.start)),
    })?;
    let table_order = named_index_order(text);
    let mut ctx = Ctx { todos: Vec::new() };
    let mut new = Table::new();

    convert_indexes(&mut old, &mut new, &table_order);
    convert_search(&mut old, &mut new, &mut ctx);
    convert_keys(&mut old, &mut new, &mut ctx);
    convert_launch(&mut old, &mut new, &mut ctx);
    convert_ui(&mut old, &mut new, &mut ctx);
    // 変えない最上位（`history`、`hotkey`）と、規則を持たないキーは、そのまま写す。
    for (key, value) in old {
        new.insert(key, value);
    }
    let todos: Vec<String> = ctx.todos.iter().map(|t| t.text.clone()).collect();
    let mut out = String::from(HEADER);
    out.push_str(&leading_comments(text));
    emit(&new, &ctx.todos, &mut out);
    Ok(Converted { text: out, todos })
}

const HEADER: &str = "# Furler settings, converted from the 0.1.x syntax by furler-inspect --migrate-config.\n# Lines that start with \"# TODO:\" need your check.\n\n";

/// 旧ファイルの先頭のコメント（最初の設定の行より前）。 利用者が書いた説明を残すため、そのまま写す。
/// 配置が変わる設定の途中のコメントは、対応する位置を決められないため、写さない。 この変換が付けた見出しは、写さない
/// （変換の結果を、もう一度変換しても、見出しが増えない）。
fn leading_comments(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if !t.starts_with('#') {
            break;
        }
        if HEADER.lines().any(|h| h == t) {
            continue;
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

fn line_of(text: &str, offset: usize) -> u32 {
    let upto = text.get(..offset.min(text.len())).unwrap_or("");
    u32::try_from(upto.bytes().filter(|&b| b == b'\n').count() + 1).unwrap_or(0)
}

/// `[index.<名前>]` の名前を、書かれた順（キーの位置の順）に並べる。 構文の誤りなどのときは、空。
fn named_index_order(text: &str) -> Vec<String> {
    let Ok(parsed) = toml::de::DeTable::parse(text) else {
        return Vec::new();
    };
    for (key, value) in parsed.get_ref() {
        if key.get_ref().as_ref() != "index" {
            continue;
        }
        if let toml::de::DeValue::Table(children) = value.get_ref() {
            let mut names: Vec<(usize, String)> = children
                .iter()
                .map(|(k, _)| (k.span().start, k.get_ref().to_string()))
                .collect();
            names.sort();
            return names.into_iter().map(|(_, n)| n).collect();
        }
    }
    Vec::new()
}

/// `--migrate-config` の実行結果。
#[derive(Debug, PartialEq, Eq)]
pub struct MigrateRun {
    /// 標準出力に書く本文（`--out` を指定したときは、`None`）。
    pub stdout: Option<String>,
    /// `# TODO:` の件数。
    pub todo_count: usize,
}

/// 旧設定のファイルを変換し、標準出力用の本文を返すか、`out` に書く。
///
/// 出力先は、存在しないファイルだけである（`create_new`。 既存のファイルは、書かずに拒否する）。 書き込みに失敗したら、
/// 作ったファイルを消す。 入力は、書き換えない。 入力と同じファイルは、出力先にできない。
///
/// # Errors
/// 入力が存在しない、読めない、大きすぎる、UTF-8 でない、構文の誤り、出力先が存在する・書けない。 理由を日本語の文で返す。
/// 設定の内容（値）は、文に含めない。
pub fn run_migrate(
    input: &std::path::Path,
    out: Option<&std::path::Path>,
) -> Result<MigrateRun, String> {
    run_migrate_limited(input, out, CONFIG_MAX_BYTES)
}

/// [`run_migrate`] の、入力の大きさの上限を指定できる版。
fn run_migrate_limited(
    input: &std::path::Path,
    out: Option<&std::path::Path>,
    max_bytes: u64,
) -> Result<MigrateRun, String> {
    use std::io::{Read as _, Write as _};
    let file = std::fs::File::open(input).map_err(|e| format!("旧ファイルを開けない: {e}"))?;
    let size = file
        .metadata()
        .map_err(|e| format!("旧ファイルを調べられない: {e}"))?
        .len();
    if size > max_bytes {
        return Err(format!(
            "旧ファイルが大きすぎる（{size} バイト。 上限 {max_bytes} バイト）"
        ));
    }
    // 調べた後に大きくなる場合に備えて、上限 + 1 バイトまでで読む。
    let mut bytes = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("旧ファイルを読めない: {e}"))?;
    let text = String::from_utf8(bytes).map_err(|_| "旧ファイルが UTF-8 ではない".to_string())?;
    let converted = convert_limited(&text, max_bytes).map_err(|e| match e {
        ConvertError::TooLarge => {
            format!("旧ファイルが大きすぎる（上限 {max_bytes} バイト）")
        }
        ConvertError::Syntax { line: 0 } => "旧ファイルが、設定（TOML）として読めない".to_string(),
        ConvertError::Syntax { line } => {
            format!("旧ファイルが、設定（TOML）として読めない（{line} 行目付近）")
        }
    })?;
    let todo_count = converted.todos.len();
    let Some(out) = out else {
        return Ok(MigrateRun {
            stdout: Some(converted.text),
            todo_count,
        });
    };
    // 入力を上書きしない（出力先が、入力へのリンクの場合を含む）。
    if let (Ok(a), Ok(b)) = (std::fs::canonicalize(input), std::fs::canonicalize(out))
        && a == b
    {
        return Err("--out に、入力と同じファイルは指定できない".to_string());
    }
    create_new_file(out, |dest| {
        dest.write_all(converted.text.as_bytes())?;
        dest.flush()
    })?;
    Ok(MigrateRun {
        stdout: None,
        todo_count,
    })
}

/// 存在しないファイルを作り、`write` で書く。 書けなかったら、作ったファイルを消す（不完全なファイルを残さない）。
fn create_new_file(
    path: &std::path::Path,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> Result<(), String> {
    let mut dest = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                "出力先のファイルが既に存在する（上書きしない）".to_string()
            } else {
                format!("出力先を作れない: {e}")
            }
        })?;
    if let Err(e) = write(&mut dest) {
        drop(dest);
        // `create_new` が成功したため、このファイルは、この関数が作ったものである。
        let _ = std::fs::remove_file(path);
        return Err(format!("出力先に書けない: {e}"));
    }
    Ok(())
}

// ---- インデックス ----

fn convert_indexes(old: &mut Table, new: &mut Table, named_order: &[String]) {
    let mut indexes = Table::new();
    if let Some(v) = old.remove("default_index") {
        indexes.insert("default".into(), v);
    }
    if let Some(v) = old.remove("index_exclude") {
        indexes.insert("exclude".into(), v);
    }
    let mut entries: Vec<Value> = Vec::new();
    match old.remove("index") {
        Some(Value::Array(items)) => {
            for item in items {
                if let Value::Table(t) = item {
                    entries.push(Value::Table(convert_index_entry(t)));
                }
            }
        }
        Some(Value::Table(mut named)) => {
            // 書かれた順。 位置を得られなかった名前は、辞書順で後ろに足す。
            let mut names: Vec<String> = named_order
                .iter()
                .filter(|n| named.contains_key(*n))
                .cloned()
                .collect();
            for n in named.keys() {
                if !names.contains(n) {
                    names.push(n.clone());
                }
            }
            for name in names {
                if let Some(Value::Table(mut t)) = named.remove(&name) {
                    t.insert("name".into(), Value::String(name));
                    entries.push(Value::Table(convert_index_entry(t)));
                }
            }
        }
        Some(other) => {
            // 型の誤り。 そのまま写し、読み取りが警告する。
            new.insert("index".into(), other);
        }
        None => {}
    }
    if !entries.is_empty() {
        indexes.insert("index".into(), Value::Array(entries));
    }
    if !indexes.is_empty() {
        new.insert("indexes".into(), Value::Table(indexes));
    }
}

/// インデックス 1 つ。 定義の `match` を `match_target` にする。
fn convert_index_entry(mut entry: Table) -> Table {
    if let Some(Value::Array(defs)) = entry.get_mut("definition") {
        for def in defs.iter_mut() {
            if let Value::Table(d) = def
                && let Some(m) = d.remove("match")
            {
                d.insert("match_target".into(), m);
            }
        }
    }
    entry
}

// ---- 検索 ----

fn convert_search(old: &mut Table, new: &mut Table, ctx: &mut Ctx) {
    let Some(Value::Table(mut search)) = old.remove("search") else {
        return;
    };
    // 新しい構文（`regex_and` が文字列）の設定は、そのまま写す（変換の結果を、もう一度変換しても変わらない）。
    if matches!(search.get("regex_and"), Some(Value::String(_))) {
        new.insert("search".into(), Value::Table(search));
        return;
    }
    let and = search.remove("regex_and");
    let bracket = search.remove("regex_and_bracket");
    let on = matches!(and, Some(Value::Boolean(true)));
    let bracket_on = matches!(bracket, Some(Value::Boolean(true)));
    if on {
        let value = if bracket_on { "bracket_aware" } else { "space" };
        search.insert("regex_and".into(), Value::String(value.into()));
    } else if search.contains_key("regex_and_max_terms") {
        // 旧い版では、`regex_and` が偽のとき、語の数の上限は使われなかった。 新しい版は、使われないキーを警告する。
        search.remove("regex_and_max_terms");
        ctx.todo(
            "search",
            "regex_and_max_terms was removed because regex_and was off (the key had no effect). Set regex_and to \"space\" or \"bracket_aware\" to use it.",
        );
    }
    if !search.is_empty() {
        new.insert("search".into(), Value::Table(search));
    }
}

// ---- キー割り当て ----

fn convert_keys(old: &mut Table, new: &mut Table, ctx: &mut Ctx) {
    let Some(Value::Table(mut keys)) = old.remove("keys") else {
        return;
    };
    let mut out = Table::new();
    if let Some(v) = keys.remove("defaults") {
        out.insert("defaults".into(), v);
    }
    // 新しい構文の表は、そのまま引き継ぐ。
    let mut bindings = match keys.remove("bindings") {
        Some(Value::Table(t)) => t,
        _ => Table::new(),
    };
    let mut apps = match keys.remove("apps") {
        Some(Value::Table(t)) => t,
        _ => Table::new(),
    };
    if let Some(Value::Table(external)) = keys.remove("external") {
        for (k, v) in external {
            apps.insert(k, v);
        }
    }
    for (k, v) in keys {
        // キーの表記として読めない名前も、捨てずに写す（新しい版が、同じ警告を出す）。 利用者の確認のため、注釈を付ける。
        if parse_chord(&k).is_err() {
            ctx.todo(
                "keys",
                format!("The key {k:?} directly under [keys] is not a key notation. It was moved to [keys.bindings] unchanged; check it."),
            );
        }
        let v = match v {
            Value::String(s) if s == "none" => Value::String("block".into()),
            other => other,
        };
        bindings.insert(k, v);
    }
    if !bindings.is_empty() {
        out.insert("bindings".into(), Value::Table(bindings));
    }
    if !apps.is_empty() {
        out.insert("apps".into(), Value::Table(apps));
    }
    if !out.is_empty() {
        new.insert("keys".into(), Value::Table(out));
    }
}

// ---- 外部起動 ----

fn convert_launch(old: &mut Table, new: &mut Table, ctx: &mut Ctx) {
    let mut launch = Table::new();
    match old.remove("external") {
        Some(Value::Array(items)) => {
            let apps: Vec<Value> = items.into_iter().map(|v| convert_app(v, ctx)).collect();
            if !apps.is_empty() {
                launch.insert("apps".into(), Value::Array(apps));
            }
        }
        Some(other) => {
            new.insert("external".into(), other);
        }
        None => {}
    }
    match old.remove("args_ext") {
        Some(Value::Array(items)) => {
            let exts: Vec<Value> = items
                .into_iter()
                .filter_map(|v| convert_extension(v, ctx))
                .collect();
            if !exts.is_empty() {
                launch.insert("extensions".into(), Value::Array(exts));
            }
        }
        Some(other) => {
            new.insert("args_ext".into(), other);
        }
        None => {}
    }
    if !launch.is_empty() {
        new.insert("launch".into(), Value::Table(launch));
    }
}

/// `args` の要素を変換する。 `{N}` は `{N:raw}`、`{N:quote}` は `{N}`（要素の全体が指定のとき）。
fn convert_arg(arg: &str) -> Option<String> {
    let inner = arg.strip_prefix('{')?.strip_suffix('}')?;
    let (digit, quote) = match inner.split_once(':') {
        Some((d, "quote")) => (d, true),
        Some(_) => return None,
        None => (inner, false),
    };
    matches!(digit.as_bytes(), [b'1'..=b'9']).then(|| {
        if quote {
            format!("{{{digit}}}")
        } else {
            format!("{{{digit}:raw}}")
        }
    })
}

/// `{N:quote}` が、要素の一部として含まれるか。
fn has_partial_quote(arg: &str) -> bool {
    (b'1'..=b'9').any(|d| arg.contains(&format!("{{{}:quote}}", char::from(d))))
}

fn convert_app(value: Value, ctx: &mut Ctx) -> Value {
    let Value::Table(mut app) = value else {
        return value;
    };
    let name = app
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("?")
        .to_string();
    if let Some(Value::Array(args)) = app.get_mut("args") {
        for a in args.iter_mut() {
            let Value::String(s) = a else { continue };
            if let Some(converted) = convert_arg(s) {
                *s = converted;
            } else if has_partial_quote(s) {
                ctx.todo(
                    "launch.apps",
                    format!("An argument of {name:?} contains {{N:quote}} inside a longer text. Furler 0.2 disables that definition; rewrite the argument."),
                );
            }
        }
    }
    Value::Table(app)
}

/// `[[args_ext]]` 1 件を、`[[launch.extensions]]` にする。 変換できないものは、`None`（注釈を付ける）。
fn convert_extension(value: Value, ctx: &mut Ctx) -> Option<Value> {
    let Value::Table(mut e) = value else {
        return None;
    };
    let ext_label = e.get("ext").map_or_else(|| "?".to_string(), inline);
    let Some(ext) = e.remove("ext") else {
        ctx.todo(
            "launch",
            "An [[args_ext]] entry without ext was not converted.",
        );
        return None;
    };
    let args_input = e.remove("args_input");
    let use_kind = e
        .remove("use")
        .and_then(|v| v.as_str().map(|s| s.trim().to_ascii_lowercase()));
    let external_name = e.remove("external_name");
    let methods: Option<Vec<Value>> = if matches!(args_input, Some(Value::Boolean(false))) {
        Some(Vec::new())
    } else {
        match use_kind.as_deref() {
            Some("open") => Some(vec![Value::String("open".into())]),
            Some("cmd") => Some(vec![Value::String("cmd".into())]),
            Some("external") => match external_name {
                Some(Value::String(s)) if !s.is_empty() => Some(vec![Value::String(s)]),
                Some(Value::Array(a)) if !a.is_empty() => Some(a),
                _ => None,
            },
            _ => None,
        }
    };
    let Some(methods) = methods else {
        ctx.todo(
            "launch",
            format!("The [[args_ext]] entry for {ext_label:?} has no usable method (use and external_name) and was not converted."),
        );
        return None;
    };
    let mut out = Table::new();
    out.insert("ext".into(), ext);
    out.insert("methods".into(), Value::Array(methods));
    Some(Value::Table(out))
}

// ---- UI ----

/// 背景の素材または透過か（旧い版で、背景色が不透明度を 100 % にした条件）。
fn is_backdrop_with_alpha(ui: &Table) -> bool {
    ui.get("window")
        .and_then(Value::as_table)
        .and_then(|w| w.get("backdrop"))
        .and_then(Value::as_str)
        .is_some_and(|s| {
            matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "mica" | "acrylic" | "mica_alt" | "transparent"
            )
        })
}

/// 表 `ui.<area>` の `colors.background` が、有効な色の指定か。
fn has_background(table: Option<&Value>) -> bool {
    table
        .and_then(Value::as_table)
        .and_then(|t| t.get("colors"))
        .and_then(Value::as_table)
        .and_then(|c| c.get("background"))
        .and_then(Value::as_str)
        .is_some_and(|s| parse_color_value(s, false).is_ok())
}

fn sub_mut<'a>(parent: &'a mut Table, key: &str) -> &'a mut Table {
    let entry = parent
        .entry(key.to_string())
        .or_insert_with(|| Value::Table(Table::new()));
    if !entry.is_table() {
        *entry = Value::Table(Table::new());
    }
    match entry {
        Value::Table(t) => t,
        _ => unreachable!("the entry was made a table above"),
    }
}

/// `from.<key>` を取り出して、`to.<new_key>` に入れる（なければ何もしない）。
fn relocate(from: &mut Table, key: &str, to: &mut Table, new_key: &str) {
    if let Some(v) = from.remove(key) {
        to.insert(new_key.to_string(), v);
    }
}

fn convert_ui(old: &mut Table, new: &mut Table, ctx: &mut Ctx) {
    let Some(Value::Table(mut ui)) = old.remove("ui") else {
        return;
    };
    // 背景色による不透明化の保持は、旧い配置を見るため、先に決める。
    let keep_alpha = is_backdrop_with_alpha(&ui);
    let global_bg = has_background(Some(&Value::Table(ui.clone())));
    // 入力ボックスの既定の不透明度は、もともと 100 のため、足さない。
    let area_bg = ["list", "status"].map(|a| (a, has_background(ui.get(a))));
    let input_bg = has_background(ui.get("input"));
    let window_opacity_set = ui
        .get("window")
        .and_then(Value::as_table)
        .is_some_and(|w| w.contains_key("background_opacity"));
    let window_margin_set = ui
        .get("window")
        .and_then(Value::as_table)
        .is_some_and(|w| w.contains_key("margin_opacity"));
    let area_opacity_set = |area: &str| {
        ui.get(area)
            .and_then(Value::as_table)
            .is_some_and(|t| t.contains_key("background_opacity"))
    };
    let mut add_opacity: Vec<&str> = Vec::new();
    for (area, own_bg) in area_bg {
        if (own_bg || global_bg) && !area_opacity_set(area) && !window_opacity_set {
            add_opacity.push(area);
        }
    }
    let add_margin = global_bg && !window_margin_set && !window_opacity_set;
    let any_bg = global_bg || input_bg || area_bg.iter().any(|(_, b)| *b);

    // 行と数、アイコン、警告
    if let Some(v) = ui.remove("rows") {
        sub_mut(&mut ui, "list").insert("rows".into(), v);
    }
    // 新しい構文の `[ui.icons]`（表）は、そのまま引き継ぐ。
    let mut icons = match ui.remove("icons") {
        Some(Value::Table(t)) => t,
        Some(v) => {
            let mut t = Table::new();
            t.insert("enabled".into(), v);
            t
        }
        None => Table::new(),
    };
    for (old_key, new_key) in [
        ("icon_size", "size"),
        ("icon_min_size", "min_size"),
        ("icon_scaling", "scaling"),
        ("icon_cache_entries", "cache_entries"),
        ("icon_cache_dir", "cache_dir"),
    ] {
        relocate(&mut ui, old_key, &mut icons, new_key);
    }
    if !icons.is_empty() {
        ui.insert("icons".into(), Value::Table(icons));
    }
    let mut warnings = match ui.remove("warnings") {
        Some(Value::Table(t)) => t,
        _ => Table::new(),
    };
    relocate(&mut ui, "unreadable_warning", &mut warnings, "unreadable");
    relocate(
        &mut ui,
        "unreadable_warning_seconds",
        &mut warnings,
        "unreadable_seconds",
    );
    if !warnings.is_empty() {
        ui.insert("warnings".into(), Value::Table(warnings));
    }

    // 背景
    let mut backdrop = match ui.remove("backdrop") {
        Some(Value::Table(t)) => t,
        _ => Table::new(),
    };
    if let Some(Value::Table(w)) = ui.get_mut("window") {
        relocate(w, "backdrop", &mut backdrop, "type");
        for key in ["background_opacity", "margin_opacity", "window_opacity"] {
            relocate(w, key, &mut backdrop, key);
        }
    }
    drop_empty(&mut ui, "window");

    // 行の書式と既定の装飾
    if let Some(Value::Table(mut row)) = ui.remove("row") {
        if let Some(v) = row.remove("defaults") {
            let on = match v.as_str().map(|s| s.trim().to_ascii_lowercase()) {
                Some(s) if s == "none" => Some(false),
                Some(s) if s == "all" => Some(true),
                _ => None,
            };
            match on {
                Some(b) => {
                    sub_mut(&mut ui, "list").insert("default_decoration".into(), Value::Boolean(b));
                    sub_mut(&mut ui, "status")
                        .insert("default_decoration".into(), Value::Boolean(b));
                }
                None => ctx.todo(
                    "ui",
                    "ui.row.defaults was not \"all\" or \"none\" and was not converted.",
                ),
            }
        }
        relocate(
            &mut row,
            "allow_plain_extension",
            sub_mut(&mut ui, "list"),
            "allow_plain_extension",
        );
        relocate(&mut row, "line", sub_mut(&mut ui, "list"), "line");
        for k in row.keys() {
            ctx.todo(
                "ui",
                format!("ui.row.{k} is not a setting and was not converted."),
            );
        }
    }

    // 選択行
    convert_selection(&mut ui);

    if keep_alpha {
        for area in &add_opacity {
            sub_mut(&mut ui, area).insert("background_opacity".into(), Value::Integer(100));
            ctx.todo(
                &format!("ui.{area}"),
                "background_opacity = 100 was added to keep the old look: in 0.1.x a background color made this area opaque; in 0.2 it does not. Remove it to show the backdrop through the color.",
            );
        }
        if add_margin {
            backdrop.insert("margin_opacity".into(), Value::Integer(100));
            ctx.todo(
                "ui.backdrop",
                "margin_opacity = 100 was added to keep the old look: in 0.1.x an overall background color made the margins opaque; in 0.2 it does not.",
            );
        }
    } else if any_bg {
        ctx.todo(
            "ui",
            "In 0.1.x a background color made its area opaque while a backdrop was in use. In 0.2 it does not. If you use a backdrop, write background_opacity (for example 100) where you want the area opaque.",
        );
    }
    if !backdrop.is_empty() {
        ui.insert("backdrop".into(), Value::Table(backdrop));
    }
    if !ui.is_empty() {
        new.insert("ui".into(), Value::Table(ui));
    }
}

fn drop_empty(parent: &mut Table, key: &str) {
    if parent
        .get(key)
        .and_then(Value::as_table)
        .is_some_and(Table::is_empty)
    {
        parent.remove(key);
    }
}

/// 選択行のキーを、`ui.list.selection` に集める。 全体と一覧の両方に選択の色があれば、一覧を使う（旧い版の優先順位）。
fn convert_selection(ui: &mut Table) {
    let mut sel = Table::new();
    for key in ["selected_background", "selected_foreground"] {
        let new_key = key.trim_start_matches("selected_");
        if let Some(Value::Table(c)) = ui.get_mut("colors")
            && let Some(v) = c.remove(key)
        {
            sel.insert(new_key.to_string(), v);
        }
    }
    drop_empty(ui, "colors");
    if let Some(Value::Table(list)) = ui.get_mut("list") {
        if let Some(Value::Table(colors)) = list.get_mut("colors") {
            for key in ["selected_background", "selected_foreground"] {
                if let Some(v) = colors.remove(key) {
                    sel.insert(key.trim_start_matches("selected_").to_string(), v);
                }
            }
            relocate(colors, "indicator", &mut sel, "indicator_color");
            if let Some(v) = colors.remove("hover") {
                colors.insert("hover_background".into(), v);
            }
        }
        drop_empty(list, "colors");
        for (old_key, new_key) in [
            ("selected_background_opacity", "background_opacity"),
            ("selected_background_strength", "background_strength"),
            ("selection_indicator", "indicator"),
            ("selection_indicator_width", "indicator_width"),
        ] {
            relocate(list, old_key, &mut sel, new_key);
        }
        if !sel.is_empty() {
            list.insert("selection".into(), Value::Table(sel));
        }
    } else if !sel.is_empty() {
        let mut list = Table::new();
        list.insert("selection".into(), Value::Table(sel));
        ui.insert("list".into(), Value::Table(list));
    }
}

// ---- 書き出し ----

/// 配列の表（`[[...]]`）で書くパス。 それ以外の配列は、1 行で書く。
const ARRAY_TABLE_PATHS: [&str; 6] = [
    "indexes.index",
    "indexes.index.definition",
    "launch.apps",
    "launch.extensions",
    "ui.list.line",
    "ui.status.line",
];
/// 最上位の表の出力順。
const TOP_ORDER: [&str; 7] = [
    "indexes", "search", "history", "hotkey", "keys", "launch", "ui",
];
/// 表の中で先に書くキー。 残りは、辞書順。
const KEY_FIRST: [&str; 10] = [
    "name",
    "type",
    "ext",
    "methods",
    "search_target",
    "default",
    "exclude",
    "exe",
    "args",
    "dir",
];

fn key_rank(key: &str) -> (usize, &str) {
    (
        KEY_FIRST
            .iter()
            .position(|k| *k == key)
            .unwrap_or(KEY_FIRST.len()),
        key,
    )
}

/// 設定を、新しい構文の文字列にする。
fn emit(table: &Table, todos: &[Todo], out: &mut String) {
    let mut written: Vec<bool> = vec![false; todos.len()];
    let mut keys: Vec<&String> = table.keys().collect();
    keys.sort_by_key(|k| {
        (
            TOP_ORDER
                .iter()
                .position(|t| t == &k.as_str())
                .unwrap_or(TOP_ORDER.len()),
            k.as_str().to_string(),
        )
    });
    // 先頭の注釈（パスが空）。
    write_todos(out, "", todos, &mut written);
    for key in keys {
        if let Some(value) = table.get(key.as_str()) {
            emit_entry(out, "", key, value, todos, &mut written);
        }
    }
    // 位置を見つけられなかった注釈は、末尾に書く。
    for (i, t) in todos.iter().enumerate() {
        if !written[i] {
            out.push_str(&format!("# TODO: {} ({})\n", t.text, t.at));
        }
    }
}

fn write_todos(out: &mut String, path: &str, todos: &[Todo], written: &mut [bool]) {
    for (i, t) in todos.iter().enumerate() {
        if t.at == path && !written[i] {
            out.push_str(&format!("# TODO: {}\n", t.text));
            written[i] = true;
        }
    }
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key_text(key)
    } else {
        format!("{path}.{}", key_text(key))
    }
}

/// キーの書き方。 英数字、`_`、`-` だけなら、そのまま。 それ以外は、基本文字列の引用にする。
fn key_text(key: &str) -> String {
    if !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        key.to_string()
    } else {
        basic_string(key)
    }
}

fn is_array_of_tables(path: &str, value: &Value) -> bool {
    ARRAY_TABLE_PATHS.contains(&path)
        && matches!(value, Value::Array(a) if !a.is_empty() && a.iter().all(Value::is_table))
}

fn emit_entry(
    out: &mut String,
    parent: &str,
    key: &str,
    value: &Value,
    todos: &[Todo],
    written: &mut [bool],
) {
    let path = join(parent, key);
    match value {
        Value::Table(t) => {
            emit_table(out, &path, t, todos, written);
        }
        // 最上位の配列の表は、ない（配列の表のパスは、すべて 2 段以上）。 配列とスカラーは、1 行で書く。
        scalar => {
            write_todos(out, &path, todos, written);
            out.push_str(&format!("{} = {}\n", key_text(key), inline(scalar)));
        }
    }
}

/// 表 `[path]` を書く。 スカラーがなく、子の表だけなら、見出しを省く。
fn emit_table(out: &mut String, path: &str, table: &Table, todos: &[Todo], written: &mut [bool]) {
    let has_scalar = table
        .iter()
        .any(|(k, v)| !matches!(v, Value::Table(_)) && !is_array_of_tables(&join(path, k), v));
    if has_scalar || table.is_empty() {
        out.push('\n');
        write_todos(out, path, todos, written);
        out.push_str(&format!("[{path}]\n"));
    } else {
        write_todos(out, path, todos, written);
    }
    emit_body(out, path, table, todos, written);
}

/// 表の中身（スカラー、子の表、配列の表の順）を書く。
fn emit_body(out: &mut String, path: &str, table: &Table, todos: &[Todo], written: &mut [bool]) {
    let mut keys: Vec<&String> = table.keys().collect();
    keys.sort_by(|a, b| key_rank(a).cmp(&key_rank(b)));
    // スカラー（と、1 行で書く配列）。
    for key in &keys {
        let Some(value) = table.get(key.as_str()) else {
            continue;
        };
        let child = join(path, key);
        if matches!(value, Value::Table(_)) || is_array_of_tables(&child, value) {
            continue;
        }
        write_todos(out, &child, todos, written);
        out.push_str(&format!("{} = {}\n", key_text(key), inline(value)));
    }
    // 子の表、配列の表。
    for key in &keys {
        let Some(value) = table.get(key.as_str()) else {
            continue;
        };
        let child = join(path, key);
        match value {
            Value::Table(t) => emit_table(out, &child, t, todos, written),
            Value::Array(items) if is_array_of_tables(&child, value) => {
                write_todos(out, &child, todos, written);
                for item in items {
                    if let Value::Table(t) = item {
                        out.push('\n');
                        out.push_str(&format!("[[{child}]]\n"));
                        emit_body(out, &child, t, todos, written);
                    }
                }
            }
            _ => {}
        }
    }
}

/// 値を、1 行で書く。
fn inline(value: &Value) -> String {
    match value {
        Value::String(s) => string_text(s),
        Value::Integer(i) => i.to_string(),
        Value::Float(f) => float_text(*f),
        Value::Boolean(b) => b.to_string(),
        Value::Datetime(d) => d.to_string(),
        Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(inline).collect();
            format!("[{}]", parts.join(", "))
        }
        Value::Table(t) => {
            if t.is_empty() {
                return "{}".to_string();
            }
            let mut keys: Vec<&String> = t.keys().collect();
            keys.sort_by(|a, b| key_rank(a).cmp(&key_rank(b)));
            let parts: Vec<String> = keys
                .iter()
                .filter_map(|k| {
                    t.get(k.as_str())
                        .map(|v| format!("{} = {}", key_text(k), inline(v)))
                })
                .collect();
            format!("{{ {} }}", parts.join(", "))
        }
    }
}

fn float_text(f: f64) -> String {
    if f.is_nan() {
        "nan".to_string()
    } else if f.is_infinite() {
        if f.is_sign_positive() { "inf" } else { "-inf" }.to_string()
    } else {
        let s = f.to_string();
        // `f64` の `to_string` は、指数の表記を使わない。
        if s.contains('.') { s } else { format!("{s}.0") }
    }
}

/// 文字列を書く。 バックスラッシュを含み、`'` と制御文字を含まないとき、リテラル文字列。 そうでなければ、基本文字列。
fn string_text(s: &str) -> String {
    let literal_ok = s.contains('\\') && !s.contains('\'') && !s.chars().any(char::is_control);
    if literal_ok {
        format!("'{s}'")
    } else {
        basic_string(s)
    }
}

fn basic_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn converted(old: &str) -> Table {
        let c = convert(old).expect("converts");
        toml::from_str(&c.text).unwrap_or_else(|e| panic!("{e}\n{}", c.text))
    }

    fn value_at<'a>(t: &'a Table, path: &str) -> Option<&'a Value> {
        let mut cur: Option<&Value> = None;
        let mut table = t;
        for (i, part) in path.split('.').enumerate() {
            let v = table.get(part)?;
            if i + 1 == path.split('.').count() {
                cur = Some(v);
            } else {
                table = v.as_table()?;
            }
        }
        cur
    }

    fn todos(old: &str) -> Vec<String> {
        convert(old).expect("converts").todos
    }

    /// config-redesign/3.1、8.2: 書き出した文字列を読み直すと、元の値になる（特殊文字、空の配列、入れ子の表、配列の表）。
    #[test]
    fn emitted_values_read_back_unchanged() {
        let old = "[ui.input.font]\nface = [\"A \\\"q\\\"\", 'C:\\dir', \"tab\\there\", \"it's\\\\x\", \"\\u0001\"]\nsize = 10\n\n[hotkey]\nkeys = []\n\n[history]\nenabled = false\n";
        let new = converted(old);
        let old_t: Table = toml::from_str(old).unwrap();
        assert_eq!(
            value_at(&new, "ui.input.font.face"),
            value_at(&old_t, "ui.input.font.face")
        );
        assert_eq!(
            value_at(&new, "hotkey.keys"),
            value_at(&old_t, "hotkey.keys")
        );
        assert_eq!(
            value_at(&new, "history.enabled"),
            Some(&Value::Boolean(false))
        );
    }

    /// バックスラッシュを含み、`'` と制御文字を含まない文字列は、リテラルで書く。 それ以外は、基本文字列。
    #[test]
    fn strings_use_the_literal_form_only_when_it_is_safe() {
        assert_eq!(string_text(r"C:\dir"), r"'C:\dir'");
        assert_eq!(string_text("plain"), "\"plain\"");
        assert_eq!(string_text(r"a\b'c"), "\"a\\\\b'c\"");
        assert_eq!(string_text("a\\b\n"), "\"a\\\\b\\n\"");
        assert_eq!(string_text("\u{7f}"), "\"\\u007F\"");
    }

    /// 変更のないキーだけの旧設定は、同じ値の新しい設定になる。
    #[test]
    fn unchanged_keys_keep_their_values_and_types() {
        let old = "[hotkey]\nkeys = [\"C-A-i\"]\nwin_tap_window_ms = 250\n[history]\nenabled = true\n[search]\nmodes = [\"regex\"]\nmax_query_chars = 100\n[ui]\nclose_on_blur = false\ntheme = \"dark\"\n[ui.window]\nborder_width = 2\n[ui.status]\nvisible = false\n";
        let new = converted(old);
        let old_t: Table = toml::from_str(old).unwrap();
        assert_eq!(new, old_t);
    }

    /// インデックス: 2 つの形式が `[[indexes.index]]` になり、書かれた順を保つ。 定義の `match` は `match_target`。
    #[test]
    fn indexes_become_one_array_in_written_order() {
        let old = "default_index = \"Z\"\nindex_exclude = [\"a\"]\n[index.Z]\nsearch_target = \"path\"\n[[index.Z.definition]]\ndir = 'C:\\z'\nmatch = \"path\"\n[index.A]\n[[index.A.definition]]\ndir = 'C:\\a'\n";
        let new = converted(old);
        assert_eq!(
            value_at(&new, "indexes.default").and_then(Value::as_str),
            Some("Z")
        );
        let list = value_at(&new, "indexes.index")
            .and_then(Value::as_array)
            .unwrap();
        let names: Vec<&str> = list
            .iter()
            .filter_map(|v| v.get("name").and_then(Value::as_str))
            .collect();
        assert_eq!(names, ["Z", "A"], "written order, not alphabetical");
        let def = &list[0]["definition"][0];
        assert_eq!(
            def.get("match_target").and_then(Value::as_str),
            Some("path")
        );
        assert!(def.get("match").is_none());
        assert!(value_at(&new, "indexes.exclude").is_some());
        let arr =
            "[[index]]\nname = \"B\"\n[[index.definition]]\ndir = 'C:\\b'\nmatch = \"name\"\n";
        let new = converted(arr);
        let list = value_at(&new, "indexes.index")
            .and_then(Value::as_array)
            .unwrap();
        assert_eq!(
            list[0]["definition"][0]["match_target"].as_str(),
            Some("name")
        );
    }

    /// 検索の AND は、3 値になる。 `regex_and` が偽のときの語数の上限は、使われないため、`# TODO:` を付けて除く。
    #[test]
    fn regex_and_becomes_three_values() {
        let case = |body: &str| {
            let new = converted(&format!("[search]\n{body}"));
            value_at(&new, "search.regex_and")
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        assert_eq!(case("regex_and = true\n").as_deref(), Some("space"));
        assert_eq!(
            case("regex_and = true\nregex_and_bracket = true\n").as_deref(),
            Some("bracket_aware")
        );
        assert_eq!(case("regex_and = false\n"), None);
        assert_eq!(case("regex_and_bracket = true\n"), None);
        let old = "[search]\nregex_and = false\nregex_and_max_terms = 3\n";
        assert!(value_at(&converted(old), "search.regex_and_max_terms").is_none());
        assert_eq!(todos(old).len(), 1);
        assert!(todos("[search]\nregex_and = true\nregex_and_max_terms = 3\n").is_empty());
    }

    /// キー割り当て: `none` は `block`。 外部アプリの割り当ては `[keys.apps]`。 読めない名前は、残して `# TODO:`。
    #[test]
    fn key_bindings_are_converted() {
        let old = "[keys]\ndefaults = \"basic\"\n\"C-z\" = \"none\"\n\"C-n\" = \"move_down\"\n\"Ctrl+A\" = \"quit\"\n[keys.external]\n\"C-A-1\" = \"Tool\"\n";
        let new = converted(old);
        assert_eq!(
            value_at(&new, "keys.defaults").and_then(Value::as_str),
            Some("basic")
        );
        assert_eq!(
            value_at(&new, "keys.bindings.C-z").and_then(Value::as_str),
            Some("block")
        );
        assert_eq!(
            value_at(&new, "keys.bindings.C-n").and_then(Value::as_str),
            Some("move_down")
        );
        assert_eq!(
            value_at(&new, "keys.apps.C-A-1").and_then(Value::as_str),
            Some("Tool")
        );
        let t = todos(old);
        assert_eq!(t.len(), 1, "{t:?}");
        assert!(t[0].contains("Ctrl+A"));
        assert!(value_at(&new, "keys.bindings.Ctrl+A").is_some());
    }

    /// 外部アプリ: `{N}`（無引用）は `{N:raw}`、`{N:quote}` は `{N}`。 要素の一部の `{N:quote}` は、`# TODO:`。
    #[test]
    fn argument_templates_are_converted() {
        assert_eq!(convert_arg("{1}").as_deref(), Some("{1:raw}"));
        assert_eq!(convert_arg("{9:quote}").as_deref(), Some("{9}"));
        assert_eq!(convert_arg("{path}"), None);
        assert_eq!(convert_arg("{0}"), None);
        assert_eq!(convert_arg("{10}"), None);
        assert_eq!(convert_arg("{1:raw}"), None);
        assert_eq!(convert_arg("a{1}"), None);
        assert!(has_partial_quote("--x={2:quote}"));
        assert!(!has_partial_quote("{2}"));
        let old = "[[external]]\nname = \"T\"\nexe = \"t\"\nargs = [\"{1}\", \"{2:quote}\", \"{path}\", \"-x={3:quote}\"]\n";
        let new = converted(old);
        let args: Vec<&str> = value_at(&new, "launch.apps")
            .and_then(Value::as_array)
            .and_then(|a| a[0].get("args"))
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(args, ["{1:raw}", "{2}", "{path}", "-x={3:quote}"]);
        assert_eq!(todos(old).len(), 1);
    }

    /// 拡張子ごとの方法: 現行の全組合せ。
    #[test]
    fn extension_methods_cover_every_old_combination() {
        let methods = |entry: &str| -> Option<Vec<String>> {
            let new = converted(&format!("[[args_ext]]\next = \"txt\"\n{entry}"));
            value_at(&new, "launch.extensions")
                .and_then(Value::as_array)
                .map(|a| {
                    a[0]["methods"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
        };
        assert_eq!(methods("args_input = false\n"), Some(vec![]));
        assert_eq!(methods("args_input = false\nuse = \"cmd\"\n"), Some(vec![]));
        assert_eq!(methods("use = \"open\"\n"), Some(vec!["open".into()]));
        assert_eq!(methods("use = \"cmd\"\n"), Some(vec!["cmd".into()]));
        assert_eq!(methods("use = \"Open\"\n"), Some(vec!["open".into()]));
        assert_eq!(
            methods("use = \"external\"\nexternal_name = \"Ed\"\n"),
            Some(vec!["Ed".into()])
        );
        assert_eq!(
            methods("use = \"external\"\nexternal_name = [\"A\", \"B\"]\n"),
            Some(vec!["A".into(), "B".into()])
        );
        // 変換できない: `external_name` がない外部、`use` がなく `args_input` が真、空の名前。
        for bad in [
            "use = \"external\"\n",
            "args_input = true\n",
            "",
            "use = \"external\"\nexternal_name = \"\"\n",
            "use = \"bogus\"\n",
        ] {
            assert_eq!(methods(bad), None, "{bad:?}");
            assert_eq!(
                todos(&format!("[[args_ext]]\next = \"txt\"\n{bad}")).len(),
                1,
                "{bad:?}"
            );
        }
    }

    /// UI の 26 キーの移動。
    #[test]
    fn ui_keys_move_to_their_new_places() {
        let old = "[ui]\nrows = 7\nicons = false\nicon_size = 24\nicon_min_size = 12\nicon_scaling = \"fast\"\nicon_cache_entries = 5\nicon_cache_dir = 'C:\\c'\nunreadable_warning = false\nunreadable_warning_seconds = 9\n[ui.window]\nborder_width = 2\nbackdrop = \"none\"\nbackground_opacity = 40\nmargin_opacity = 10\nwindow_opacity = 90\n[ui.row]\ndefaults = \"none\"\nallow_plain_extension = true\n[[ui.row.line]]\nelements = [{ type = \"name\" }]\n[ui.colors]\nselected_background = \"#111111\"\nselected_foreground = \"#222222\"\n[ui.list]\nselected_background_opacity = 60\nselected_background_strength = 25\nselection_indicator = \"bar\"\nselection_indicator_width = 3\n[ui.list.colors]\nselected_background = \"#333333\"\nindicator = \"#444444\"\nhover = \"#555555\"\nforeground = \"#666666\"\n";
        let new = converted(old);
        let get = |p: &str| value_at(&new, p).cloned();
        let int = |n: i64| Some(Value::Integer(n));
        let st = |s: &str| Some(Value::String(s.into()));
        assert_eq!(get("ui.list.rows"), int(7));
        assert_eq!(get("ui.icons.enabled"), Some(Value::Boolean(false)));
        assert_eq!(get("ui.icons.size"), int(24));
        assert_eq!(get("ui.icons.min_size"), int(12));
        assert_eq!(get("ui.icons.scaling"), st("fast"));
        assert_eq!(get("ui.icons.cache_entries"), int(5));
        assert_eq!(get("ui.icons.cache_dir"), st("C:\\c"));
        assert_eq!(get("ui.warnings.unreadable"), Some(Value::Boolean(false)));
        assert_eq!(get("ui.warnings.unreadable_seconds"), int(9));
        assert_eq!(get("ui.window.border_width"), int(2));
        assert_eq!(get("ui.backdrop.type"), st("none"));
        assert_eq!(get("ui.backdrop.background_opacity"), int(40));
        assert_eq!(get("ui.backdrop.margin_opacity"), int(10));
        assert_eq!(get("ui.backdrop.window_opacity"), int(90));
        assert_eq!(
            get("ui.list.default_decoration"),
            Some(Value::Boolean(false))
        );
        assert_eq!(
            get("ui.status.default_decoration"),
            Some(Value::Boolean(false))
        );
        assert_eq!(
            get("ui.list.allow_plain_extension"),
            Some(Value::Boolean(true))
        );
        assert!(get("ui.list.line").is_some());
        // 全体と一覧の両方に選択の色があれば、一覧を使う。
        assert_eq!(get("ui.list.selection.background"), st("#333333"));
        assert_eq!(get("ui.list.selection.foreground"), st("#222222"));
        assert_eq!(get("ui.list.selection.indicator_color"), st("#444444"));
        assert_eq!(get("ui.list.selection.background_opacity"), int(60));
        assert_eq!(get("ui.list.selection.background_strength"), int(25));
        assert_eq!(get("ui.list.selection.indicator"), st("bar"));
        assert_eq!(get("ui.list.selection.indicator_width"), int(3));
        assert_eq!(get("ui.list.colors.hover_background"), st("#555555"));
        assert_eq!(get("ui.list.colors.foreground"), st("#666666"));
        assert!(get("ui.list.colors.hover").is_none());
        assert!(get("ui.colors").is_none(), "the emptied table is removed");
        assert!(todos(old).is_empty());
    }

    /// `ui.row.defaults` が `all`、`none` 以外なら、写さず、`# TODO:`。
    #[test]
    fn an_unknown_default_decoration_is_reported() {
        let old = "[ui.row]\ndefaults = \"some\"\n";
        let new = converted(old);
        assert!(value_at(&new, "ui.list.default_decoration").is_none());
        assert_eq!(todos(old).len(), 1);
        let new = converted("[ui.row]\ndefaults = \" ALL \"\n");
        assert_eq!(
            value_at(&new, "ui.status.default_decoration"),
            Some(&Value::Boolean(true))
        );
    }

    /// 背景色による不透明化を保つ（素材または透過を書いた旧設定）。
    #[test]
    fn a_background_color_keeps_the_area_opaque_with_a_material() {
        let int = |t: &Table, p: &str| value_at(t, p).and_then(Value::as_integer);
        // 一覧の色: 一覧だけ。
        let old = "[ui.window]\nbackdrop = \"mica\"\n[ui.list.colors]\nbackground = \"#101010\"\n";
        let new = converted(old);
        assert_eq!(int(&new, "ui.list.background_opacity"), Some(100));
        assert_eq!(int(&new, "ui.status.background_opacity"), None);
        assert_eq!(int(&new, "ui.input.background_opacity"), None);
        assert_eq!(int(&new, "ui.backdrop.margin_opacity"), None);
        assert_eq!(todos(old).len(), 1);
        // 全体の色: 3 つの領域とマージン。
        let old = "[ui.window]\nbackdrop = \"acrylic\"\n[ui.colors]\nbackground = \"#101010\"\n";
        let new = converted(old);
        for area in ["list", "status"] {
            assert_eq!(
                int(&new, &format!("ui.{area}.background_opacity")),
                Some(100),
                "{area}"
            );
        }
        assert_eq!(
            int(&new, "ui.input.background_opacity"),
            None,
            "the input box is opaque by default"
        );
        assert_eq!(int(&new, "ui.backdrop.margin_opacity"), Some(100));
        // Windows の色の名前も、背景の指定である。
        let old = "[ui.window]\nbackdrop = \"mica_alt\"\n[ui.status.colors]\nbackground = \"windows_accent\"\n";
        assert_eq!(
            int(&converted(old), "ui.status.background_opacity"),
            Some(100)
        );
        // 不透明度を書いた領域・全体は、足さない。
        let old = "[ui.window]\nbackdrop = \"mica\"\nbackground_opacity = 30\n[ui.colors]\nbackground = \"#101010\"\n";
        let new = converted(old);
        assert_eq!(int(&new, "ui.list.background_opacity"), None);
        assert_eq!(
            int(&new, "ui.backdrop.margin_opacity"),
            None,
            "the window opacity covers the margin"
        );
        let old = "[ui.window]\nbackdrop = \"transparent\"\n[ui.list]\nbackground_opacity = 30\n[ui.list.colors]\nbackground = \"#101010\"\n";
        assert_eq!(int(&converted(old), "ui.list.background_opacity"), Some(30));
        // 素材なし: 不透明度を足さず、`# TODO:` に旨を書く。
        for backdrop in ["backdrop = \"none\"\n", ""] {
            let old =
                format!("[ui.window]\n{backdrop}[ui.list.colors]\nbackground = \"#101010\"\n");
            let new = converted(&old);
            assert_eq!(
                int(&new, "ui.list.background_opacity"),
                None,
                "{backdrop:?}"
            );
            assert_eq!(todos(&old).len(), 1, "{backdrop:?}");
        }
        // 色がなければ、何も足さない。
        let old = "[ui.window]\nbackdrop = \"mica\"\n";
        assert!(todos(old).is_empty());
        assert_eq!(int(&converted(old), "ui.list.background_opacity"), None);
        // 無効な色（読めない文字列）は、背景の指定ではない。
        let old = "[ui.window]\nbackdrop = \"mica\"\n[ui.list.colors]\nbackground = \"red\"\n";
        assert!(todos(old).is_empty());
    }

    /// config-redesign/3.10: 書き込みに失敗したら、出力先を残さない。 既存のファイルは、消さない。
    #[test]
    fn a_failed_write_leaves_no_output_and_an_existing_file_is_kept() {
        let dir = std::env::temp_dir().join(format!("furler-migrate-unit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out.toml");
        let failing = |_: &mut std::fs::File| Err(std::io::Error::other("disk full"));
        let e = create_new_file(&out, failing).unwrap_err();
        assert!(e.contains("書けない"), "{e}");
        assert!(!out.exists(), "the partial file is removed");
        std::fs::write(&out, "keep").unwrap();
        let e = create_new_file(&out, |_| Ok(())).unwrap_err();
        assert!(e.contains("既に存在"), "{e}");
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "keep");
        let failing = |_: &mut std::fs::File| Err(std::io::Error::other("x"));
        assert!(create_new_file(&out, failing).is_err());
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            "keep",
            "an existing file is not removed"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 先頭のコメントは残し、この変換の見出しは、重ねない。
    #[test]
    fn the_leading_comment_is_kept_without_repeating_the_header() {
        let old = "# my notes\n\n# second line\n[history]\nenabled = true\n# later\n";
        let c = convert(old).unwrap();
        assert!(c.text.contains("# my notes\n# second line\n"), "{}", c.text);
        assert!(
            !c.text.contains("# later"),
            "only the leading block is kept"
        );
        let again = convert(&c.text).unwrap();
        assert_eq!(
            again.text.matches("# Furler settings, converted").count(),
            1
        );
        assert_eq!(again.text.matches("# my notes").count(), 1);
    }

    #[test]
    fn invalid_input_is_reported() {
        assert_eq!(
            convert("a = ").unwrap_err(),
            ConvertError::Syntax { line: 1 }
        );
        // 誤りの行（1 から）。 行番号は、誤りの位置を含む行を指す。
        assert!(matches!(
            convert("a = 1\n\nx = [1,\n"),
            Err(ConvertError::Syntax { line }) if (3..=4).contains(&line)
        ));
        let big = "#".repeat(usize::try_from(CONFIG_MAX_BYTES).unwrap() + 1);
        assert_eq!(convert(&big).unwrap_err(), ConvertError::TooLarge);
        let edge = "#".repeat(usize::try_from(CONFIG_MAX_BYTES).unwrap());
        assert!(convert(&edge).is_ok(), "exactly 1 MiB is accepted");
        assert!(
            convert("\u{feff}[history]\nenabled = true\n").is_ok(),
            "a BOM is skipped"
        );
    }

    const GOLDEN_OLD: &str = "# note\ndefault_index = \"B\"\nindex_exclude = [\"x\"]\n[[index]]\nname = \"B\"\n[[index.definition]]\ndir = 'C:\\b'\nmatch = \"path\"\n[[index]]\nname = \"A\"\nsearch_target = \"path\"\n[history]\nenabled = false\n[hotkey]\nkeys = [\"C-A-i\"]\n[search]\nregex_and = true\n[keys]\ndefaults = \"basic\"\n\"C-z\" = \"none\"\n\"Ctrl+A\" = \"quit\"\n[keys.external]\n\"C-A-1\" = \"T\"\n[[external]]\nname = \"T\"\nexe = 'C:\\t.exe'\nargs = [\"{1}\", \"{2:quote}\"]\n[[args_ext]]\next = [\"txt\", \"md\"]\nuse = \"external\"\nexternal_name = \"T\"\n[ui]\nrows = 9\nicons = false\n[ui.font]\nface = [\"Consolas\"]\nsize = 10.5\n[ui.window]\nborder_width = 2\nbackdrop = \"mica\"\n[ui.list.colors]\nbackground = \"#101010\"\n[[ui.row.line]]\nelements = [{ type = \"name\" }]\n";

    /// 変換の出力の全体: 表の順序、キーの順序、`# TODO:` の位置、引用、配列の表、先頭のコメント。
    #[test]
    fn the_whole_output_is_fixed() {
        let want = "# Furler settings, converted from the 0.1.x syntax by furler-inspect --migrate-config.\n\
            # Lines that start with \"# TODO:\" need your check.\n\
            \n\
            # note\n\
            \n\
            [indexes]\n\
            default = \"B\"\n\
            exclude = [\"x\"]\n\
            \n\
            [[indexes.index]]\n\
            name = \"B\"\n\
            \n\
            [[indexes.index.definition]]\n\
            dir = 'C:\\b'\n\
            match_target = \"path\"\n\
            \n\
            [[indexes.index]]\n\
            name = \"A\"\n\
            search_target = \"path\"\n\
            \n\
            [search]\n\
            regex_and = \"space\"\n\
            \n\
            [history]\n\
            enabled = false\n\
            \n\
            [hotkey]\n\
            keys = [\"C-A-i\"]\n\
            \n\
            # TODO: The key \"Ctrl+A\" directly under [keys] is not a key notation. It was moved to [keys.bindings] unchanged; check it.\n\
            [keys]\n\
            defaults = \"basic\"\n\
            \n\
            [keys.apps]\n\
            C-A-1 = \"T\"\n\
            \n\
            [keys.bindings]\n\
            C-z = \"block\"\n\
            \"Ctrl+A\" = \"quit\"\n\
            \n\
            [[launch.apps]]\n\
            name = \"T\"\n\
            exe = 'C:\\t.exe'\n\
            args = [\"{1:raw}\", \"{2}\"]\n\
            \n\
            [[launch.extensions]]\n\
            ext = [\"txt\", \"md\"]\n\
            methods = [\"T\"]\n\
            \n\
            [ui.backdrop]\n\
            type = \"mica\"\n\
            \n\
            [ui.font]\n\
            face = [\"Consolas\"]\n\
            size = 10.5\n\
            \n\
            [ui.icons]\n\
            enabled = false\n\
            \n\
            # TODO: background_opacity = 100 was added to keep the old look: in 0.1.x a background color made this area opaque; in 0.2 it does not. Remove it to show the backdrop through the color.\n\
            [ui.list]\n\
            background_opacity = 100\n\
            rows = 9\n\
            \n\
            [ui.list.colors]\n\
            background = \"#101010\"\n\
            \n\
            [[ui.list.line]]\n\
            elements = [{ type = \"name\" }]\n\
            \n\
            [ui.window]\n\
            border_width = 2\n";
        assert_eq!(convert(GOLDEN_OLD).unwrap().text, want);
    }

    #[test]
    fn floats_and_keys_are_written_so_that_they_read_back() {
        // 最上位の、配列とスカラーは、そのまま書く。
        let top = converted("x = [1, 2]\ny = 3\n");
        assert_eq!(
            top.get("x"),
            Some(&Value::Array(vec![Value::Integer(1), Value::Integer(2)]))
        );
        assert_eq!(top.get("y"), Some(&Value::Integer(3)));
        assert_eq!(float_text(1.0), "1.0");
        assert_eq!(float_text(-2.5), "-2.5");
        assert_eq!(float_text(1e300).parse::<f64>().unwrap(), 1e300);
        assert!(float_text(1e300).contains('.'));
        assert_eq!(float_text(f64::INFINITY), "inf");
        assert_eq!(float_text(f64::NEG_INFINITY), "-inf");
        assert_eq!(float_text(f64::NAN), "nan");
        assert_eq!(key_text("abc_DEF-1"), "abc_DEF-1");
        assert_eq!(key_text("a_b"), "a_b");
        assert_eq!(key_text("a-b"), "a-b");
        assert_eq!(key_text("a b"), "\"a b\"");
        assert_eq!(key_text("a+b"), "\"a+b\"");
        assert_eq!(key_text(""), "\"\"");
        assert_eq!(key_text("é"), "\"é\"");
    }

    /// 新しい構文の表（`[keys.bindings]`、`[keys.apps]`、`[ui.warnings]`、`[ui.backdrop]`）は、そのまま引き継ぐ。
    #[test]
    fn tables_in_the_new_syntax_are_kept() {
        let old = "[keys.bindings]\nC-z = \"block\"\n[keys.apps]\nC-A-1 = \"T\"\n[ui.warnings]\nunreadable = false\n[ui.backdrop]\ntype = \"mica\"\n";
        let new = converted(old);
        let old_t: Table = toml::from_str(old).unwrap();
        assert_eq!(new, old_t);
        // 旧い名前と混ざっても、両方が残る。
        let mixed =
            converted("[keys]\n\"C-n\" = \"move_down\"\n[keys.bindings]\nC-z = \"block\"\n");
        assert!(
            value_at(&mixed, "keys.bindings.C-n").is_some()
                && value_at(&mixed, "keys.bindings.C-z").is_some()
        );
        let mixed = converted("[keys.external]\n\"C-A-2\" = \"U\"\n[keys.apps]\nC-A-1 = \"T\"\n");
        assert!(
            value_at(&mixed, "keys.apps.C-A-1").is_some()
                && value_at(&mixed, "keys.apps.C-A-2").is_some()
        );
        let mixed = converted(
            "[ui]\nunreadable_warning_seconds = 5\n[ui.warnings]\nunreadable = false\n[ui.window]\nbackdrop = \"mica\"\n[ui.backdrop]\nbackground_opacity = 40\n",
        );
        assert!(
            value_at(&mixed, "ui.warnings.unreadable").is_some()
                && value_at(&mixed, "ui.warnings.unreadable_seconds").is_some()
        );
        assert!(
            value_at(&mixed, "ui.backdrop.type").is_some()
                && value_at(&mixed, "ui.backdrop.background_opacity").is_some()
        );
    }

    /// 名前つきの表の、書かれた位置を得られなかった名前は、辞書順で後ろに足す。
    #[test]
    fn named_indexes_without_a_known_position_follow_in_name_order() {
        let mut old: Table = toml::from_str("[index.Z]\n[index.B]\n[index.A]\n").unwrap();
        let mut new = Table::new();
        convert_indexes(
            &mut old,
            &mut new,
            &["Z".to_string(), "missing".to_string()],
        );
        let list = value_at(&new, "indexes.index")
            .and_then(Value::as_array)
            .unwrap();
        let names: Vec<&str> = list.iter().filter_map(|v| v["name"].as_str()).collect();
        assert_eq!(names, ["Z", "A", "B"]);
    }

    /// `external_name` が空の配列の外部は、変換できない。 背景色の指定は、入力ボックスだけ、一覧だけでも、見つける。
    #[test]
    fn empty_method_lists_and_every_background_area_are_detected() {
        let old = "[[args_ext]]\next = \"txt\"\nuse = \"external\"\nexternal_name = []\n";
        assert!(value_at(&converted(old), "launch.extensions").is_none());
        assert_eq!(todos(old).len(), 1);
        for area in ["input", "list", "status"] {
            let old = format!("[ui.{area}.colors]\nbackground = \"#101010\"\n");
            assert_eq!(todos(&old).len(), 1, "{area}");
        }
        assert_eq!(todos("[ui.colors]\nbackground = \"#101010\"\n").len(), 1);
    }

    /// 大きさの上限の境界（上限ちょうどは受け付け、1 バイトの超過は拒否する）と、入力と同じ出力先の拒否。
    #[test]
    fn the_size_limit_and_the_same_file_check_hold_at_the_boundary() {
        let dir = std::env::temp_dir().join(format!("furler-migrate-limit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, text: &str| {
            let p = dir.join(name);
            std::fs::write(&p, text).unwrap();
            p
        };
        // 上限ちょうど（20 バイト。 末尾の改行なし）。 最後の 1 バイトまで読まれたことを、出力の `z` で確かめる。
        let edge = write("edge.toml", &format!("#{}z", "b".repeat(18)));
        let over = write("over.toml", &format!("{}\n", "#".repeat(20)));
        let ok = run_migrate_limited(&edge, None, 20).unwrap();
        assert!(
            ok.stdout
                .unwrap()
                .contains(&format!("#{}z", "b".repeat(18)))
        );
        let err = run_migrate_limited(&over, None, 20).unwrap_err();
        assert!(err.contains("大きすぎる"), "{err}");
        assert_eq!(convert_limited(&"#".repeat(20), 20).map(|_| ()), Ok(()));
        assert_eq!(
            convert_limited(&"#".repeat(21), 20).map(|_| ()),
            Err(ConvertError::TooLarge)
        );
        // 同じファイルは、出力先にできない。 別のファイルは、できる。
        let err = run_migrate_limited(&edge, Some(&edge), 100).unwrap_err();
        assert!(err.contains("同じファイル"), "{err}");
        let out = dir.join("out.toml");
        assert_eq!(
            run_migrate_limited(&edge, Some(&out), 100).unwrap().stdout,
            None
        );
        assert!(out.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
