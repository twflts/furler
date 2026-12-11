//! 入力ボックスのラベル（`ui/3.12`、`3.17`）。

use crate::keys::controller::UiMode;

/// モードごとのラベルの文字列。 通常のモードは `None`。
///
/// - 実行モード: `Run:`
/// - 引数入力モード: `Args: <名前>`。 対象の方法が 2 つ以上あるときは、現在の方法を示す `Args[<方法>]: <名前>`
/// - External Launcher モード: `External Launcher: <名前>`
///
/// `target_name` は、引数入力の対象のファイル名。 `method` は、対象の方法が 2 つ以上あるときの、現在の方法の名前。
#[must_use]
pub fn mode_label(mode: UiMode, target_name: &str, method: Option<&str>) -> Option<String> {
    match mode {
        UiMode::Normal => None,
        UiMode::Run => Some("Run:".to_string()),
        UiMode::ExternalLauncher => Some(format!("External Launcher: {target_name}")),
        UiMode::Args => Some(match method {
            Some(method) => format!("Args[{method}]: {target_name}"),
            None => format!("Args: {target_name}"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_3_17_each_mode_has_its_own_label() {
        assert_eq!(mode_label(UiMode::Normal, "a.txt", Some("Vim")), None);
        assert_eq!(
            mode_label(UiMode::Run, "a.txt", Some("Vim")).as_deref(),
            Some("Run:")
        );
        assert_eq!(
            mode_label(UiMode::Args, "a.txt", None).as_deref(),
            Some("Args: a.txt")
        );
        assert_eq!(
            mode_label(UiMode::Args, "a.txt", Some("Vim")).as_deref(),
            Some("Args[Vim]: a.txt")
        );
        // External Launcher モードは、方法を一覧に示すため、ラベルに方法を含めない。
        assert_eq!(
            mode_label(UiMode::ExternalLauncher, "a.txt", Some("Vim")).as_deref(),
            Some("External Launcher: a.txt")
        );
    }
}
