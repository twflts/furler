//! `furler-inspect --migrate-config` の試験（config-redesign のタスク 8.7。 要件 3.1〜3.3、3.8〜3.10）。
//! 実行ファイルを起動して、標準出力、出力先のファイル、終了コードを確かめる。

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

const OLD: &str = "default_index = \"A\"\n[[index]]\nname = \"A\"\n[[index.definition]]\ndir = 'C:\\a'\n[keys]\n\"C-z\" = \"none\"\n";

/// 試験ごとの作業ディレクトリ（終了で削除する）。
struct Work(PathBuf);

impl Work {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "furler-migrate-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("a work directory");
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let p = self.path(name);
        std::fs::write(&p, text).expect("write");
        p
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(args: &[&Path]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_furler-inspect"))
        .args(args)
        .output()
        .expect("runs")
}

fn migrate(input: &Path, extra: &[&Path]) -> Output {
    let flag = Path::new("--migrate-config");
    let mut args = vec![flag, input];
    args.extend_from_slice(extra);
    run(&args)
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn the_conversion_goes_to_standard_output_and_leaves_the_input_unchanged() {
    let w = Work::new();
    let input = w.write("old.toml", OLD);
    let o = migrate(&input, &[]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let text = String::from_utf8(o.stdout).expect("UTF-8");
    assert!(
        text.contains("[[indexes.index]]") && text.contains("block"),
        "{text}"
    );
    assert_eq!(std::fs::read_to_string(&input).unwrap(), OLD, "3.3");
}

#[test]
fn out_writes_a_new_file_and_prints_nothing_to_standard_output() {
    let w = Work::new();
    let input = w.write("old.toml", OLD);
    let out = w.path("new.toml");
    let o = migrate(&input, &[Path::new("--out"), &out]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(o.stdout.is_empty());
    let text = std::fs::read_to_string(&out).expect("the output");
    assert!(text.contains("[[indexes.index]]"));
    assert_eq!(std::fs::read_to_string(&input).unwrap(), OLD);
}

#[test]
fn an_existing_output_is_refused_and_left_untouched() {
    let w = Work::new();
    let input = w.write("old.toml", OLD);
    let out = w.write("exists.toml", "keep me\n");
    let o = migrate(&input, &[Path::new("--out"), &out]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("既に存在"), "{}", stderr(&o));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "keep me\n");
}

#[test]
fn the_input_itself_cannot_be_the_output() {
    let w = Work::new();
    let input = w.write("old.toml", OLD);
    let o = migrate(&input, &[Path::new("--out"), &input]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(std::fs::read_to_string(&input).unwrap(), OLD);
}

#[test]
fn an_output_in_a_missing_directory_fails_without_leaving_a_file() {
    let w = Work::new();
    let input = w.write("old.toml", OLD);
    let out = w.path("no_such_dir/new.toml");
    let o = migrate(&input, &[Path::new("--out"), &out]);
    assert_eq!(o.status.code(), Some(1));
    assert!(!out.exists());
    assert!(!w.path("no_such_dir").exists(), "no directory is created");
}

#[test]
fn a_syntax_error_names_the_line_and_exits_with_1() {
    let w = Work::new();
    let input = w.write("old.toml", "a = 1\n\nb = \n");
    let out = w.path("new.toml");
    let o = migrate(&input, &[Path::new("--out"), &out]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("行目"), "{}", stderr(&o));
    assert!(!out.exists(), "nothing is written");
}

#[test]
fn a_file_over_one_mebibyte_is_refused_and_exactly_one_mebibyte_is_accepted() {
    let w = Work::new();
    let big = w.write("big.toml", &"#".repeat(1024 * 1024 + 1));
    let o = migrate(&big, &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("大きすぎる"), "{}", stderr(&o));
    assert!(o.stdout.is_empty());
    let edge = w.write("edge.toml", &"#".repeat(1024 * 1024));
    assert_eq!(migrate(&edge, &[]).status.code(), Some(0));
}

#[test]
fn a_missing_input_exits_with_1_and_a_non_utf8_input_is_refused() {
    let w = Work::new();
    let o = migrate(&w.path("missing.toml"), &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("開けない"), "{}", stderr(&o));
    let bad = w.path("sjis.toml");
    std::fs::write(&bad, [0x82u8, 0xA0]).unwrap();
    let o = migrate(&bad, &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("UTF-8"));
}

#[test]
fn usage_errors_exit_with_2() {
    let w = Work::new();
    let input = w.write("old.toml", OLD);
    let flag = Path::new("--migrate-config");
    // 値がない、ファイルの指定との併用、表示のオプションとの併用。
    assert_eq!(run(&[flag]).status.code(), Some(2));
    assert_eq!(run(&[flag, &input, &input]).status.code(), Some(2));
    assert_eq!(
        run(&[flag, &input, Path::new("--list")]).status.code(),
        Some(2)
    );
}

#[test]
fn todos_are_counted_on_standard_error() {
    let w = Work::new();
    let input = w.write("old.toml", "[[args_ext]]\next = \"txt\"\n");
    let o = migrate(&input, &[]);
    assert_eq!(o.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&o.stdout).contains("# TODO:"));
    assert!(stderr(&o).contains("1 件"), "{}", stderr(&o));
}
