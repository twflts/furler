//! 合成データの生成。乱数の種を固定し、同じ入力から同じ結果を得る。

use std::collections::HashMap;
use std::path::Path;

/// 親を持たないディレクトリの親の番号。
pub const NO_PARENT: u32 = u32::MAX;

const ENGLISH_WORDS: &[&str] = &[
    "report", "invoice", "budget", "meeting", "notes", "draft", "final", "backup",
    "photo", "image", "screenshot", "document", "project", "design", "build", "release",
    "config", "setup", "install", "update", "readme", "license", "changelog", "index",
    "main", "test", "debug", "release", "data", "export", "import", "archive",
    "chrome", "firefox", "notepad", "calculator", "terminal", "editor", "viewer", "player",
    "music", "video", "movie", "song", "album", "holiday", "family", "travel",
    "work", "school", "home", "office", "client", "server", "database", "network",
    "Windows", "Program", "Microsoft", "Google", "Adobe", "Visual", "Studio", "Code",
    "node_modules", "target", "src", "lib", "bin", "assets", "images", "scripts",
    "fire", "firewall", "firefly", "fireplace", "fib", "file", "filter", "final2",
];

const JAPANESE_WORDS: &[&str] = &[
    "報告書", "議事録", "見積書", "請求書", "スクリーンショット", "ダウンロード", "設定",
    "テスト", "資料", "写真", "音楽", "動画", "仕様書", "設計書", "月次", "年次",
    "ひらがな", "カタカナ", "電卓", "メモ帳", "ブラウザ", "エクスプローラー",
    "𠮷野家", "会議", "出張", "領収書", "契約書", "マニュアル", "バックアップ", "新規",
    "ファイル", "フォルダー", "デスクトップ", "プロジェクト", "ＡＢＣ", "全角ＡＢＣ",
];

const DEFAULT_EXTENSIONS: &[(&str, u32)] = &[
    ("lnk", 10), ("exe", 3), ("txt", 10), ("pdf", 8), ("docx", 6), ("xlsx", 5),
    ("jpg", 12), ("png", 10), ("md", 6), ("rs", 3), ("js", 8), ("json", 6),
    ("html", 4), ("dll", 8), ("py", 4), ("zip", 2), ("mp3", 2), ("log", 3), ("cs", 2),
];

const COMMON_NAMES: &[&str] = &[
    "index.html", "README.md", "icon.png", "package.json", "main.rs", "Cargo.toml",
    "desktop.ini", "Thumbs.db", ".gitignore", "LICENSE", "setup.exe", "config.json",
];

/// 擬似乱数（xorshift64*）。
pub struct Rng(u64);

impl Rng {
    /// 種から作る。0 は内部で置き換える。
    pub fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed })
    }

    /// 次の 64 ビットの値を返す。
    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// 0 以上 n 未満の値を返す。n は 1 以上。
    pub fn below(&mut self, n: u32) -> u32 {
        ((self.next_u64() >> 32) * u64::from(n) >> 32) as u32
    }

    /// 千分率で真を返す。
    pub fn chance(&mut self, per_mille: u32) -> bool {
        self.below(1000) < per_mille
    }
}

/// 名前の分布を決める値。`scanstat` の出力で置き換えられる。
#[derive(Clone, Debug)]
pub struct Profile {
    pub japanese_per_mille: u32,
    pub avg_files_per_dir: u32,
    pub max_depth: u32,
    pub duplicate_name_per_mille: u32,
    pub extensions: Vec<(String, u32)>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            japanese_per_mille: 250,
            avg_files_per_dir: 20,
            max_depth: 8,
            duplicate_name_per_mille: 60,
            extensions: DEFAULT_EXTENSIONS.iter().map(|(e, w)| (e.to_string(), *w)).collect(),
        }
    }
}

impl Profile {
    /// `key=value` 形式のファイルから読む。未知のキーは無視する。
    ///
    /// Args:
    ///     path: `poc-bench scanstat --profile` が出力したファイル。
    pub fn load(path: &Path) -> std::io::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        let mut profile = Self::default();
        let mut exts: HashMap<String, u32> = HashMap::new();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "japanese_per_mille" => profile.japanese_per_mille = value.parse().unwrap_or(250),
                "avg_files_per_dir" => profile.avg_files_per_dir = value.parse().unwrap_or(20),
                "max_depth" => profile.max_depth = value.parse().unwrap_or(8),
                k if k.starts_with("ext.") => {
                    if let Ok(w) = value.parse::<u32>() {
                        exts.insert(k[4..].to_string(), w.max(1));
                    }
                }
                _ => {}
            }
        }
        if !exts.is_empty() {
            let mut list: Vec<_> = exts.into_iter().collect();
            list.sort();
            profile.extensions = list;
        }
        Ok(profile)
    }
}

/// ディレクトリの記録。
#[derive(Clone, Debug)]
pub struct DirRec {
    pub parent: u32,
    pub name: String,
}

/// ファイルの記録。
#[derive(Clone, Debug)]
pub struct FileRec {
    pub dir: u32,
    pub name: String,
}

/// 合成したファイルとディレクトリの集合。
pub struct Corpus {
    pub dirs: Vec<DirRec>,
    pub files: Vec<FileRec>,
}

impl Corpus {
    /// 合成データを作る。
    ///
    /// Args:
    ///     count: ファイル数。
    ///     profile: 名前の分布。
    ///     seed: 乱数の種。
    pub fn generate(count: usize, profile: &Profile, seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let dir_count = (count / profile.avg_files_per_dir.max(1) as usize).max(1);
        let mut dirs = vec![DirRec { parent: NO_PARENT, name: "C:\\Data".to_string() }];
        let mut depth = vec![0u32];
        for _ in 1..dir_count {
            let parent = loop {
                let span = dirs.len() as u32;
                // 新しいディレクトリほど親になりやすくし、深い木を作る。
                let a = rng.below(span);
                let b = rng.below(span);
                let candidate = a.max(b) as usize;
                if depth[candidate] < profile.max_depth {
                    break candidate;
                }
            };
            depth.push(depth[parent] + 1);
            let name = dir_name(&mut rng);
            dirs.push(DirRec { parent: parent as u32, name });
        }
        let total_weight: u32 = profile.extensions.iter().map(|(_, w)| *w).sum::<u32>().max(1);
        let mut files = Vec::with_capacity(count);
        let span = dirs.len() as u32;
        for _ in 0..count {
            let dir = if rng.chance(300) {
                rng.below(span) * rng.below(span) / span.max(1)
            } else {
                rng.below(span)
            };
            let name = file_name(&mut rng, profile, total_weight);
            files.push(FileRec { dir, name });
        }
        Self { dirs, files }
    }

    /// ディレクトリの絶対パスを組み立てる。
    pub fn dir_path(&self, mut id: u32) -> String {
        let mut parts = Vec::new();
        while id != NO_PARENT {
            parts.push(self.dirs[id as usize].name.as_str());
            id = self.dirs[id as usize].parent;
        }
        parts.reverse();
        parts.join("\\")
    }

    /// 名前の合計バイト数（UTF-8）。
    pub fn name_bytes(&self) -> usize {
        self.files.iter().map(|f| f.name.len()).sum()
    }
}

/// ディレクトリ名を作る。
fn dir_name(rng: &mut Rng) -> String {
    if rng.chance(200) {
        let word = JAPANESE_WORDS[rng.below(JAPANESE_WORDS.len() as u32) as usize];
        return word.to_string();
    }
    let word = ENGLISH_WORDS[rng.below(ENGLISH_WORDS.len() as u32) as usize];
    if rng.chance(300) {
        format!("{word}{}", rng.below(100))
    } else {
        word.to_string()
    }
}

/// ファイル名を作る。
fn file_name(rng: &mut Rng, profile: &Profile, total_weight: u32) -> String {
    if rng.chance(profile.duplicate_name_per_mille) {
        return COMMON_NAMES[rng.below(COMMON_NAMES.len() as u32) as usize].to_string();
    }
    let mut roll = rng.below(total_weight);
    let mut extension = profile.extensions[0].0.as_str();
    for (ext, weight) in &profile.extensions {
        if roll < *weight {
            extension = ext;
            break;
        }
        roll -= weight;
    }
    let stem = if rng.chance(profile.japanese_per_mille) {
        let a = JAPANESE_WORDS[rng.below(JAPANESE_WORDS.len() as u32) as usize];
        if rng.chance(400) {
            let b = JAPANESE_WORDS[rng.below(JAPANESE_WORDS.len() as u32) as usize];
            format!("{a}_{b}")
        } else {
            a.to_string()
        }
    } else {
        let a = ENGLISH_WORDS[rng.below(ENGLISH_WORDS.len() as u32) as usize];
        let mut s = if rng.chance(300) { capitalize(a) } else { a.to_string() };
        if rng.chance(500) {
            let b = ENGLISH_WORDS[rng.below(ENGLISH_WORDS.len() as u32) as usize];
            s = format!("{s}_{b}");
        }
        if rng.chance(400) {
            s = format!("{s}_{:04}", rng.below(10_000));
        }
        s
    };
    format!("{stem}.{extension}")
}

/// 先頭の英字を大文字にする。
fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}
