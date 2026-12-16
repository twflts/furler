//! 絞り込みと検索のワーカーの試験（T-refine、T-engine。 `search/1.7`、`2.8`、`3.5`、`4.4`、`5.1`、`5.2`）。

use super::config::{RegexAnd, SearchConfig};
use super::engine::{SearchEngine, SearchOutcome, SearchRequest, Searcher, describe};
use super::mode::Mode;
use super::query::QueryError;
use super::rank::NoHistory;
use crate::common::diag::DiagBag;
use crate::index::config::{IndexConfig, IndexConfigSet, SearchTarget};
use crate::index::event::{Attrs, ChangeEvent, EntryKind, EventPath};
use crate::index::memtree::MemTree;
use crate::index::set::IndexSet;
use crate::rules::definition::{Definition, MatchTarget, Options};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn def() -> Definition {
    Definition::new(
        "C:\\r".to_string(),
        MatchTarget::Name,
        vec![],
        vec![],
        Options::default(),
        "A definition 1".to_string(),
    )
}

fn make_set(target: SearchTarget, files: &[String]) -> (Arc<IndexSet>, MemTree) {
    let set = IndexSet::new(&IndexConfigSet {
        indexes: vec![
            IndexConfig {
                name: "A".into(),
                search_target: target,
                definitions: vec![def()],
            },
            IndexConfig {
                name: "B".into(),
                search_target: SearchTarget::Name,
                definitions: vec![def()],
            },
        ],
        default: 0,
    });
    let mut tree = MemTree::new();
    for f in files {
        tree.file(f);
    }
    let mut bag = DiagBag::new();
    set.populate(0, &mut tree.clone(), &mut bag);
    set.populate(1, &mut tree.clone(), &mut bag);
    (Arc::new(set), tree)
}

fn req(seq: u64, index: usize, mode: Mode, raw: &str) -> SearchRequest {
    SearchRequest {
        seq,
        index,
        mode,
        raw: raw.to_string(),
        kind: super::mode::KindFilter::All,
    }
}

fn done(o: Option<SearchOutcome>) -> super::engine::ResultSet {
    match o {
        Some(SearchOutcome::Done(r)) => r,
        other => panic!("{other:?}"),
    }
}

fn run(s: &mut Searcher, set: &IndexSet, r: &SearchRequest) -> Option<SearchOutcome> {
    s.run(set, &NoHistory, r, &AtomicBool::new(false))
}

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        usize::try_from(self.0 >> 33).unwrap() % n
    }
}

fn random_files(rng: &mut Rng, n: usize) -> Vec<String> {
    let parts = ["a", "b", "ab", "ba", "x", "xy", "Q", "あ", "_"];
    (0..n)
        .map(|_| {
            let name: String = (0..1 + rng.next(5))
                .map(|_| parts[rng.next(parts.len())])
                .collect();
            format!("C:\\r\\d{}\\{name}", rng.next(5))
        })
        .collect()
}

/// 任意の語の列（追加、伸長、削除、モードの変更）で、絞り込みの結果が、全体の検索の結果と一致する。
#[test]
fn search_5_1_refined_results_equal_full_search_for_random_query_sequences() {
    let mut rng = Rng(777);
    let mut refined_total = 0;
    for round in 0..30 {
        let target = if round % 3 == 0 {
            SearchTarget::Path
        } else {
            SearchTarget::Name
        };
        let files = random_files(&mut rng, 150);
        let (set, mut tree) = make_set(target, &files);
        let cfg = SearchConfig {
            regex_and: if round % 2 == 0 {
                RegexAnd::Space
            } else {
                RegexAnd::Off
            },
            ..SearchConfig::default()
        };
        let mut refined = Searcher::new(cfg.clone());
        let mut seq = 0;
        let mut text = String::new();
        for step in 0..40 {
            // 入力の操作: 1 文字の追加、語の追加、末尾の削除、全消去。
            match rng.next(6) {
                0..=2 => text.push_str(["a", "b", "x", "ab", "あ", "*"][rng.next(6)]),
                3 => text.push(' '),
                4 => {
                    text.pop();
                }
                _ => text.clear(),
            }
            // ときどき、インデックスを更新する（追加と削除）。
            if step % 7 == 6 {
                let name = format!(
                    "C:\\r\\d{}\\{}",
                    rng.next(5),
                    ["a", "ab", "xb"][rng.next(3)].to_string() + &step.to_string()
                );
                tree.file(&name);
                let ev = ChangeEvent::Added {
                    path: EventPath::new(name),
                    kind: Some(EntryKind::File),
                    attrs: Attrs::default(),
                };
                set.apply(&[ev], &mut tree.clone(), &mut DiagBag::new());
                if let Some(victim) = files.get(rng.next(files.len())) {
                    set.apply(
                        &[ChangeEvent::Removed {
                            path: EventPath::new(victim.clone()),
                        }],
                        &mut tree.clone(),
                        &mut DiagBag::new(),
                    );
                }
            }
            let mode = Mode::default_order()[rng.next(3)];
            seq += 1;
            let r = req(seq, 0, mode, &text);
            let got = run(&mut refined, &set, &r);
            let want = run(&mut Searcher::new(cfg.clone()), &set, &r);
            assert_eq!(
                got, want,
                "round {round} step {step} mode {mode:?} text {text:?}"
            );
        }
        refined_total += refined.refined_runs();
    }
    assert!(
        refined_total > 100,
        "絞り込みの経路が、十分に使われている: {refined_total}"
    );
}

/// 前回が空の検索語のときは、絞り込まずに全体を走査する（候補が全項目で、全体の走査のほうが速いため）。
/// 空でない検索語の続きは、これまでどおり絞り込む。
#[test]
fn search_5_1_a_search_after_an_empty_query_scans_everything() {
    let files: Vec<String> = vec!["C:\\r\\apple".into(), "C:\\r\\banana".into()];
    let (set, _) = make_set(SearchTarget::Name, &files);
    for (mode, first, second) in [
        (Mode::Substring, "an", "ana"),
        (Mode::Wildcard, "*an*", "*an* *a"),
    ] {
        let mut s = Searcher::new(SearchConfig::default());
        let empty = done(run(&mut s, &set, &req(1, 0, mode, "")));
        let a = done(run(&mut s, &set, &req(2, 0, mode, first)));
        assert_eq!(
            (empty.total, a.total, s.refined_runs()),
            (2, 1, 0),
            "{mode:?}"
        );
        let b = done(run(&mut s, &set, &req(3, 0, mode, second)));
        assert_eq!((b.total, s.refined_runs()), (1, 1), "{mode:?}");
    }
}

#[test]
fn search_5_1_a_changed_epoch_or_mode_disables_refinement_but_results_stay_correct() {
    let files: Vec<String> = (0..50).map(|i| format!("C:\\r\\file{i}.txt")).collect();
    let (set, tree) = make_set(SearchTarget::Name, &files);
    let mut s = Searcher::new(SearchConfig::default());
    let a = done(run(&mut s, &set, &req(1, 0, Mode::Substring, "file")));
    assert_eq!(a.total, 50);
    // インデックスを再構築する（版が進む）。
    let mut bag = DiagBag::new();
    let mut t2 = tree.clone();
    t2.remove("C:\\r\\file0.txt");
    set.rebuild(0, &mut t2, &mut bag);
    let b = done(run(&mut s, &set, &req(2, 0, Mode::Substring, "file1")));
    assert_eq!(b.total, 11);
    assert!(b.version.epoch > a.version.epoch);
    let c = done(run(&mut s, &set, &req(3, 0, Mode::Wildcard, "file1*")));
    assert_eq!(c.total, 11);
}

/// 正規表現は、AND が有効なときだけ、語を足した検索を絞り込む。 AND がなければ、同じ検索語でも絞り込まない。
#[test]
fn search_5_1_regex_refines_only_when_and_is_enabled() {
    let files: Vec<String> = vec!["C:\\r\\ab".into(), "C:\\r\\a".into()];
    let (set, _) = make_set(SearchTarget::Name, &files);
    let and = SearchConfig {
        regex_and: RegexAnd::Space,
        ..SearchConfig::default()
    };
    let mut s = Searcher::new(and);
    run(&mut s, &set, &req(1, 0, Mode::Regex, "a"));
    let r = done(run(&mut s, &set, &req(2, 0, Mode::Regex, "a b")));
    assert_eq!((r.total, s.refined_runs()), (1, 1));
    let mut plain = Searcher::new(SearchConfig::default());
    run(&mut plain, &set, &req(1, 0, Mode::Regex, "a"));
    let r = done(run(&mut plain, &set, &req(2, 0, Mode::Regex, "a")));
    assert_eq!((r.total, plain.refined_runs()), (2, 0));
}

/// 設定の差し替えの後は、新しい設定（ここでは正規表現の AND）で検索する。
#[test]
fn search_2_6_set_config_applies_the_new_settings_to_the_next_search() {
    let files: Vec<String> = vec!["C:\\r\\b_a".into(), "C:\\r\\a b".into()];
    let (set, _) = make_set(SearchTarget::Name, &files);
    let mut s = Searcher::new(SearchConfig::default());
    let r = done(run(&mut s, &set, &req(1, 0, Mode::Regex, "a b")));
    assert_eq!(r.total, 1, "AND なし: 検索語の全体が 1 つのパターン");
    s.set_config(SearchConfig {
        regex_and: RegexAnd::Space,
        ..SearchConfig::default()
    });
    let r = done(run(&mut s, &set, &req(2, 0, Mode::Regex, "a b")));
    assert_eq!(r.total, 2, "AND あり: 各語がどこかに含まれる");
}

#[test]
fn search_1_7_and_2_8_invalid_queries_return_invalid_without_scanning() {
    let (set, _) = make_set(SearchTarget::Name, &["C:\\r\\a".to_string()]);
    let mut s = Searcher::new(SearchConfig::default());
    let long = "a".repeat(1025);
    assert_eq!(
        run(&mut s, &set, &req(1, 0, Mode::Substring, &long)),
        Some(SearchOutcome::Invalid {
            seq: 1,
            error: QueryError::TooLong
        })
    );
    assert_eq!(
        run(&mut s, &set, &req(2, 0, Mode::Regex, "(")),
        Some(SearchOutcome::Invalid {
            seq: 2,
            error: QueryError::InvalidPattern
        })
    );
    let and = SearchConfig {
        regex_and: RegexAnd::Space,
        ..SearchConfig::default()
    };
    let mut s2 = Searcher::new(and);
    assert_eq!(
        run(&mut s2, &set, &req(3, 0, Mode::Regex, "a b c d e f g h i")),
        Some(SearchOutcome::Invalid {
            seq: 3,
            error: QueryError::TooManyTerms
        })
    );
    // 不正な語の後でも、次の正しい検索は、正しく動く。
    assert_eq!(
        done(run(&mut s, &set, &req(4, 0, Mode::Substring, "a"))).total,
        1
    );
}

#[test]
fn search_3_5_and_4_4_mode_and_index_switches_search_the_same_text_in_the_new_context() {
    let files: Vec<String> = vec![
        "C:\\r\\Setup.exe".into(),
        "C:\\r\\setup.exe.bak".into(),
        "C:\\r\\notes.txt".into(),
    ];
    let (set, _) = make_set(SearchTarget::Name, &files);
    let mut s = Searcher::new(SearchConfig::default());
    assert_eq!(
        done(run(&mut s, &set, &req(1, 0, Mode::Substring, "*.exe"))).total,
        0
    );
    assert_eq!(
        done(run(&mut s, &set, &req(2, 0, Mode::Wildcard, "*.exe"))).total,
        1
    );
    assert_eq!(
        done(run(&mut s, &set, &req(3, 0, Mode::Regex, "\\.exe$"))).total,
        1
    );
    // 別のインデックス（B）は、独立した項目を持つ。
    set.apply(
        &[ChangeEvent::Removed {
            path: EventPath::new("C:\\r\\notes.txt"),
        }],
        &mut MemTree::new(),
        &mut DiagBag::new(),
    );
    assert_eq!(
        done(run(&mut s, &set, &req(4, 1, Mode::Substring, "notes"))).total,
        0
    );
    assert_eq!(
        done(run(&mut s, &set, &req(5, 1, Mode::Substring, "setup"))).total,
        2
    );
    // 存在しないインデックスは、空の結果。
    assert_eq!(
        done(run(&mut s, &set, &req(6, 9, Mode::Substring, "x"))).total,
        0
    );
}

#[test]
fn search_5_3_total_counts_every_match_while_ids_are_capped_at_1000() {
    let files: Vec<String> = (0..2500)
        .map(|i| format!("C:\\r\\d{}\\item{i:05}.dat", i % 9))
        .collect();
    let (set, _) = make_set(SearchTarget::Name, &files);
    let mut s = Searcher::new(SearchConfig::default());
    let r = done(run(&mut s, &set, &req(1, 0, Mode::Substring, "item")));
    assert_eq!((r.total, r.ids.len()), (2500, 1000));
    let r = done(run(&mut s, &set, &req(2, 0, Mode::Substring, "item0000")));
    assert_eq!((r.total, r.ids.len()), (10, 10));
    let infos = describe(&set, &r, 0..3);
    assert_eq!(infos[0].as_ref().unwrap().name, "item00000.dat");
    assert!(infos[0].as_ref().unwrap().path.ends_with("\\item00000.dat"));
}

#[test]
fn search_5_2_describe_returns_none_after_the_index_version_changes() {
    let files: Vec<String> = (0..10).map(|i| format!("C:\\r\\f{i}")).collect();
    let (set, tree) = make_set(SearchTarget::Name, &files);
    let mut s = Searcher::new(SearchConfig::default());
    let r = done(run(&mut s, &set, &req(1, 0, Mode::Substring, "f")));
    assert!(describe(&set, &r, 0..10).iter().all(Option::is_some));
    // 項目の削除: その項目だけが、None になる。
    set.apply(
        &[ChangeEvent::Removed {
            path: EventPath::new("C:\\r\\f3"),
        }],
        &mut tree.clone(),
        &mut DiagBag::new(),
    );
    let after_remove = describe(&set, &r, 0..10);
    assert_eq!(after_remove.iter().filter(|x| x.is_none()).count(), 1);
    // 再構築: 版が進み、すべて None。
    set.rebuild(0, &mut tree.clone(), &mut DiagBag::new());
    assert!(describe(&set, &r, 0..10).iter().all(Option::is_none));
    assert!(describe(&set, &r, 5..30).iter().all(Option::is_none));
}

fn collect_engine(set: Arc<IndexSet>) -> (SearchEngine, Arc<Mutex<Vec<SearchOutcome>>>) {
    let out = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&out);
    let engine = SearchEngine::start(
        set,
        Arc::new(NoHistory),
        SearchConfig::default(),
        Box::new(move |o| sink.lock().unwrap().push(o)),
    );
    (engine, out)
}

fn wait_for(out: &Arc<Mutex<Vec<SearchOutcome>>>, f: impl Fn(&[SearchOutcome]) -> bool) {
    for _ in 0..400 {
        if f(&out.lock().unwrap()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timeout: {:?}", out.lock().unwrap());
}

#[test]
fn search_5_2_old_results_never_arrive_after_newer_ones_and_the_last_request_wins() {
    let files: Vec<String> = (0..30_000)
        .map(|i| format!("C:\\r\\d{}\\file_{i:06}.dat", i % 50))
        .collect();
    let (set, _) = make_set(SearchTarget::Name, &files);
    let (engine, out) = collect_engine(set);
    for seq in 1..=60u64 {
        engine.submit(req(seq, 0, Mode::Wildcard, &format!("*{}*", seq % 10)));
    }
    wait_for(&out, |o| {
        o.iter()
            .any(|x| matches!(x, SearchOutcome::Done(r) if r.seq == 60))
    });
    let seqs: Vec<u64> = out
        .lock()
        .unwrap()
        .iter()
        .map(|o| match o {
            SearchOutcome::Done(r) => r.seq,
            SearchOutcome::Invalid { seq, .. } => *seq,
        })
        .collect();
    assert!(seqs.windows(2).all(|w| w[0] < w[1]), "{seqs:?}");
    assert_eq!(*seqs.last().unwrap(), 60);
    engine.stop();
}

#[test]
fn search_4_4_refresh_reruns_the_last_request_after_the_index_changes() {
    let files: Vec<String> = vec!["C:\\r\\alpha".into()];
    let (set, tree) = make_set(SearchTarget::Name, &files);
    let (engine, out) = collect_engine(Arc::clone(&set));
    engine.refresh();
    std::thread::sleep(Duration::from_millis(30));
    assert!(out.lock().unwrap().is_empty(), "要求がなければ、何もしない");
    engine.submit(req(1, 0, Mode::Substring, "al"));
    wait_for(&out, |o| o.len() == 1);
    let mut t = tree.clone();
    t.file("C:\\r\\also");
    set.apply(
        &[ChangeEvent::Added {
            path: EventPath::new("C:\\r\\also"),
            kind: Some(EntryKind::File),
            attrs: Attrs::default(),
        }],
        &mut t,
        &mut DiagBag::new(),
    );
    engine.refresh();
    wait_for(&out, |o| o.len() == 2);
    let totals: Vec<u64> = out
        .lock()
        .unwrap()
        .iter()
        .filter_map(|o| {
            if let SearchOutcome::Done(r) = o {
                Some(r.total)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(totals, vec![1, 2]);
    engine.stop();
}

/// `stop` と、`stop` なしの破棄は、ワーカーのスレッドを終える（スレッドが持つ受け取り先が解放される）。
#[test]
fn search_5_2_stop_and_drop_end_the_worker_thread() {
    let (set, _) = make_set(SearchTarget::Name, &["C:\\r\\a".to_string()]);
    let (engine, out) = collect_engine(Arc::clone(&set));
    assert!(engine.is_running());
    assert!(format!("{engine:?}").starts_with("SearchEngine"));
    engine.stop();
    assert_eq!(
        Arc::strong_count(&out),
        1,
        "stop の後に、スレッドが残っている"
    );
    let (engine, out) = collect_engine(set);
    drop(engine);
    assert_eq!(
        Arc::strong_count(&out),
        1,
        "破棄の後に、スレッドが残っている"
    );
}

#[test]
fn search_1_7_engine_reports_invalid_and_keeps_serving() {
    let (set, _) = make_set(SearchTarget::Name, &["C:\\r\\a".to_string()]);
    let (engine, out) = collect_engine(set);
    engine.submit(req(1, 0, Mode::Regex, "("));
    wait_for(&out, |o| o.len() == 1);
    engine.submit(req(2, 0, Mode::Substring, "a"));
    wait_for(&out, |o| o.len() == 2);
    let o = out.lock().unwrap();
    assert!(matches!(
        o[0],
        SearchOutcome::Invalid {
            seq: 1,
            error: QueryError::InvalidPattern
        }
    ));
    assert!(matches!(&o[1], SearchOutcome::Done(r) if r.seq == 2 && r.total == 1));
}

#[test]
fn index_9_5_describe_includes_the_item_flags() {
    use crate::index::event::{Attrs, EntryKind};
    use crate::index::flags::ItemFlags;
    let (set, _) = make_set(SearchTarget::Name, &[]);
    let mut tree = MemTree::new();
    tree.file("C:\\r\\plain.txt");
    tree.add(
        "C:\\r\\cloud.txt",
        EntryKind::File,
        Attrs {
            online_only: true,
            ..Attrs::default()
        },
    );
    let mut bag = DiagBag::new();
    set.populate(0, &mut tree, &mut bag);
    let mut s = Searcher::new(SearchConfig::default());
    let r = done(run(&mut s, &set, &req(1, 0, Mode::Substring, ".txt")));
    let infos = describe(&set, &r, 0..2);
    let flags_of = |n: &str| {
        infos
            .iter()
            .flatten()
            .find(|i| i.name == n)
            .map(|i| i.flags.bits())
    };
    assert_eq!(flags_of("cloud.txt"), Some(ItemFlags::ONLINE_ONLY));
    assert_eq!(flags_of("plain.txt"), Some(0));
}

#[test]
fn search_6_2_6_4_kind_filter_counts_filtered_items_and_refines_only_with_the_same_kind() {
    use super::mode::KindFilter;
    // フォルダー自体を対象にする定義（フォルダーが、印のフォルダーのビットを持つ項目になる）。
    let with_dirs = Definition::new(
        "C:\\r".to_string(),
        MatchTarget::Name,
        vec![],
        vec![],
        Options {
            include_dirs: true,
            ..Options::default()
        },
        "A definition 1".to_string(),
    );
    let set = IndexSet::new(&IndexConfigSet {
        indexes: vec![IndexConfig {
            name: "A".into(),
            search_target: SearchTarget::Name,
            definitions: vec![with_dirs],
        }],
        default: 0,
    });
    let mut tree = MemTree::new();
    for f in [
        "C:\\r\\proj a\\x.txt",
        "C:\\r\\proj b\\y.txt",
        "C:\\r\\proj.txt",
    ] {
        tree.file(f);
    }
    set.populate(0, &mut tree, &mut DiagBag::new());
    let mut s = Searcher::new(SearchConfig::default());
    let with_kind = |seq, raw: &str, kind| SearchRequest {
        kind,
        ..req(seq, 0, Mode::Substring, raw)
    };
    // フォルダー 2 件（proj a、proj b）、ファイル 1 件（proj.txt）。 総数は、種類で絞った後の数。
    let r = done(run(&mut s, &set, &with_kind(1, "proj", KindFilter::All)));
    assert_eq!(r.total, 3);
    let r = done(run(
        &mut s,
        &set,
        &with_kind(2, "proj", KindFilter::Folders),
    ));
    assert_eq!(r.total, 2);
    assert_eq!(s.refined_runs(), 0, "種類が変われば、全体を走査する");
    // 同じ種類で語を延ばすと、前回の結果から絞り込む。
    let r = done(run(
        &mut s,
        &set,
        &with_kind(3, "proj ", KindFilter::Folders),
    ));
    assert_eq!((r.total, s.refined_runs()), (2, 1));
    // 種類を変えると、前回（フォルダーだけ）から絞り込まず、ファイルを見つける。
    let r = done(run(&mut s, &set, &with_kind(4, "proj", KindFilter::Files)));
    assert_eq!((r.total, s.refined_runs()), (1, 1));
    let infos = describe(&set, &r, 0..1);
    assert_eq!(infos[0].as_ref().unwrap().name, "proj.txt");
}
