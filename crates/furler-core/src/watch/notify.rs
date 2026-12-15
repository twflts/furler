//! 通知の復号と、名前変更の対応づけ（`watcher-scanner/1.1`、`1.5`）。
//!
//! `ReadDirectoryChangesW` のバッファ（`FILE_NOTIFY_INFORMATION` の連なり）を解析し、変更イベントに変換する。
//! 旧い名前と新しい名前を対にし、バッファをまたぐ場合は持ち越し、対にならないものは削除と追加にする。

use crate::common::text::name_from_utf16;
use crate::index::event::{Attrs, ChangeEvent, EntryKind, EventPath, Probe};

/// 通知の種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotifyAction {
    /// 追加。
    Added,
    /// 削除。
    Removed,
    /// 内容の変更。
    Modified,
    /// 名前の変更の旧い名前。
    RenamedOld,
    /// 名前の変更の新しい名前。
    RenamedNew,
}

/// 解析した通知 1 件。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawNotify {
    /// 種類。
    pub action: NotifyAction,
    /// 監視の対象からの相対名（UTF-16。 区切りは `\`）。
    pub rel_name: Vec<u16>,
}

/// バッファの解析の失敗（長さの不整合）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotifyParseError;

fn le_u32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// `FILE_NOTIFY_INFORMATION` の連なりを解析する。 長さの不整合は、`Err`（呼び出し側は、バッファを捨てて再走査を要求する）。
///
/// # Errors
/// 名前の長さが残りより大きい、奇数、次の位置が前に戻る、などの不整合。
pub fn parse_notify_buffer(buf: &[u8]) -> Result<Vec<RawNotify>, NotifyParseError> {
    const HEADER: usize = 12;
    let mut out = Vec::new();
    let mut pos = 0usize;
    loop {
        let next = le_u32(buf, pos).ok_or(NotifyParseError)? as usize;
        let action = le_u32(buf, pos + 4).ok_or(NotifyParseError)?;
        let name_bytes = le_u32(buf, pos + 8).ok_or(NotifyParseError)? as usize;
        if !name_bytes.is_multiple_of(2) {
            return Err(NotifyParseError);
        }
        let name_start = pos + HEADER;
        let name_end = name_start.checked_add(name_bytes).ok_or(NotifyParseError)?;
        let raw = buf.get(name_start..name_end).ok_or(NotifyParseError)?;
        let units: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let action = match action {
            1 => Some(NotifyAction::Added),
            2 => Some(NotifyAction::Removed),
            3 => Some(NotifyAction::Modified),
            4 => Some(NotifyAction::RenamedOld),
            5 => Some(NotifyAction::RenamedNew),
            _ => None,
        };
        if let Some(action) = action {
            out.push(RawNotify {
                action,
                rel_name: units,
            });
        }
        if next == 0 {
            return Ok(out);
        }
        // 次の位置は、この項目の名前の終わり以降で、バッファの内側にある。
        if next < HEADER + name_bytes || pos + next >= buf.len() {
            return Err(NotifyParseError);
        }
        pos += next;
    }
}

/// 通知を変更イベントに変換する。 直前の `RenamedOld` を持ち越す。
#[derive(Debug, Default)]
pub struct NotifyDecoder {
    pending_old: Option<EventPath>,
    /// 持ち越しを新しく作った回数（持ち越しの入れ替わりを、時刻の管理が見分けるため）。
    pending_generation: u64,
}

/// 対象の相対名から、イベントのパスを作る。 最後の成分に孤立したサロゲートがあれば、元の UTF-16 を保持する。
fn event_path(report_root: &str, rel: &[u16]) -> EventPath {
    let mut text = report_root.trim_end_matches('\\').to_string();
    let mut exact = None;
    let comps: Vec<&[u16]> = rel
        .split(|&u| u == u16::from(b'\\'))
        .filter(|c| !c.is_empty())
        .collect();
    for (i, comp) in comps.iter().enumerate() {
        let conv = name_from_utf16(comp);
        text.push('\\');
        text.push_str(&conv.text);
        if i + 1 == comps.len() && !conv.lossless {
            exact = Some(comp.to_vec().into_boxed_slice());
        }
    }
    if comps.is_empty() {
        text.push('\\');
    }
    EventPath { text, exact }
}

fn probe_path(probe: &mut dyn Probe, p: &EventPath) -> Option<(EntryKind, Attrs)> {
    match &p.exact {
        Some(e) => probe.probe_exact(&p.text, e),
        None => probe.probe(&p.text),
    }
}

struct Ctx<'a> {
    probe: &'a mut dyn Probe,
    is_pruned: &'a dyn Fn(&str) -> bool,
    out: &'a mut Vec<ChangeEvent>,
}

impl Ctx<'_> {
    fn added(&mut self, p: EventPath) {
        if (self.is_pruned)(&p.text) {
            return;
        }
        // 直後に削除された場合は、イベントを出さない（後続の削除で、結果は一致する）。
        if let Some((kind, attrs)) = probe_path(self.probe, &p) {
            self.out.push(ChangeEvent::Added {
                path: p,
                kind: Some(kind),
                attrs,
            });
        }
    }

    fn removed(&mut self, p: EventPath) {
        if !(self.is_pruned)(&p.text) {
            self.out.push(ChangeEvent::Removed { path: p });
        }
    }

    fn modified(&mut self, p: EventPath) {
        if (self.is_pruned)(&p.text) {
            return;
        }
        if matches!(self.out.last(), Some(ChangeEvent::Modified { path }) if path.text.eq_ignore_ascii_case(&p.text))
        {
            return;
        }
        self.out.push(ChangeEvent::Modified { path: p });
    }

    fn renamed(&mut self, from: EventPath, to: EventPath) {
        match ((self.is_pruned)(&from.text), (self.is_pruned)(&to.text)) {
            (true, true) => {}
            (true, false) => self.added(to),
            (false, true) => self.removed(from),
            (false, false) => match probe_path(self.probe, &to) {
                Some((kind, attrs)) => {
                    self.out.push(ChangeEvent::Renamed {
                        from,
                        to,
                        kind: Some(kind),
                        attrs,
                    });
                }
                None => self.out.push(ChangeEvent::Removed { path: from }),
            },
        }
    }
}

impl NotifyDecoder {
    /// 新しい復号器。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 通知の塊を変換する。 `is_pruned` が真のパス（除外されたフォルダーの配下）の通知は、捨てる。
    pub fn feed(
        &mut self,
        report_root: &str,
        batch: &[RawNotify],
        probe: &mut dyn Probe,
        is_pruned: &dyn Fn(&str) -> bool,
        out: &mut Vec<ChangeEvent>,
    ) {
        let mut ctx = Ctx {
            probe,
            is_pruned,
            out,
        };
        let mut iter = batch.iter().peekable();
        if let Some(old) = self.pending_old.take() {
            match iter.peek() {
                Some(n) if n.action == NotifyAction::RenamedNew => {
                    let new = event_path(report_root, &n.rel_name);
                    iter.next();
                    ctx.renamed(old, new);
                }
                _ => ctx.removed(old),
            }
        }
        while let Some(n) = iter.next() {
            let path = event_path(report_root, &n.rel_name);
            match n.action {
                NotifyAction::Added | NotifyAction::RenamedNew => ctx.added(path),
                NotifyAction::Removed => ctx.removed(path),
                NotifyAction::Modified => ctx.modified(path),
                NotifyAction::RenamedOld => match iter.peek() {
                    Some(next) if next.action == NotifyAction::RenamedNew => {
                        let new = event_path(report_root, &next.rel_name);
                        iter.next();
                        ctx.renamed(path, new);
                    }
                    Some(_) => ctx.removed(path),
                    // 塊の終わり: 次の塊の先頭で、対になる可能性があるため、持ち越す。
                    None => {
                        self.pending_old = Some(path);
                        self.pending_generation += 1;
                    }
                },
            }
        }
    }

    /// 持ち越した旧い名前を、削除にする（監視の停止、溢れ、時間切れのとき）。
    pub fn flush_pending(&mut self, is_pruned: &dyn Fn(&str) -> bool, out: &mut Vec<ChangeEvent>) {
        if let Some(old) = self.pending_old.take()
            && !is_pruned(&old.text)
        {
            out.push(ChangeEvent::Removed { path: old });
        }
    }

    /// 持ち越しがあるか。
    #[must_use]
    pub fn has_pending(&self) -> bool {
        self.pending_old.is_some()
    }

    /// 持ち越しを新しく作った回数。 値が変わったら、別の `RenamedOld` が持ち越された。
    #[must_use]
    pub fn pending_generation(&self) -> u64 {
        self.pending_generation
    }
}

/// 持ち越しの開始時刻の更新（全体レビュー WATCH-05）。 持ち越しがなければ消す。 持ち越しが入れ替わったら、`now` に
/// 更新する（古い時刻を引き継ぐと、新しい `RenamedOld` が、すぐに時間切れで、削除として送られ、対が分断される）。
/// 入れ替わっていなければ、続ける（関係のない通知で、期限を延ばさない）。
#[must_use]
pub fn next_pending_since(
    has_pending: bool,
    replaced: bool,
    current: Option<std::time::Instant>,
    now: std::time::Instant,
) -> Option<std::time::Instant> {
    if !has_pending {
        return None;
    }
    if replaced {
        return Some(now);
    }
    Some(current.unwrap_or(now))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::memtree::MemTree;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn n(action: NotifyAction, rel: &str) -> RawNotify {
        RawNotify {
            action,
            rel_name: w(rel),
        }
    }

    fn no_prune(_: &str) -> bool {
        false
    }

    fn run(dec: &mut NotifyDecoder, tree: &mut MemTree, batch: &[RawNotify]) -> Vec<ChangeEvent> {
        let mut out = Vec::new();
        dec.feed("C:\\r", batch, tree, &no_prune, &mut out);
        out
    }

    fn encode(entries: &[(u32, &[u16])]) -> Vec<u8> {
        let mut buf = Vec::new();
        let mut starts = Vec::new();
        for (action, name) in entries {
            starts.push(buf.len());
            buf.extend_from_slice(&0u32.to_le_bytes());
            buf.extend_from_slice(&action.to_le_bytes());
            buf.extend_from_slice(&((name.len() * 2) as u32).to_le_bytes());
            for u in *name {
                buf.extend_from_slice(&u.to_le_bytes());
            }
            while buf.len() % 4 != 0 {
                buf.push(0);
            }
        }
        for i in 0..starts.len().saturating_sub(1) {
            let next = (starts[i + 1] - starts[i]) as u32;
            buf[starts[i]..starts[i] + 4].copy_from_slice(&next.to_le_bytes());
        }
        buf
    }

    #[test]
    fn watcher_scanner_3_6_the_pending_start_time_follows_the_pending_rename() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let t1 = t0 + Duration::from_millis(990);
        // 持ち越しがなければ、消す。
        assert_eq!(next_pending_since(false, false, Some(t0), t1), None);
        assert_eq!(next_pending_since(false, true, Some(t0), t1), None);
        // 新しく持ち越した（記録がない）。
        assert_eq!(next_pending_since(true, true, None, t0), Some(t0));
        assert_eq!(next_pending_since(true, false, None, t0), Some(t0));
        // 続いている持ち越しは、古い時刻のまま（関係のない通知で、延ばさない）。
        assert_eq!(next_pending_since(true, false, Some(t0), t1), Some(t0));
        // 別の `RenamedOld` に入れ替わった: 新しい時刻。
        assert_eq!(next_pending_since(true, true, Some(t0), t1), Some(t1));
    }

    #[test]
    fn watcher_scanner_3_6_the_pending_generation_counts_each_carried_rename() {
        let mut dec = NotifyDecoder::default();
        let mut t = MemTree::new();
        assert_eq!(dec.pending_generation(), 0);
        run(&mut dec, &mut t, &[n(NotifyAction::RenamedOld, "a.txt")]);
        assert_eq!(dec.pending_generation(), 1);
        // 対にならない別の `RenamedOld` が、次の塊で届き、持ち越しが入れ替わる。
        run(&mut dec, &mut t, &[n(NotifyAction::RenamedOld, "b.txt")]);
        assert!(dec.has_pending());
        assert_eq!(dec.pending_generation(), 2);
        // 関係のない通知では、増えない。
        let mut out = Vec::new();
        dec.flush_pending(&|_| false, &mut out);
        assert_eq!(dec.pending_generation(), 2);
    }

    #[test]
    fn watcher_scanner_1_1_buffer_parsing_reads_all_actions_and_names() {
        let a = w("a.txt");
        let b = w("日本\\b");
        let buf = encode(&[(1, &a), (2, &b), (3, &a), (4, &a), (5, &b), (99, &a)]);
        let got = parse_notify_buffer(&buf).unwrap();
        let actions: Vec<_> = got.iter().map(|r| r.action).collect();
        assert_eq!(
            actions,
            vec![
                NotifyAction::Added,
                NotifyAction::Removed,
                NotifyAction::Modified,
                NotifyAction::RenamedOld,
                NotifyAction::RenamedNew
            ]
        );
        assert_eq!(got[1].rel_name, b);
    }

    #[test]
    fn watcher_scanner_1_1_malformed_buffers_are_rejected_without_panicking() {
        let a = w("abc");
        let good = encode(&[(1, &a), (2, &a)]);
        assert!(parse_notify_buffer(&good).is_ok());
        assert!(parse_notify_buffer(&[]).is_err());
        assert!(parse_notify_buffer(&good[..10]).is_err());
        // 名前の長さが残りより大きい。
        let mut big = good.clone();
        big[8..12].copy_from_slice(&1000u32.to_le_bytes());
        assert!(parse_notify_buffer(&big).is_err());
        // 名前の長さが奇数。
        let mut odd = good.clone();
        odd[8..12].copy_from_slice(&5u32.to_le_bytes());
        assert!(parse_notify_buffer(&odd).is_err());
        // 次の位置が、前に戻る、または範囲外。
        let mut back = good.clone();
        back[0..4].copy_from_slice(&4u32.to_le_bytes());
        assert!(parse_notify_buffer(&back).is_err());
        // 次の位置が、この項目の名前の内側を指す（名前のバイト列が、終端の項目の形をしていても、拒否する）。
        let mut inside = Vec::new();
        for field in [12u32, 1, 16, 0, 1, 0, 0] {
            inside.extend_from_slice(&field.to_le_bytes());
        }
        assert!(parse_notify_buffer(&inside).is_err());
        let mut far = good.clone();
        far[0..4].copy_from_slice(&0x7fff_fff0u32.to_le_bytes());
        assert!(parse_notify_buffer(&far).is_err());
        // すべての切り詰めと、全バイトの反転で、異常終了しない。
        for len in 0..good.len() {
            let _ = parse_notify_buffer(&good[..len]);
        }
        for i in 0..good.len() {
            for bit in 0..8 {
                let mut m = good.clone();
                m[i] ^= 1 << bit;
                let _ = parse_notify_buffer(&m);
            }
        }
    }

    #[test]
    fn watcher_scanner_1_1_added_removed_modified_become_events_with_probed_attributes() {
        let mut t = MemTree::new();
        t.file("C:\\r\\a.txt");
        t.add(
            "C:\\r\\d",
            EntryKind::Dir,
            Attrs {
                hidden: true,
                ..Attrs::default()
            },
        );
        let mut dec = NotifyDecoder::new();
        let ev = run(
            &mut dec,
            &mut t,
            &[
                n(NotifyAction::Added, "a.txt"),
                n(NotifyAction::Added, "d"),
                n(NotifyAction::Removed, "gone.txt"),
                n(NotifyAction::Modified, "a.txt"),
            ],
        );
        assert_eq!(ev.len(), 4);
        // 変換で失われない名前は、元の UTF-16 を持たない。
        assert!(
            matches!(&ev[0], ChangeEvent::Added { path, kind: Some(EntryKind::File), .. } if path.text == "C:\\r\\a.txt" && path.exact.is_none())
        );
        assert!(
            matches!(&ev[1], ChangeEvent::Added { kind: Some(EntryKind::Dir), attrs, .. } if attrs.hidden)
        );
        assert!(matches!(&ev[2], ChangeEvent::Removed { path } if path.text == "C:\\r\\gone.txt"));
        assert!(matches!(&ev[3], ChangeEvent::Modified { .. }));
    }

    #[test]
    fn watcher_scanner_1_1_added_for_a_path_that_no_longer_exists_emits_nothing() {
        let mut t = MemTree::new();
        let mut dec = NotifyDecoder::new();
        assert!(run(&mut dec, &mut t, &[n(NotifyAction::Added, "vanished.tmp")]).is_empty());
    }

    #[test]
    fn watcher_scanner_1_5_old_and_new_names_in_the_same_batch_become_one_rename() {
        let mut t = MemTree::new();
        t.file("C:\\r\\new.txt");
        let mut dec = NotifyDecoder::new();
        let ev = run(
            &mut dec,
            &mut t,
            &[
                n(NotifyAction::RenamedOld, "old.txt"),
                n(NotifyAction::RenamedNew, "new.txt"),
            ],
        );
        assert_eq!(ev.len(), 1);
        assert!(
            matches!(&ev[0], ChangeEvent::Renamed { from, to, kind: Some(EntryKind::File), .. }
            if from.text == "C:\\r\\old.txt" && to.text == "C:\\r\\new.txt")
        );
        assert!(!dec.has_pending());
    }

    #[test]
    fn watcher_scanner_1_5_a_pair_split_across_batches_is_carried_over() {
        let mut t = MemTree::new();
        t.dir("C:\\r\\newdir");
        let mut dec = NotifyDecoder::new();
        assert!(
            run(
                &mut dec,
                &mut t,
                &[
                    n(NotifyAction::Modified, "x"),
                    n(NotifyAction::RenamedOld, "olddir")
                ]
            )
            .len()
                == 1
        );
        assert!(dec.has_pending());
        let ev = run(&mut dec, &mut t, &[n(NotifyAction::RenamedNew, "newdir")]);
        assert_eq!(ev.len(), 1);
        assert!(matches!(
            &ev[0],
            ChangeEvent::Renamed {
                kind: Some(EntryKind::Dir),
                ..
            }
        ));
        assert!(!dec.has_pending());
    }

    #[test]
    fn watcher_scanner_1_5_unpaired_names_become_removed_and_added() {
        let mut t = MemTree::new();
        t.file("C:\\r\\arrived.txt");
        let mut dec = NotifyDecoder::new();
        // 旧い名前の次に、別の通知: 旧い名前は削除。
        let ev = run(
            &mut dec,
            &mut t,
            &[
                n(NotifyAction::RenamedOld, "o.txt"),
                n(NotifyAction::Added, "arrived.txt"),
            ],
        );
        assert!(matches!(&ev[0], ChangeEvent::Removed { path } if path.text == "C:\\r\\o.txt"));
        assert!(matches!(&ev[1], ChangeEvent::Added { .. }));
        // 持ち越しの後に、新しい名前でない通知: 削除。
        run(&mut dec, &mut t, &[n(NotifyAction::RenamedOld, "p.txt")]);
        let ev = run(&mut dec, &mut t, &[n(NotifyAction::Added, "arrived.txt")]);
        assert!(matches!(&ev[0], ChangeEvent::Removed { path } if path.text == "C:\\r\\p.txt"));
        // 対にならない新しい名前: 追加。
        let ev = run(
            &mut dec,
            &mut t,
            &[n(NotifyAction::RenamedNew, "arrived.txt")],
        );
        assert!(matches!(&ev[0], ChangeEvent::Added { .. }));
        // 持ち越しを、時間切れで削除にする。
        run(&mut dec, &mut t, &[n(NotifyAction::RenamedOld, "q.txt")]);
        let mut out = Vec::new();
        dec.flush_pending(&no_prune, &mut out);
        assert!(matches!(&out[0], ChangeEvent::Removed { path } if path.text == "C:\\r\\q.txt"));
        assert!(!dec.has_pending());
    }

    #[test]
    fn watcher_scanner_1_5_a_rename_whose_target_vanished_removes_the_old_name() {
        let mut t = MemTree::new();
        let mut dec = NotifyDecoder::new();
        let ev = run(
            &mut dec,
            &mut t,
            &[
                n(NotifyAction::RenamedOld, "old"),
                n(NotifyAction::RenamedNew, "temp"),
            ],
        );
        assert!(matches!(&ev[..], [ChangeEvent::Removed { path }] if path.text == "C:\\r\\old"));
    }

    #[test]
    fn watcher_scanner_1_1_lone_surrogate_names_keep_the_exact_utf16_and_are_probed_by_it() {
        struct Exact {
            seen: Vec<Vec<u16>>,
        }
        impl Probe for Exact {
            fn probe(&mut self, _: &str) -> Option<(EntryKind, Attrs)> {
                None
            }
            fn probe_exact(&mut self, path: &str, exact: &[u16]) -> Option<(EntryKind, Attrs)> {
                assert_eq!(path, "C:\\r\\sub\\a\u{FFFD}b");
                self.seen.push(exact.to_vec());
                Some((EntryKind::File, Attrs::default()))
            }
        }
        let units: Vec<u16> = vec![0x61, 0xD800, 0x62];
        let mut rel = w("sub\\");
        rel.extend_from_slice(&units);
        let mut probe = Exact { seen: Vec::new() };
        let mut out = Vec::new();
        NotifyDecoder::new().feed(
            "C:\\r",
            &[RawNotify {
                action: NotifyAction::Added,
                rel_name: rel,
            }],
            &mut probe,
            &no_prune,
            &mut out,
        );
        assert_eq!(probe.seen, vec![units.clone()]);
        let ChangeEvent::Added { path, .. } = &out[0] else {
            panic!()
        };
        assert_eq!(path.exact.as_deref(), Some(&units[..]));
        assert_eq!(path.text, "C:\\r\\sub\\a\u{FFFD}b");
    }

    #[test]
    fn watcher_scanner_1_1_notifications_inside_pruned_folders_are_dropped() {
        let mut t = MemTree::new();
        t.file("C:\\r\\node_modules\\x.js");
        t.file("C:\\r\\keep.txt");
        t.file("C:\\r\\moved.txt");
        let pruned = |p: &str| p.contains("\\node_modules\\");
        let mut dec = NotifyDecoder::new();
        let mut out = Vec::new();
        dec.feed(
            "C:\\r",
            &[
                n(NotifyAction::Added, "node_modules\\x.js"),
                n(NotifyAction::Modified, "node_modules\\x.js"),
                n(NotifyAction::Removed, "node_modules\\y.js"),
                n(NotifyAction::Added, "keep.txt"),
                // 除外された場所から、外へ: 追加として扱う。 外から、除外された場所へ: 削除として扱う。
                n(NotifyAction::RenamedOld, "node_modules\\m.txt"),
                n(NotifyAction::RenamedNew, "moved.txt"),
                n(NotifyAction::RenamedOld, "keep.txt"),
                n(NotifyAction::RenamedNew, "node_modules\\k.txt"),
            ],
            &mut t,
            &pruned,
            &mut out,
        );
        assert_eq!(out.len(), 3, "{out:?}");
        assert!(
            matches!(&out[0], ChangeEvent::Added { path, .. } if path.text.ends_with("keep.txt"))
        );
        assert!(
            matches!(&out[1], ChangeEvent::Added { path, .. } if path.text.ends_with("moved.txt"))
        );
        assert!(
            matches!(&out[2], ChangeEvent::Removed { path } if path.text.ends_with("keep.txt"))
        );
    }

    #[test]
    fn watcher_scanner_1_1_consecutive_modifications_of_the_same_path_are_merged() {
        let mut t = MemTree::new();
        t.file("C:\\r\\a.log");
        let mut dec = NotifyDecoder::new();
        let ev = run(
            &mut dec,
            &mut t,
            &[
                n(NotifyAction::Modified, "a.log"),
                n(NotifyAction::Modified, "A.LOG"),
                n(NotifyAction::Modified, "a.log"),
                n(NotifyAction::Modified, "b.log"),
                n(NotifyAction::Modified, "a.log"),
            ],
        );
        assert_eq!(ev.len(), 3);
    }
}
