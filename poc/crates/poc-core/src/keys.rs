//! キー表記の解析と、割り当ての衝突の検出（PoC-05）。

use std::collections::BTreeMap;

const CTRL: u8 = 1;
const ALT: u8 = 2;
const SHIFT: u8 = 4;
const WIN: u8 = 8;

/// キーの指定。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct KeySpec {
    pub mods: u8,
    pub key: String,
}

impl KeySpec {
    /// 正規化した表記（修飾キーの順序を固定する）。
    pub fn canonical(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        for (bit, name) in [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift"), (WIN, "Win")] {
            if self.mods & bit != 0 {
                parts.push(name);
            }
        }
        parts.push(&self.key);
        parts.join("+")
    }
}

/// 解析の失敗。
#[derive(Debug, PartialEq, Eq)]
pub enum KeyError {
    Empty,
    UnknownKey(String),
    UnknownModifier(String),
    DuplicateModifier(String),
    MissingKey,
}

fn canonical_key(name: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    let fixed = match lower.as_str() {
        "enter" | "return" => "Enter",
        "esc" | "escape" => "Esc",
        "space" | "spacebar" => "Space",
        "tab" => "Tab",
        "backspace" | "bs" => "Backspace",
        "delete" | "del" => "Delete",
        "insert" | "ins" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "pgup" => "PageUp",
        "pagedown" | "pgdn" => "PageDown",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        "capslock" => "CapsLock",
        "plus" => "Plus",
        "minus" => "Minus",
        "comma" => "Comma",
        "period" => "Period",
        _ => "",
    };
    if !fixed.is_empty() {
        return Some(fixed.to_string());
    }
    if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(name.to_ascii_uppercase());
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|d| d.parse::<u8>().ok()) {
        if (1..=24).contains(&n) {
            return Some(format!("F{n}"));
        }
    }
    None
}

/// キー表記を解析する。
///
/// Args:
///     input: `Ctrl+Shift+K` のような表記。大文字小文字と `+` の前後の空白は問わない。
pub fn parse_key(input: &str) -> Result<KeySpec, KeyError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(KeyError::Empty);
    }
    let parts: Vec<&str> = trimmed.split('+').map(str::trim).collect();
    let (key_part, mod_parts) = parts.split_last().ok_or(KeyError::Empty)?;
    if key_part.is_empty() {
        return Err(KeyError::MissingKey);
    }
    let mut mods = 0u8;
    for m in mod_parts {
        let bit = match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => CTRL,
            "alt" => ALT,
            "shift" => SHIFT,
            "win" | "super" => WIN,
            _ => return Err(KeyError::UnknownModifier((*m).to_string())),
        };
        if mods & bit != 0 {
            return Err(KeyError::DuplicateModifier((*m).to_string()));
        }
        mods |= bit;
    }
    let key = canonical_key(key_part).ok_or_else(|| KeyError::UnknownKey((*key_part).to_string()))?;
    Ok(KeySpec { mods, key })
}

/// キー表記の事例。期待が None なら、解析の失敗を期待する。
pub struct KeyCase {
    pub input: &'static str,
    pub expect: Option<&'static str>,
}

/// キー表記の事例の一覧。
pub fn key_cases() -> Vec<KeyCase> {
    let c = |input, expect| KeyCase { input, expect };
    vec![
        c("Enter", Some("Enter")), c("enter", Some("Enter")), c("Return", Some("Enter")),
        c("Esc", Some("Esc")), c("Escape", Some("Esc")), c("Space", Some("Space")),
        c("Ctrl+K", Some("Ctrl+K")), c("ctrl+k", Some("Ctrl+K")), c("Ctrl + K", Some("Ctrl+K")),
        c("Control+K", Some("Ctrl+K")), c("Shift+Ctrl+K", Some("Ctrl+Shift+K")),
        c("Alt+Ctrl+Shift+K", Some("Ctrl+Alt+Shift+K")), c("Win+Space", Some("Win+Space")),
        c("Super+L", Some("Win+L")), c("Alt+Down", Some("Alt+Down")), c("PgUp", Some("PageUp")),
        c("PageDown", Some("PageDown")), c("Ctrl+Home", Some("Ctrl+Home")), c("F1", Some("F1")),
        c("f12", Some("F12")), c("F24", Some("F24")), c("F25", None), c("F0", None),
        c("CapsLock", Some("CapsLock")), c("capslock", Some("CapsLock")),
        c("Ctrl+Plus", Some("Ctrl+Plus")), c("Ctrl++", None), c("Ctrl+", None), c("+", None),
        c("", None), c("   ", None), c("Ctrl+Ctrl+K", None), c("Ctrl+Meta+K", None),
        c("Ctrl+ＫＫ", None), c("Ctrl+Ｋ", None), c("Ctrl+あ", None), c("Hyper+K", None),
        c("Ctrl+Alt+Space", Some("Ctrl+Alt+Space")), c("Alt+Space", Some("Alt+Space")),
        c("Tab", Some("Tab")), c("Shift+Tab", Some("Shift+Tab")), c("Ctrl+1", Some("Ctrl+1")),
        c("Ctrl+9", Some("Ctrl+9")), c("Ctrl+Z", Some("Ctrl+Z")), c("Delete", Some("Delete")),
        c("Del", Some("Delete")), c("Ctrl+Backspace", Some("Ctrl+Backspace")),
        c("Ctrl+Shift+", None), c("Ctrl,K", None), c("Ctrl-K", None), c("K+Ctrl", None),
        c("Ctrl+Enter", Some("Ctrl+Enter")), c("Insert", Some("Insert")),
        c("Ctrl+Comma", Some("Ctrl+Comma")), c("Ctrl+;", None), c("ctrl+shift+f5", Some("Ctrl+Shift+F5")),
    ]
}

/// 衝突の記録。
#[derive(Debug, PartialEq, Eq)]
pub struct Conflict {
    pub key: String,
    pub functions: Vec<String>,
}

/// 割り当て（機能名からキー表記の列）の衝突を検出する。
pub fn detect_conflicts(bindings: &BTreeMap<String, Vec<KeySpec>>) -> Vec<Conflict> {
    let mut by_key: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (function, keys) in bindings {
        for key in keys {
            let list = by_key.entry(key.canonical()).or_default();
            if !list.contains(function) {
                list.push(function.clone());
            }
        }
    }
    by_key
        .into_iter()
        .filter(|(_, f)| f.len() > 1)
        .map(|(key, functions)| Conflict { key, functions })
        .collect()
}

/// 設定の割り当てを検証し、最終の割り当てと警告を返す。
///
/// 規則（`keybindings-modes/2`）: 表記が不正な割り当ては、その機能だけ既定に戻す。
/// 衝突があれば、割り当て全体を既定に戻す。
pub fn resolve(
    configured: &BTreeMap<String, Vec<String>>,
    defaults: &BTreeMap<String, Vec<KeySpec>>,
) -> (BTreeMap<String, Vec<KeySpec>>, Vec<String>) {
    let mut warnings = Vec::new();
    let mut result = defaults.clone();
    for (function, keys) in configured {
        if !defaults.contains_key(function) {
            warnings.push(format!("未知の機能名: {function}"));
            continue;
        }
        let parsed: Result<Vec<KeySpec>, KeyError> = keys.iter().map(|k| parse_key(k)).collect();
        match parsed {
            Ok(list) => {
                result.insert(function.clone(), list);
            }
            Err(e) => warnings.push(format!("{function}: 表記が不正 ({e:?})。既定を使う")),
        }
    }
    let conflicts = detect_conflicts(&result);
    if !conflicts.is_empty() {
        for c in &conflicts {
            warnings.push(format!("衝突: {} ({})", c.key, c.functions.join(", ")));
        }
        warnings.push("割り当て全体を既定に戻す".to_string());
        return (defaults.clone(), warnings);
    }
    (result, warnings)
}
