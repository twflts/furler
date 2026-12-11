//! 簡易なコマンド行の解析。`--key value` と `--flag` と位置引数。

use std::collections::HashMap;

/// 解析済みの引数。
pub struct Args {
    pub positional: Vec<String>,
    options: HashMap<String, String>,
}

impl Args {
    /// 引数の列を解析する。`--key` の次が `--` で始まらなければ、その値を持つ。
    pub fn parse(raw: Vec<String>) -> Self {
        let mut positional = Vec::new();
        let mut options = HashMap::new();
        let mut iter = raw.into_iter().peekable();
        while let Some(arg) = iter.next() {
            if let Some(key) = arg.strip_prefix("--") {
                let value = match iter.peek() {
                    Some(next) if !next.starts_with("--") => iter.next().unwrap_or_default(),
                    _ => String::new(),
                };
                options.insert(key.to_string(), value);
            } else {
                positional.push(arg);
            }
        }
        Self { positional, options }
    }

    /// オプションの値。
    pub fn get(&self, key: &str) -> Option<&str> {
        self.options.get(key).map(String::as_str)
    }

    /// 数値のオプション。
    pub fn usize(&self, key: &str, default: usize) -> usize {
        self.get(key).and_then(|v| v.replace('_', "").parse().ok()).unwrap_or(default)
    }

    /// 区切りの列のオプション。
    pub fn list(&self, key: &str, default: &[&str]) -> Vec<String> {
        match self.get(key) {
            Some(v) if !v.is_empty() => v.split(',').map(|s| s.trim().to_string()).collect(),
            _ => default.iter().map(|s| s.to_string()).collect(),
        }
    }
}
