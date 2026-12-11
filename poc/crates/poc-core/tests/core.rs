//! poc-core の自動テスト（PoC-01〜05 の検証の土台）。

use poc_core::display::{display_cases, run_case, DisplayOptions, MarkStyle, ZwjPolicy};
use poc_core::index::{ArenaIndex, CaseMode, PathMode, Terms, Utf16Index};
use poc_core::keys::{key_cases, parse_key};
use poc_core::pattern::{evaluate, semantic_cases};
use poc_core::snapshot::{
    read_snapshot, write_snapshot, Codec, Layout, Limits, SnapshotError,
};
use poc_core::synth::{Corpus, Profile};

fn small_corpus() -> Corpus {
    Corpus::generate(20_000, &Profile::default(), 7)
}

#[test]
fn semantic_cases_match_expectations() {
    let failures: Vec<String> = semantic_cases()
        .iter()
        .filter_map(|c| {
            let actual = evaluate(c);
            (actual != c.expect).then(|| format!("{} {:?} {:?} => {:?} (期待 {:?})", c.id, c.query, c.name, actual, c.expect))
        })
        .collect();
    assert!(failures.is_empty(), "不一致: {failures:#?}");
}

#[test]
fn display_cases_pass_for_default_options() {
    let options = DisplayOptions::default();
    let failures: Vec<String> = display_cases()
        .iter()
        .filter_map(|c| {
            let f = run_case(c, &options);
            (!f.is_empty()).then(|| format!("{}: {f:?}", c.id))
        })
        .collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn display_name_style_uses_names() {
    let options = DisplayOptions { zwj: ZwjPolicy::EmojiAware, style: MarkStyle::Name };
    let r = poc_core::display::render("a\u{202E}b.exe", &options);
    assert!(r.text().contains("‹RLO›"));
}

#[test]
fn key_cases_parse_as_expected() {
    for case in key_cases() {
        let actual = parse_key(case.input).ok().map(|k| k.canonical());
        assert_eq!(actual.as_deref(), case.expect, "入力 {:?}", case.input);
    }
}

#[test]
fn index_variants_return_identical_results() {
    let corpus = small_corpus();
    let a = ArenaIndex::build(&corpus, CaseMode::FoldOnTheFly, PathMode::NameOnly);
    let b = ArenaIndex::build(&corpus, CaseMode::LoweredCopy, PathMode::NameOnly);
    let c = Utf16Index::build(&corpus);
    for query in ["a", "fire", "FIRE", "あ", "報告書", "re po", "report 2024", "zzzzqq", "exe", "𠮷", ""] {
        let terms = Terms::parse(query);
        let ra = a.search_names(&terms, 1);
        assert_eq!(ra, b.search_names(&terms, 1), "A と B: {query:?}");
        assert_eq!(ra, c.search_names(&terms, 1), "A と C: {query:?}");
        assert_eq!(ra, a.search_names(&terms, 4), "スレッド数: {query:?}");
        let reference: Vec<u32> = corpus
            .files
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                let lower = f.name.to_ascii_lowercase();
                query.split(' ').filter(|t| !t.is_empty()).all(|t| lower.contains(&t.to_ascii_lowercase()))
            })
            .map(|(i, _)| i as u32)
            .collect();
        assert_eq!(ra, reference, "全件比較: {query:?}");
    }
}

#[test]
fn path_modes_return_identical_results() {
    let corpus = small_corpus();
    let p1 = ArenaIndex::build(&corpus, CaseMode::LoweredCopy, PathMode::FullPathArena);
    let p2 = ArenaIndex::build(&corpus, CaseMode::FoldOnTheFly, PathMode::DirTable);
    for query in ["data\\", "users", "fire doc", "program files", "zzzz"] {
        let terms = Terms::parse(query);
        let r1 = p1.search_paths(&terms, 1);
        assert_eq!(r1, p2.search_paths(&terms, 1), "P1 と P2: {query:?}");
        let reference: Vec<u32> = corpus
            .files
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                let full = format!("{}\\{}", corpus.dir_path(f.dir), f.name).to_ascii_lowercase();
                query.split(' ').filter(|t| !t.is_empty()).all(|t| full.contains(&t.to_ascii_lowercase()))
            })
            .map(|(i, _)| i as u32)
            .collect();
        assert_eq!(r1, reference, "全件比較: {query:?}");
    }
}

#[test]
fn refine_equals_full_search() {
    let corpus = small_corpus();
    let index = ArenaIndex::build(&corpus, CaseMode::LoweredCopy, PathMode::NameOnly);
    let first = index.search_names(&Terms::parse("fi"), 1);
    let narrowed = index.refine_names(&first, &Terms::parse("fire"));
    assert_eq!(narrowed, index.search_names(&Terms::parse("fire"), 1));
}

#[test]
fn updates_are_reflected() {
    let corpus = small_corpus();
    let mut index = ArenaIndex::build(&corpus, CaseMode::LoweredCopy, PathMode::FullPathArena);
    let id = index.add_file(3, "ZzUniqueName.txt");
    assert_eq!(index.search_names(&Terms::parse("zzunique"), 1), vec![id]);
    assert_eq!(index.search_paths(&Terms::parse("zzunique"), 1), vec![id]);
    index.delete_file(id);
    assert!(index.search_names(&Terms::parse("zzunique"), 1).is_empty());
    let dir = index.largest_subtree_dir();
    index.rename_dir(dir, "RenamedDirXyz");
    let hits = index.search_paths(&Terms::parse("renameddirxyz"), 1);
    assert_eq!(hits.len(), index.files_under(dir));
}

#[test]
fn snapshot_roundtrip_all_codecs_and_layouts() {
    let corpus = small_corpus();
    let limits = Limits { max_raw: 1 << 30, max_items: 1 << 26, max_name_len: 4096 };
    for layout in [Layout::Flat, Layout::DirTable] {
        for codec in [Codec::Raw, Codec::Ruzstd, Codec::Lz4, Codec::Deflate] {
            let bytes = write_snapshot(&corpus, layout, codec);
            let decoded = read_snapshot(&bytes, &limits).unwrap_or_else(|e| panic!("{layout:?} {codec:?}: {e:?}"));
            assert_eq!(decoded.items, corpus.files.len());
            if let Some(restored) = decoded.corpus {
                assert_eq!(restored.files.len(), corpus.files.len());
                assert_eq!(restored.files[100].name, corpus.files[100].name);
                assert_eq!(restored.dirs[5].name, corpus.dirs[5].name);
            }
        }
    }
}

#[test]
fn snapshot_rejects_damage_without_panic() {
    let corpus = small_corpus();
    let limits = Limits { max_raw: 1 << 30, max_items: 1 << 26, max_name_len: 4096 };
    let good = write_snapshot(&corpus, Layout::DirTable, Codec::Ruzstd);
    assert!(read_snapshot(&good[..good.len() / 2], &limits).is_err());
    assert_eq!(read_snapshot(&[], &limits).err(), Some(SnapshotError::Truncated));
    let mut bad_magic = good.clone();
    bad_magic[0] = b'X';
    assert_eq!(read_snapshot(&bad_magic, &limits).err(), Some(SnapshotError::BadMagic));
    let mut huge = good.clone();
    huge[16..24].copy_from_slice(&u64::MAX.to_le_bytes());
    assert_eq!(read_snapshot(&huge, &limits).err(), Some(SnapshotError::TooLarge));
    let mut flipped = good.clone();
    let mid = flipped.len() / 2;
    flipped[mid] ^= 0xFF;
    assert!(read_snapshot(&flipped, &limits).is_err());
}
