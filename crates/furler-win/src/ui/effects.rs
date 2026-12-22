//! 効果の実行（`keybindings-modes` の `Effect`）、検索の結果と実行の結果の受け取り、設定の再読み込み、終了。
//!
//! 各関数は、状態の借用（`with_app`）を短く区切り、ウィンドウに影響する API は、借用を解いてから呼ぶ。

use super::app::with_app;
use super::services::{Services, WM_APP_LAUNCHED, lock_storage};
use super::window;
use crate::actions::{ActionService, WinFs, clipboard};
use crate::env_lookup::get_env;
use crate::root_probe::WinRootProbe;
use furler_core::actions::clip::path_text;
use furler_core::actions::plan::{LaunchPlan, plan_args, plan_external, plan_open, plan_run};
use furler_core::actions::report::{HistorySink, LaunchReport, diags as launch_diags};
use furler_core::actions::runmode::parse_run_input;
use furler_core::appconfig::{ReadEnv, apply_overrides, settings_from_load};
use furler_core::common::config_read;
use furler_core::common::diag::{Diag, DiagBag, first_per_id};
use furler_core::history;
use furler_core::index::config::SearchTarget;
use furler_core::keys::action::Action;
use furler_core::keys::config::{hotkey_hook_failed, hotkey_register_failed};
use furler_core::keys::controller::{CaretKind, Effect, MoveKind};
use furler_core::keys::reload::{AppliedState, ReloadDecision, plan_reload};
use furler_core::search::engine::{SearchOutcome, SearchRequest};
use furler_core::search::query::parse_query;
use furler_core::ui::messages::{plan_error_text, query_error_text};
use std::sync::Arc;
use std::time::SystemTime;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_YESNO, MessageBoxW, PostMessageW,
    SendMessageW,
};

const EM_GETSEL: u32 = 0x00B0;
const EM_SETSEL: u32 = 0x00B1;

/// アイコンの取得と、縮小した画像の読み書きの完了（`WM_APP_ICON`）。 結果を受け取り、再描画する。
pub fn icons_ready() {
    report_icon_results();
    redraw();
}

/// 縮小した画像の読み書きの結果を受け取る。 書き込みの失敗は画面に、読み込みの結果はログだけに残す（`ui/12.8`、`12.11`）。
fn report_icon_results() {
    let results = with_app(|a| {
        let (shown, logged) = a
            .icons
            .as_mut()
            .map(super::icons::Icons::poll)
            .unwrap_or_default();
        if !logged.is_empty()
            && let Some(s) = &a.services
        {
            s.log.append_all(SystemTime::now(), &logged);
        }
        shown
    });
    if let Some(shown) = results {
        report_diags(shown);
    }
}

/// 取得したアイコンの添字を捨て、取得し直す（関連付けやイメージ リストの変更。 `ui/3.15`）。
pub fn refetch_icons() {
    with_app(|a| {
        if let Some(icons) = &mut a.icons {
            icons.clear();
        }
    });
    redraw();
}

/// 診断を、ログに追記し、警告の保持に加える。
pub fn report_diags(diags: Vec<Diag>) {
    if diags.is_empty() {
        return;
    }
    let log = with_app(|a| a.services.as_ref().map(|s| Arc::clone(&s.log))).flatten();
    if let Some(log) = log {
        log.append_all(SystemTime::now(), &diags);
    }
    with_app(|a| {
        // 画面には、識別子ごとの最初の 1 件だけを出す（ログには、上で全件を追記済み。 全体レビュー UIR-04）。
        for d in first_per_id(diags) {
            // 原因の解消を知らせる診断は、その警告を外し、警告に加えない（ログには残る）。
            match d.resolves {
                Some(id) => {
                    a.notice.resolve(id);
                }
                // 設定で画面に出さないとした警告は、ログにだけ残す（上で追記済み）。
                None if !a.settings.ui.shows_warning(&d) => {}
                None => a.notice.push(d),
            }
        }
    });
    redraw();
}

/// 診断を、画面に出さず、ログにだけ残す。
pub fn log_only(d: Diag) {
    let sink = with_app(|a| a.services.as_ref().map(|s| Arc::clone(&s.log))).flatten();
    if let Some(sink) = sink {
        sink.append_all(SystemTime::now(), std::slice::from_ref(&d));
    }
}

/// 画面とログで詳細の違う診断を報告する。 画面には `screen`（内部情報のない固定の文）を出し、ログには `log`
/// （OS のエラー番号などの詳細つき）だけを残す（`ui/13` の設計の診断）。
pub fn report_with_log_detail(screen: Diag, log: Diag) {
    let sink = with_app(|a| a.services.as_ref().map(|s| Arc::clone(&s.log))).flatten();
    if let Some(sink) = sink {
        sink.append_all(SystemTime::now(), std::slice::from_ref(&log));
    }
    with_app(|a| a.notice.push(screen));
    redraw();
}

/// 再描画を求める。
pub fn redraw() {
    if let Some(h) = with_app(|a| a.hwnd) {
        // SAFETY: ウィンドウが破棄済みなら、失敗するだけ。
        unsafe { InvalidateRect(h, std::ptr::null(), 0) };
    }
    super::scrollbar::sync();
}

/// 背景のスレッドの診断を取り込む。
pub fn drain_diags() {
    let diags = with_app(|a| a.services.as_ref().map(Services::drain_diags))
        .flatten()
        .unwrap_or_default();
    report_diags(diags);
}

/// 入力欄の現在の文字列で、検索をやり直す。 実行モードでは、検索せず、一覧を空にする。
/// 引数入力モードでは、入力欄の文字列が引数であるため、検索せず、一覧も変えない。
pub fn research() {
    let text = window::edit_text();
    let relayout = with_app(|a| {
        if matches!(
            a.controller.mode(),
            furler_core::keys::controller::UiMode::Args
                | furler_core::keys::controller::UiMode::ExternalLauncher
        ) {
            return false;
        }
        if a.controller.mode() == furler_core::keys::controller::UiMode::Run {
            a.list.clear();
            a.rows.clear();
            a.current_rs = None;
            a.error = None;
            return true;
        }
        a.seq += 1;
        // 検索語に一致した部分のために、検索語を保持する（不正な検索語は、結果が来ないため、保持しない）。
        if let Ok(query) = parse_query(&text, a.controller.search_mode(), &a.settings.search) {
            a.hits.request(a.seq, query);
        }
        let req = SearchRequest {
            seq: a.seq,
            index: a.controller.index(),
            mode: a.controller.search_mode(),
            raw: text,
            kind: a.controller.kind_filter(),
        };
        if let Some(e) = a.services.as_ref().and_then(|s| s.engine.as_ref()) {
            e.submit(req);
        }
        false
    });
    if relayout == Some(true) {
        window::relayout();
    }
}

/// 検索の結果を取り込む。
pub fn on_result() {
    let outcome = with_app(|a| {
        a.services
            .as_ref()
            .and_then(|s| s.outcome.lock().ok().and_then(|mut o| o.take()))
    })
    .flatten();
    let Some(outcome) = outcome else { return };
    let changed = with_app(|a| {
        let before = a.error.is_some();
        match outcome {
            SearchOutcome::Done(rs) => {
                if a.controller.mode() == furler_core::keys::controller::UiMode::Run {
                    return false;
                }
                // 最新の要求の結果だけを採用する（ウィンドウを閉じる前の古い結果を、混ぜない）。
                if rs.seq == a.seq && a.list.set_results(&rs) {
                    let target = a
                        .settings
                        .indexes
                        .indexes
                        .get(rs.index)
                        .map_or(SearchTarget::Name, |i| i.search_target);
                    a.hits.on_result(rs.seq, target);
                    a.current_rs = Some(rs);
                    a.error = None;
                    a.refresh_rows();
                }
            }
            SearchOutcome::Invalid { seq, error } => {
                // 実行モードと引数入力モードでは、入力欄は検索語でないため、検索語のエラーを示さない。
                if seq == a.seq
                    && a.controller.mode() == furler_core::keys::controller::UiMode::Normal
                {
                    a.error = Some(query_error_text(error).to_string());
                }
            }
        }
        before != a.error.is_some()
    });
    if changed == Some(true) {
        window::relayout();
    }
    redraw();
}

/// 入力欄のカーソルを動かす。 位置は UTF-16 の単位で、サロゲート ペアの途中には止めない。
fn move_edit_caret(edit: HWND, kind: CaretKind) {
    let text: Vec<u16> = window::edit_text().encode_utf16().collect();
    let len = text.len();
    let mut start = 0u32;
    let mut end = 0u32;
    // SAFETY: `EM_GETSEL` は、2 つの `u32` への書き込み可能なポインタを受け取る。
    unsafe {
        SendMessageW(
            edit,
            EM_GETSEL,
            (&raw mut start) as usize,
            (&raw mut end) as isize,
        )
    };
    let caret = (end as usize).min(len);
    let is_high = |i: usize| text.get(i).is_some_and(|u| (0xD800..0xDC00).contains(u));
    let is_low = |i: usize| text.get(i).is_some_and(|u| (0xDC00..0xE000).contains(u));
    let new = match kind {
        CaretKind::Home => 0,
        CaretKind::End => len,
        CaretKind::Left if caret == 0 => 0,
        CaretKind::Left if caret >= 2 && is_low(caret - 1) && is_high(caret - 2) => caret - 2,
        CaretKind::Left => caret - 1,
        CaretKind::Right if caret >= len => len,
        CaretKind::Right if is_high(caret) && is_low(caret + 1) => caret + 2,
        CaretKind::Right => caret + 1,
    };
    // SAFETY: 値だけを渡す。
    unsafe { SendMessageW(edit, EM_SETSEL, new, new as isize) };
}

/// 実行の計画を、別のスレッドで実行する。 完了は `WM_APP_LAUNCHED` で受ける。
fn launch(plan: LaunchPlan) {
    let parts = with_app(|a| {
        a.services.as_ref().map(|s| {
            (
                Arc::clone(&s.history),
                Arc::clone(&a.launches),
                a.show_gen,
                a.hwnd as isize,
            )
        })
    })
    .flatten();
    let Some((history, launches, started_gen, hwnd)) = parts else {
        return;
    };
    let sink: Arc<dyn HistorySink + Send + Sync> = history;
    // OS が、リンク先のない `.lnk` の検索などで、数秒かかることがある。 500 ミリ秒で完了しないときは、状態の行に示す
    // （全体レビュー A5、`ui/5.11`）。 前の実行の失敗の文は、ここで消す。
    with_app(|a| {
        a.launch_msg = None;
        a.launch_pending = true;
        a.starting = false;
    });
    if !window::start_starting_timer() {
        with_app(|a| a.starting = true);
    }
    window::relayout();
    ActionService::run(
        plan,
        sink,
        Box::new(move |report| {
            if let Ok(mut l) = launches.lock() {
                l.push((started_gen, report));
            }
            // SAFETY: ウィンドウが破棄済みなら、失敗するだけ。
            unsafe { PostMessageW(hwnd as HWND, WM_APP_LAUNCHED, 0, 0) };
        }),
    );
}

/// 実行の開始から 500 ミリ秒たった。 完了していなければ、`Starting...` を示す。
pub fn on_starting_delay() {
    let shown = with_app(|a| {
        a.starting = a.launch_pending;
        a.starting
    })
    .unwrap_or(false);
    if shown {
        window::relayout();
    }
}

/// この表示の回の実行が完了した。 `Starting...` の待ちと表示を終える。
fn finish_starting() {
    window::stop_starting_timer();
    let cleared = with_app(|a| {
        a.launch_pending = false;
        std::mem::take(&mut a.starting)
    })
    .unwrap_or(false);
    if cleared {
        window::relayout();
    }
}

/// 実行に関わる失敗（計画の失敗、実行の失敗）を、状態の行に示す。
fn show_error(text: String) {
    with_app(|a| a.launch_msg = Some(text));
    window::relayout();
}

/// 利用者が入力欄を変えた。 実行の失敗の文と、呼び出しキーの案内は、次の操作に移ったため消す。 実行中の `Starting...` は、
/// 残す。
pub fn on_user_edit() {
    let cleared = with_app(|a| {
        let hint = a.call_key_hint && !std::mem::replace(&mut a.hint_dismissed, true);
        a.launch_msg.take().is_some() || hint
    })
    .unwrap_or(false);
    if cleared {
        window::relayout();
    }
}

/// 実行の完了を取り込む。 すべて成功したら、ウィンドウを閉じる。 失敗があれば、閉じずに示す（昇格の取り消しは、示さない）。
/// 実行を始めた表示の回（`started_gen`）と、今の表示が異なる（閉じて開き直した、または閉じている）ときは、ウィンドウを閉じず、
/// 失敗は、一時の文でなく、警告（状態の行とログ）で示す（全体レビュー U27）。
pub fn on_launched() {
    let reports: Vec<(u64, LaunchReport)> =
        with_app(|a| a.launches.lock().ok().map(|mut l| std::mem::take(&mut *l)))
            .flatten()
            .unwrap_or_default();
    for (started_gen, report) in reports {
        save_history();
        // 存在しなかった対象は、その親フォルダーを再列挙して、索引から除く。
        for p in &report.remove_from_index {
            request_rescan_of(p.parent().unwrap_or(p.as_str()), p.as_str());
        }
        let diags = launch_diags(&report);
        let same_show = with_app(|a| a.visible && a.show_gen == started_gen).unwrap_or(false);
        if !same_show {
            report_diags(diags);
            continue;
        }
        finish_starting();
        if report.failed.is_empty() && report.cancelled == 0 {
            with_app(|a| a.selection.clear());
            window::hide_window();
        } else if !diags.is_empty() {
            let text = diags
                .iter()
                .map(Diag::render)
                .collect::<Vec<_>>()
                .join("  ");
            report_diags(diags);
            show_error(text);
        }
    }
}

fn request_rescan_of(dir: &str, full_path: &str) {
    with_app(|a| {
        let Some(svc) = a.services.as_ref() else {
            return;
        };
        let Some(w) = &svc.watch else { return };
        for index in 0..svc.set.len() {
            let present = svc
                .set
                .read(index)
                .is_some_and(|g| g.view().find(full_path).is_some());
            if present {
                w.request(furler_core::watch::scan::ScanRequest::Enumerate {
                    index,
                    scope: dir.to_string(),
                    replace: true,
                });
            }
        }
    });
}

/// 履歴を保存する（要求があるときだけ）。
pub fn save_history() {
    let parts = with_app(|a| {
        a.services
            .as_ref()
            .map(|s| (Arc::clone(&s.history), Arc::clone(&s.storage)))
    })
    .flatten();
    if let Some((h, st)) = parts {
        let mut bag = DiagBag::new();
        let saved = history::save_if_requested(&h, &mut lock_storage(&st), &mut bag);
        report_diags(bag.take());
        if saved {
            // 失敗した保存が再開した。 保存の失敗の警告を、状態の行から外す（要件 ui/5.7）。
            let resolved = with_app(|a| a.notice.resolve(STORE_WRITE_FAILED_ID)).unwrap_or(false);
            if resolved {
                redraw();
            }
        }
    }
}

/// 保存の失敗の警告の種類（`CommonDiag::StoreWriteFailed` の `id`）。
const STORE_WRITE_FAILED_ID: &str = "store.write_failed";

/// 履歴の消去の確認（英語。 Yes と No、既定は No）。
fn confirm_clear_history() -> bool {
    let Some(hwnd) = with_app(|a| {
        a.modal = true;
        a.hwnd
    }) else {
        return false;
    };
    let text = crate::fs_path::wide(
        "Clear all history? Programs will no longer be ranked by how often you run them.",
    );
    let title = crate::fs_path::wide("Furler");
    // SAFETY: 文字列は NUL で終わる UTF-16。 呼び出しの間、生きている。
    let answer = unsafe {
        MessageBoxW(
            hwnd,
            text.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        )
    };
    with_app(|a| a.modal = false);
    answer == IDYES
}

/// 設定ファイルのパスを開く（`ShellExecuteExW`。 関連付けがなければ、メモ帳）。
pub fn open_path(path: &std::path::Path) {
    let target = path.to_string_lossy().into_owned();
    let step = furler_core::actions::plan::LaunchStep {
        file: target.clone(),
        params: None,
        dir: String::new(),
        notify: Vec::new(),
        exact: None,
    };
    if crate::actions::shell::execute_step(&step, false).is_err() {
        let notepad = furler_core::actions::plan::LaunchStep {
            file: "notepad.exe".to_string(),
            params: Some(format!("\"{target}\"")),
            dir: String::new(),
            notify: Vec::new(),
            exact: None,
        };
        let _ = crate::actions::shell::execute_step(&notepad, false);
    }
}

/// 効果を実行する。
pub fn run_effect(effect: Effect) {
    match effect {
        Effect::HideWindow => window::hide_window(),
        Effect::Research => research(),
        Effect::ExecuteSelection => {
            let targets = with_app(|a| a.targets()).unwrap_or_default();
            match plan_open(&targets) {
                Ok(plan) => launch(plan),
                Err(e) => show_error(plan_error_text(e)),
            }
        }
        Effect::ExecuteRun => {
            let text = window::edit_text();
            // 得られなければ `USERPROFILE`。 空にすると、Furler の作業ディレクトリで実行する（要件 actions/4.5 と異なる）。
            let profile = crate::known_folders::profile_dir()
                .ok()
                .or_else(|| get_env("USERPROFILE"))
                .unwrap_or_default();
            match parse_run_input(&text, &get_env, &WinFs) {
                Some(input) => launch(plan_run(&input, &profile)),
                None => show_error(plan_error_text(
                    furler_core::actions::plan::PlanError::NothingToRun,
                )),
            }
        }
        Effect::ExecuteArgs => {
            let args = window::edit_text();
            // 方法は、選んだ方法。 選んでいない、または対象の方法にないときは、先頭（`actions/6.12`、`6.20`）。
            let chosen = with_app(|a| {
                a.args_target.clone().map(|t| {
                    let method = a
                        .settings
                        .args_policy
                        .pick(&t, a.chosen_method_name())
                        .cloned();
                    (t, method)
                })
            })
            .flatten();
            match chosen {
                Some((t, Some(method))) => match plan_args(&method, &t, &args, &WinFs) {
                    Ok(plan) => launch(plan),
                    Err(e) => show_error(plan_error_text(e)),
                },
                Some((_, None)) => show_error(plan_error_text(
                    furler_core::actions::plan::PlanError::ArgsNotSupported,
                )),
                None => {}
            }
        }
        Effect::EnterArgsMode => {
            // 選択があれば選択の 1 件を対象にする（`single_runnable` と同じ決め方）。 引数入力モードの間に、別の行で
            // 開始の機能を実行したときは、対象を、その行に替え、入力を空にする。 同じ行なら、入力を残す。
            // 通常のモードから入るときは、検索語を保存し、出るときに戻す。
            let text = window::edit_text();
            let changed = with_app(|a| {
                let in_args = a.args_target.is_some();
                // 方法の一覧を表示したまま入るとき（`ArgsKeepingList`）は、方法を選ぶ対象と、入る前の検索語を、引き継ぐ。
                // 引数入力モードの間は、選択（残っていても）でなく、現在の行を、対象にする（全体レビュー ACT-06、KEY-13）。
                let new = match &a.method_choice {
                    Some(choice) => Some(choice.target.clone()),
                    None if in_args => a.current_target(),
                    None => a.targets().into_iter().next(),
                };
                let changed = a.args_target != new;
                if !in_args {
                    let kept = a
                        .method_choice
                        .as_ref()
                        .and_then(|c| c.query_at_start.clone());
                    a.query_before_args = Some(kept.unwrap_or(text));
                }
                if changed {
                    if in_args {
                        a.selection.clear();
                    }
                    a.args_target = new;
                }
                changed
            })
            .unwrap_or(false);
            if changed {
                window::set_edit_text("");
                window::relayout();
            }
        }
        Effect::EnterMethodChoice => {
            // 通常のモードから入るときのために、入力欄の検索語を渡す（引数入力モードから入るときは、使わない）。
            let query = window::edit_text();
            with_app(|a| {
                let from_args = a.args_target.is_some();
                a.open_method_choice(from_args, query);
            });
            // ラベルが `Args[..]: 名前` から `External Launcher: 名前` に替わり、幅が変わるため、入力欄の位置を取り直す。
            window::relayout();
            redraw();
        }
        Effect::ConfirmMethodChoice => {
            with_app(|a| {
                a.confirm_method_choice();
                a.refresh_rows();
            });
            window::relayout();
            redraw();
        }
        Effect::CancelMethodChoice => {
            // 方法の一覧の間に届いた検索結果で、一覧が替わっていたときのため、行を引き直す（全体レビュー ACT-06）。
            let before = with_app(|a| {
                let before = a.method_choice.take().and_then(|c| c.query_at_start);
                a.refresh_rows();
                before
            })
            .flatten();
            window::relayout();
            redraw();
            // 通常のモードから入り、その間に検索語が変わっていたときは、検索し直す（モードの間は、検索しない）。
            if let Some(query) = before
                && window::edit_text() != query
            {
                research();
            }
        }
        Effect::ExecuteMethodChoice => {
            // 通常のモードから入った External Launcher モードで、選んだ方法を、引数なしで、すぐ実行する。
            let chosen = with_app(|a| {
                let choice = a.method_choice.take()?;
                let method = a
                    .settings
                    .args_policy
                    .pick(&choice.target, choice.current_name())
                    .cloned()?;
                Some((choice.target, method))
            })
            .flatten();
            window::relayout();
            match chosen {
                Some((target, method)) => match plan_args(&method, &target, "", &WinFs) {
                    Ok(plan) => launch(plan),
                    Err(e) => show_error(plan_error_text(e)),
                },
                None => show_error(plan_error_text(
                    furler_core::actions::plan::PlanError::ArgsNotSupported,
                )),
            }
        }
        Effect::LeaveArgsMode => {
            // 方法の一覧を表示したまま引数を入力していたときは、検索結果の一覧に触れていない（検索語も元のまま）。 検索し直すと、
            // 候補の位置が先頭に戻るため、しない。
            let list_untouched = with_app(|a| a.method_choice.is_some()).unwrap_or(false);
            let query = with_app(|a| {
                a.args_target = None;
                a.clear_args_method();
                a.query_before_args.take()
            })
            .flatten()
            .unwrap_or_default();
            restore_query(&query);
            window::relayout();
            if !list_untouched {
                research();
            }
        }
        Effect::ToggleSelect => {
            with_app(|a| {
                if let Some(t) = a.current_target() {
                    a.selection.toggle(t);
                }
            });
            redraw();
        }
        Effect::ClearSelection => {
            with_app(|a| a.selection.clear());
            redraw();
        }
        Effect::Move(kind) => move_list(kind),
        Effect::Caret(kind) => {
            if let Some(edit) = with_app(|a| a.edit) {
                move_edit_caret(edit, kind);
            }
        }
        Effect::CopyPath => {
            let paths: Vec<_> =
                with_app(|a| a.targets().into_iter().map(|t| t.path).collect()).unwrap_or_default();
            let owner = with_app(|a| a.hwnd as isize).unwrap_or(0);
            if !paths.is_empty() && !clipboard::set_text(owner, &path_text(&paths)) {
                report_diags(vec![Diag::new(
                    furler_core::actions::report::LaunchDiag::ClipboardFailed,
                    furler_core::common::diag::Detail::None,
                )]);
            }
        }
        Effect::RebuildIndex(i) => {
            with_app(|a| {
                if let Some(s) = &a.services {
                    s.request_rebuild(i);
                }
            });
        }
        Effect::SaveSnapshot => {
            let parts = with_app(|a| {
                a.services
                    .as_ref()
                    .map(|s| (Arc::clone(&s.set), Arc::clone(&s.storage)))
            })
            .flatten();
            if let Some((set, st)) = parts {
                let mut bag = DiagBag::new();
                furler_core::index::snapshot_mgr::save_all(&mut lock_storage(&st), &set, &mut bag);
                report_diags(bag.take());
            }
        }
        Effect::RequestClearHistory => {
            if confirm_clear_history() {
                with_app(|a| {
                    if let Some(s) = &a.services {
                        s.history.clear();
                    }
                });
                save_history();
                research();
            }
        }
        Effect::ReloadConfig => request_reload(),
        Effect::Quit => quit(),
        Effect::RunExternal(name) => {
            let (app_def, targets) = with_app(|a| {
                (
                    a.settings
                        .externals
                        .iter()
                        .find(|e| e.name == name)
                        .cloned(),
                    a.targets(),
                )
            })
            .unwrap_or((None, Vec::new()));
            if let Some(def) = app_def {
                match plan_external(&def, &targets, &WinFs) {
                    Ok(plan) => launch(plan),
                    Err(e) => show_error(plan_error_text(e)),
                }
            }
        }
        // 種類の絞り込みの切り替えは、続く `Research` で、入力を変えずに要求を出し直す（`search/6.3`）。
        Effect::SwitchedSearchMode(_)
        | Effect::SwitchedKindFilter(_)
        | Effect::SwitchedIndex(_)
        | Effect::EnteredRunMode
        | Effect::LeftRunMode => {
            window::relayout();
        }
    }
}

/// 入力欄に、検索語を戻し、カーソルを末尾に置く。
fn restore_query(query: &str) {
    window::set_edit_text(query);
    if let Some(edit) = with_app(|a| a.edit) {
        move_edit_caret(edit, CaretKind::End);
    }
}

fn move_list(kind: MoveKind) {
    let label_changes = with_app(|a| match a.method_choice.as_mut() {
        Some(choice) => {
            choice.list.apply_move(kind);
            // 方法の一覧を表示したまま引数を入力している間は、強調中の方法がラベルに出る。
            a.controller.mode() == furler_core::keys::controller::UiMode::Args
        }
        None => {
            a.list.apply_move(kind);
            a.refresh_rows();
            false
        }
    })
    .unwrap_or(false);
    if label_changes {
        window::relayout();
    }
    redraw();
}

/// 機能を実行する（キー、メニュー、マウスから）。
pub fn dispatch_action(action: &Action) {
    let effects = with_app(|a| {
        let ctx = a.ctx();
        a.controller.dispatch(action, &ctx)
    })
    .unwrap_or_default();
    // External Launcher モードと引数入力を開始できなかったときは、理由を示す（効かないのか、押せていないのかを、区別できるように）。
    if effects.is_empty()
        && let Some(mode) = with_app(|a| a.controller.mode())
    {
        let reason = match action {
            Action::StartExternalLauncher => {
                furler_core::ui::messages::external_launcher_unavailable_text(mode)
            }
            // 対象がないとき（候補が空）は、理由を示さない。
            Action::StartArgsInput if with_app(|a| a.current_target().is_some()) == Some(true) => {
                furler_core::ui::messages::args_input_unavailable_text(mode)
            }
            _ => None,
        };
        if let Some(text) = reason {
            show_error(text.to_string());
        }
    }
    for e in effects {
        run_effect(e);
    }
}

/// 設定の再読み込みを要求する。 画面のスレッドのメッセージとして投稿し、未処理の要求がある間の要求は、1 回にまとめる。
/// 再読み込みは、走査スレッドの停止とサービスの再起動を含み、1 回が重い。 処理の間に溜まった要求を、すべて実行しないため。
pub fn request_reload() {
    let hwnd = with_app(|a| {
        if a.reload_pending {
            return None;
        }
        a.reload_pending = true;
        Some(a.hwnd)
    })
    .flatten();
    let Some(hwnd) = hwnd else {
        return;
    };
    // SAFETY: 自分のウィンドウへ、パラメーターのない自作のメッセージを投稿する。
    let posted = unsafe { PostMessageW(hwnd, super::services::WM_APP_RELOAD, 0, 0) };
    if posted == 0 {
        // 投稿に失敗したら、印を残さない（次の要求を受け付ける）。
        with_app(|a| a.reload_pending = false);
    }
}

/// 設定ファイルを読み直して、反映する（要件 4.1〜4.4）。 直接の呼び出しは、`request_reload` を経由しない（起動の直後など）。
pub fn reload() {
    let parts = with_app(|a| {
        a.services.as_ref().map(|s| {
            (
                Arc::clone(&s.storage),
                Arc::clone(&s.history),
                a.applied.clone(),
            )
        })
    })
    .flatten();
    let Some((storage, history, applied)) = parts else {
        return;
    };
    let mut bag = DiagBag::new();
    let load = config_read::load(&lock_storage(&storage), &mut bag);
    let env = ReadEnv {
        lookup: &get_env,
        fs: &WinFs,
        root: &WinRootProbe,
    };
    let mut new = settings_from_load(&load, &env, &mut bag);
    apply_overrides(&mut new, with_app(|a| a.overrides).unwrap_or_default());
    match plan_reload(&load, &applied, &new.indexes, &new.hotkeys) {
        ReloadDecision::Keep { reason } => {
            // 構文の誤りなどの診断は、読み取りで出ている。 維持したことを加える。
            let mut d = bag.take();
            d.push(reason.diag());
            report_diags(d);
        }
        ReloadDecision::Apply(plan) => {
            // 新しい設定を、現在のサービスに入れ替える。 定義が変わらないインデックスは、メモリのデータを引き継ぐ
            // （保存、復元、走査をしない）。 変わった、または新しいインデックスだけが、スナップショットの復元か作成を行う
            // （要件 4.3）。 なくなったインデックスのスナップショットは、新しいサービスの開始で削除される。
            let old = with_app(|a| a.services.take()).flatten();
            let hwnd = with_app(|a| a.hwnd);
            let (Some(old), Some(hwnd)) = (old, hwnd) else {
                return;
            };
            // 適用する設定の下限を、この後の追記より先に効かせる（`nfr/6.8`）。 設定を維持する場合は、変えない。
            old.log.set_level(new.log_level);
            history.set_enabled(new.history.enabled);
            // 無効で始めて、有効にしたとき、履歴ファイルを読む（読み込み済みなら、何もしない。 全体レビュー SRCH-10）。
            {
                let st = lock_storage(&old.storage);
                furler_core::history::restore_if_needed(&history, &st, &mut bag);
            }
            let services = old.restart(&new, &plan.keep, hwnd, &mut bag);
            let (hotkey_results, hook_result, restore) = with_app(|a| {
                // 通常のモード以外（実行、引数入力）だった場合、入力欄は検索語でない。 モードを初期にするため、
                // 引数入力モードに入る前の検索語（なければ空）に戻す。
                // 通常のモードから入った External Launcher モードでは、入る前の検索語に戻す（空にしない。 全体レビュー ACT-06）。
                let restore = (a.controller.mode()
                    != furler_core::keys::controller::UiMode::Normal)
                    .then(|| {
                        a.query_before_args
                            .take()
                            .or_else(|| {
                                a.method_choice
                                    .as_ref()
                                    .and_then(|c| c.query_at_start.clone())
                            })
                            .unwrap_or_default()
                    });
                a.args_target = None;
                a.clear_args_method();
                a.query_before_args = None;
                a.services = Some(services);
                a.controller.reconfigure(
                    furler_core::search::mode::ModeState::new(&new.search.modes),
                    new.indexes.indexes.len(),
                    new.indexes.default,
                );
                a.rows_shown = new.ui.rows;
                a.list.set_rows(usize::from(a.rows_shown));
                a.ime.set_live(new.ui.ime_live);
                a.settings = new.clone();
                a.selection.clear();
                a.list.clear();
                a.rows.clear();
                a.current_rs = None;
                a.error = None;
                a.launch_msg = None;
                a.starting = false;
                a.hint_dismissed = false;
                a.notice.clear();
                let results = a.hotkeys.apply(&new.hotkeys);
                // システムが時間切れでフックを外した場合に備え、解除してから設置し直す（要件 6.10）。
                a.hook.reset();
                crate::hook::set_win_tap(new.win_tap_mode, new.win_tap_window_ms);
                let hook = a.hook.apply(&new.hook_hotkeys);
                // 登録に成功したキーだけを、適用済みにする（起動時と同じ。 全体レビュー A9）。
                a.applied = AppliedState::from_config(&new.indexes, &a.hotkeys.registered());
                (results, hook, restore)
            })
            .unwrap_or_default();
            if let Some(query) = restore {
                restore_query(&query);
            }
            for r in &hotkey_results {
                if let crate::hotkey::HotkeyStatus::Failed(code) = r.status {
                    bag.push(hotkey_register_failed(&r.chord, code));
                }
            }
            if let crate::hook::HookResult::Failed(code) = hook_result {
                bag.push(hotkey_hook_failed(code));
            }
            let no_call_key = crate::hook::no_call_key(&hotkey_results, hook_result);
            with_app(|a| a.call_key_hint = no_call_key);
            let mut diags = with_app(|a| {
                let mut d = a.rebuild_resources();
                d.extend(a.height_diags());
                d
            })
            .unwrap_or_default();
            diags.extend(bag.take());
            window::apply_reloaded_look();
            report_diags(diags);
            research();
            window::relayout();
            if no_call_key {
                window::show_window();
            }
        }
    }
}

/// 終了する。 スナップショットと履歴を保存して、ウィンドウを破棄する（要件 5.1）。
pub fn quit() {
    let old = with_app(|a| a.services.take()).flatten();
    let hwnd = with_app(|a| {
        a.tray.remove();
        a.hwnd
    });
    save_history_final(old.as_ref());
    // 縮小した画像は、終了の処理の中で書く（`ui/12.8`）。
    with_app(|a| {
        if let Some(icons) = &mut a.icons {
            icons.save_now();
        }
    });
    if let Some(old) = old {
        let mut bag = DiagBag::new();
        old.stop(true, &mut bag);
    }
    if let Some(h) = hwnd {
        // SAFETY: このスレッドのウィンドウ。 `WM_DESTROY` で、メッセージ ループを終える。
        unsafe { DestroyWindow(h) };
    }
}

fn save_history_final(svc: Option<&Services>) {
    if let Some(s) = svc {
        let mut bag = DiagBag::new();
        history::save_if_requested(&s.history, &mut lock_storage(&s.storage), &mut bag);
        s.write_log(&bag.take());
    }
}

/// ウィンドウを表示している間の、1 秒ごとの処理。 自動で外す警告（読めないフォルダーなど）の、表示した時間を数える。
pub fn notice_tick() {
    let changed = with_app(|a| {
        let limit = a.settings.ui.auto_dismiss_after();
        let notice_changed = a.notice.tick(std::time::Duration::from_secs(1), limit);
        // 走査の作業の状態が変わったら、状態の行を描き直す（表示中は、1 秒以内に反映する。 全体レビュー WIN-03）。
        let now = a.live_activity();
        let activity_changed = now != a.activity;
        a.activity = now;
        notice_changed || activity_changed
    })
    .unwrap_or(false);
    if changed {
        redraw();
    }
}

/// 一定間隔の保守（スナップショットの保存期限、背景の診断、作業の状態）。
pub fn maintenance_tick() {
    let diags = with_app(|a| {
        let mut bag = DiagBag::new();
        if let Some(s) = &a.services {
            s.save_due_snapshots(&mut bag);
        }
        bag.take()
    });
    if let Some(diags) = diags {
        report_diags(diags);
    }
    drain_diags();
    save_history();
    with_app(|a| {
        if let Some(icons) = &mut a.icons {
            icons.save_if_due();
        }
    });
    report_icon_results();
    redraw();
}
