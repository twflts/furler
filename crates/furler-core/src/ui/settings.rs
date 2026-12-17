//! `[ui]` の設定の読み取り（`ui/3.3`、`3.4`、`7.5`、`9.1`、`9.7`、`9.9`、`9.15`、`11.1`、`11.11`、`12.1`、`12.15`）。 `[[ui.list.line]]` と `[[ui.status.line]]` は `rowfmt` が読む。

use super::decor::RowOptions;
use super::fontcfg::{AreaFontSet, FontConfig, FontProbe, FontSources, resolve_fonts};
use super::geometry::{PlacementSettings, read_placement};
use super::iconcache::DEFAULT_ENTRIES;
use super::iconscale::IconScaling;
use super::layout::{SizeSpec, Spacing};
use super::rowfmt::Format;
use super::style::{
    Backdrop, Corner, UiStyle, UserOpacity, UserSpacing, effective_backdrop, effective_corner,
    item_corner_radius, resolve_spacing, style_fonts,
};
use super::textstyle::{ColorSpec, Decor, Patch};
use super::theme::{InputUserColors, Rgb, ThemeSetting, UserColors, UserStyle};
use super::wincolor::{ColorValue, WindowsColor, parse_color_value};
use crate::common::config_read::{ConfigDoc, Section};
use crate::common::diag::{CommonDiag, Diag, DiagBag, DiagKind, Severity, key_detail};

/// 画面の診断。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiDiag {
    /// `theme` の値が未知。
    ThemeUnknown,
    /// 色の指定が不正。
    ColorInvalid,
    /// 指定した書体がすべてない。
    FontMissing,
    /// 行の書式が不正。
    RowInvalid,
    /// 状態の書式が不正。
    StatusInvalid,
    /// 描画の資源（ブラシ、フォント、ビットマップ）の作成に失敗した。
    ResourceFailed,
    /// 行か入力欄の高さの指定が、文字（行では、アイコンも）を切らずに描くには小さい（`ui/11.8`）。
    HeightRaised,
    /// Windows が背景の素材の指定、またはフレームの拡張を受け付けなかった（`ui/13.9`）。
    BackdropUnsupported,
    /// Windows が角の形の指定を受け付けなかった（`ui/13.9`）。
    CornerUnsupported,
    /// 背景の素材を指定したが、すべての部分の背景の不透明度が 100 で、素材が見えない（`ui/13.6`）。
    BackdropHidden,
    /// 背景の素材を使わない間に、背景の不透明度が指定されている（`ui/13.19`）。
    OpacityIgnored,
    /// 関連付けとイメージ リストの変更の通知を登録できなかった（`ui/3.15`。 ログだけに残す）。
    ShellNotifyFailed,
    /// 縮小した画像の保存のファイルを書けなかった（`ui/12.8`。 起動中に 1 回だけ表示し、保存をやめる）。
    IconCacheWriteFailed,
    /// 縮小した画像の保存のファイルを使えなかった（`ui/12.11`。 ログだけに残す。 次の保存で上書きする）。
    IconCacheUnreadable,
    /// 縮小した画像の保存のファイルを読み込んだ（件数。 ログだけに残す）。
    IconCacheLoaded,
    /// 装飾の規則の結果、拡張子が直前の文字と区別できなくなり、下線を補った（`ui/14.10`）。
    ExtPlainRestored,
    /// Windows の色（アクセント カラー）を取得できず、その項目に既定の色を使う（`ui/15.9`）。
    WindowsColorUnavailable,
    /// Windows の色の変更の通知を受けた（`ui/15.8`。 ログだけに残す。 どの通知で届くかを、実機で確かめるため）。
    ColorChangeReceived,
    /// `modern` のダークの背景と文字の取得元（`ui/16.12`。 ログだけに残す。 `os` か `fixed`）。
    DarkColorsSource,
    /// `[ui.window.placement] monitor` の番号に該当するモニターがない。 前面のウィンドウのモニターを使う（`window-placement/3.4`）。
    MonitorUnavailable,
    /// モニターの一覧を得られず、前面のウィンドウのモニターを使った（`window-placement/3.2`。 ログだけに残す）。
    MonitorEnumFailed,
}

impl DiagKind for UiDiag {
    fn id(self) -> &'static str {
        match self {
            Self::ThemeUnknown => "ui.theme_unknown",
            Self::ColorInvalid => "ui.color_invalid",
            Self::FontMissing => "ui.font_missing",
            Self::RowInvalid => "ui.row_invalid",
            Self::StatusInvalid => "ui.status_invalid",
            Self::ResourceFailed => "ui.resource_failed",
            Self::HeightRaised => "ui.height_raised",
            Self::BackdropUnsupported => "ui.backdrop_unsupported",
            Self::CornerUnsupported => "ui.corner_unsupported",
            Self::BackdropHidden => "ui.backdrop_hidden",
            Self::OpacityIgnored => "ui.opacity_ignored",
            Self::ShellNotifyFailed => "ui.shell_notify_failed",
            Self::IconCacheWriteFailed => "ui.icon_cache_write_failed",
            Self::IconCacheUnreadable => "ui.icon_cache_unreadable",
            Self::IconCacheLoaded => "ui.icon_cache_loaded",
            Self::ExtPlainRestored => "ui.ext_plain_restored",
            Self::WindowsColorUnavailable => "ui.windows_color_unavailable",
            Self::ColorChangeReceived => "ui.color_change_received",
            Self::DarkColorsSource => "ui.dark_colors_source",
            Self::MonitorUnavailable => "ui.monitor_unavailable",
            Self::MonitorEnumFailed => "ui.monitor_enum_failed",
        }
    }

    fn severity(self) -> Severity {
        match self {
            Self::IconCacheLoaded | Self::ColorChangeReceived | Self::DarkColorsSource => {
                Severity::Info
            }
            _ => Severity::Warn,
        }
    }

    fn message(self) -> &'static str {
        match self {
            Self::ThemeUnknown => "Unknown theme. The system theme is used.",
            Self::ColorInvalid => "Invalid color. The theme color is used.",
            Self::FontMissing => {
                "None of the listed fonts is installed. The next setting or the system font is used."
            }
            Self::RowInvalid => "Invalid result row format. The default format is used.",
            Self::StatusInvalid => "Invalid status line format. The default format is used.",
            Self::ResourceFailed => {
                "A drawing resource could not be created. The previous one is kept."
            }
            Self::HeightRaised => {
                "The height is too small for the text and icons. The required height is used."
            }
            Self::BackdropUnsupported => {
                "This version of Windows cannot show the backdrop. It is turned off."
            }
            Self::CornerUnsupported => "This version of Windows cannot round the window corners.",
            Self::BackdropHidden => "The backdrop is hidden because every part is opaque.",
            Self::OpacityIgnored => {
                "The area opacity settings have no effect without a translucent backdrop."
            }
            Self::ShellNotifyFailed => {
                "File type changes cannot be watched. Icons are updated after a restart."
            }
            Self::IconCacheWriteFailed => {
                "Downscaled icons cannot be saved. They are kept only until Furler exits."
            }
            Self::IconCacheUnreadable => {
                "The saved icon file cannot be used. It is replaced at the next save."
            }
            Self::IconCacheLoaded => "Saved icons were loaded.",
            Self::ExtPlainRestored => {
                "The file extension was made distinct because its style matched the rest of the name."
            }
            Self::WindowsColorUnavailable => {
                "A Windows color could not be read. The default color is used for this item."
            }
            Self::ColorChangeReceived => "A Windows color change notification was received.",
            Self::DarkColorsSource => "The source of the dark theme background and text colors.",
            Self::MonitorUnavailable => {
                "The monitor set in the settings is not connected. The monitor of the active window is used."
            }
            Self::MonitorEnumFailed => {
                "The monitors could not be listed. The monitor of the active window is used."
            }
        }
    }

    fn log_only(self) -> bool {
        matches!(self, Self::DarkColorsSource | Self::MonitorEnumFailed)
    }
}

/// 候補の行数の範囲。
pub const ROWS_MIN: i64 = 1;
/// 候補の行数の上限。
pub const ROWS_MAX: i64 = 30;

/// 読めないフォルダーの警告を、表示する秒数の範囲。 0 は、自動で外さない。
pub const UNREADABLE_WARNING_SECONDS_MAX: i64 = 3600;

/// `[ui.window] padding` の上限（96 DPI の画素）。
pub const WINDOW_PADDING_MAX: i64 = 64;
/// `[ui.window] border_width` の上限。
pub const BORDER_WIDTH_MAX: i64 = 8;
/// `[ui.window] gap` の上限。
pub const GAP_MAX: i64 = 32;
/// 不透明度（`background_opacity`、`margin_opacity`、`selected_background_opacity`）の上限（%。 `ui/13.14`）。
pub const OPACITY_MAX: i64 = 100;
/// `[ui.window] window_opacity`（`layered` の全体の不透明度。 %）の範囲（`ui/17.3`）。 下限は、ウィンドウを見失わないための値。
pub const WINDOW_OPACITY_RANGE: std::ops::RangeInclusive<i64> = 10..=100;
/// `window_opacity` の既定（%。 `ui/17.3`）。
pub const WINDOW_OPACITY_DEFAULT: u8 = 80;
/// `[ui.input] padding_x`、`padding_y` の上限。
pub const INPUT_PADDING_MAX: i64 = 32;
/// `[ui.input] label_gap` の上限。
pub const LABEL_GAP_MAX: i64 = 32;
/// `row_padding` の上限（一覧と状態）。
pub const ROW_PADDING_MAX: i64 = 16;
/// `line_spacing` の上限（一覧と状態）。
pub const LINE_SPACING_MAX: i64 = 32;
/// `[ui] icon_size`、`icon_min_size` の範囲（96 DPI の画素。 `ui/11.11`）。
pub const ICON_SIZE_RANGE: std::ops::RangeInclusive<i64> = 12..=64;
/// `[ui.list] row_height` の範囲。
pub const ROW_HEIGHT_RANGE: std::ops::RangeInclusive<i64> = 12..=128;
/// `[ui.input] height` の範囲。
pub const INPUT_HEIGHT_RANGE: std::ops::RangeInclusive<i64> = 16..=128;
/// `[ui] icon_cache_entries` の範囲（`ui/12.7`）。 下限は、表示する行の上限（30）を下回らないための値。
pub const ICON_CACHE_ENTRIES_RANGE: std::ops::RangeInclusive<i64> = 32..=65536;

/// `[ui.window]`（96 DPI の画素）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowSettings {
    /// ウィンドウの縁から中身まで。 枠の太さを含む。 `None` はスタイルの既定（`ui/13.2`。 以下の寸法も同じ）。
    pub padding: Option<u8>,
    /// 枠の太さ。 0 は枠なし。 入力ボックスの枠の引き継ぎ先でもある。
    pub border_width: Option<u8>,
    /// 入力ボックス、一覧、状態の間。
    pub gap: Option<u8>,
    /// 移動した位置を、モニターごとに保存し、次の表示で使う（`ui/10.1`。 既定は偽）。
    pub remember_position: bool,
    /// Windows 標準のタイトルバーを表示する（`ui/10.1`。 既定は偽）。
    pub title_bar: bool,
    /// 角の形（`ui/13.5`）。 `None` はスタイルの既定。
    pub corner: Option<Corner>,
    /// 背景の素材（`ui/13.6`）。 `None` はスタイルの既定（どちらのスタイルも素材なし）。
    pub backdrop: Option<Backdrop>,
    /// 領域の中の背景の不透明度の、全体の既定（%。 `ui/13.14`）。
    pub background_opacity: Option<u8>,
    /// マージンの背景の不透明度の、全体の既定（%）。 `None` は `background_opacity` を引き継ぐ。
    pub margin_opacity: Option<u8>,
    /// `backdrop = "layered"` の、ウィンドウの全体の不透明度（%。 10〜100。 `ui/17.3`）。 `None` は既定の 80。
    pub window_opacity: Option<u8>,
    /// 表示するモニター、大きさ、位置（`[ui.window.placement]`。 `window-placement`）。
    pub placement: PlacementSettings,
}

/// 入力ボックスのラベルの種類（`Args:` と `Run:`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelKind {
    /// 引数入力モード（`Args: <名前>`）。
    Args,
    /// 実行モード（`Run:`）。
    Run,
}

/// `[ui.input.label]`、`[ui.input.label.args]`、`[ui.input.label.run]`（`ui/14.12`）。 指定した属性だけを持つ。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LabelStyle {
    /// 共通の指定。
    pub common: Patch,
    /// 引数入力モードの指定。 共通の指定に重ねる。
    pub args: Patch,
    /// 実行モードの指定。 共通の指定に重ねる。
    pub run: Patch,
}

impl LabelStyle {
    /// モードごとの装飾。 共通の指定に、モードの指定を、属性ごとに重ねる。
    /// 色の指定がないとき（`ColorSpec::Default`）は、`[ui.input.colors] label` の色を使う（描画側）。
    #[must_use]
    pub fn resolve(&self, kind: LabelKind) -> Decor {
        let specific = match kind {
            LabelKind::Args => &self.args,
            LabelKind::Run => &self.run,
        };
        specific.apply(self.common.apply(Decor::default()))
    }

    /// どれかの指定が、斜体を指定しているか。
    #[must_use]
    pub fn uses_italic(&self) -> bool {
        [&self.common, &self.args, &self.run]
            .iter()
            .any(|p| p.italic == Some(true))
    }
}

/// `[ui.input]`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputSettings {
    /// 入力ボックスの枠の太さ。 `None` は `[ui.window] border_width`、なければスタイルの既定。
    pub border_width: Option<u8>,
    /// 入力ボックスの内側の左右。
    pub padding_x: Option<u8>,
    /// 入力ボックスの内側の上下。
    pub padding_y: Option<u8>,
    /// ラベル（`Args: ...`、`Run:`）と入力欄の文字の間隔（`ui/9.16`）。
    pub label_gap: Option<u8>,
    /// ラベルの装飾（`ui/14.12`）。
    pub label: LabelStyle,
    /// 入力ボックスの高さ（`ui/11.7`）。
    pub height: SizeSpec,
    /// 入力ボックスの下端のフォーカスの線（`ui/16.6`）。 `None` は、スタイルの既定（`modern` は線あり）。
    pub focus_line: Option<bool>,
    /// 書体。 `cjk_faces` は読まない（入力欄は 1 つの書体）。
    pub font: FontConfig,
    /// 色。
    pub colors: InputUserColors,
    /// 入力ボックスの中の背景の不透明度（%。 `ui/13.14`）。
    pub background_opacity: Option<u8>,
    /// 入力欄の区画のマージンの不透明度（%）。
    pub margin_opacity: Option<u8>,
}

/// `[ui.list]`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListSettings {
    /// 候補 1 件の上下の余白。
    pub row_padding: Option<u8>,
    /// 1 行の、文字の高さに足す高さ。
    pub line_spacing: Option<u8>,
    /// 候補 1 件の高さ（`ui/11.5`、`11.6`）。
    pub row_height: SizeSpec,
    /// 書体。
    pub font: FontConfig,
    /// `[ui.list.font] same_as_input`。 一覧の `face` と `size` の引き継ぎ先を、入力ボックスにする。
    pub same_as_input: bool,
    /// 色。
    pub colors: UserColors,
    /// 一覧（入力欄の下の 1 行を含む）の中の背景の不透明度（%。 `ui/13.14`）。
    pub background_opacity: Option<u8>,
    /// 一覧の区画のマージンの不透明度（%）。
    pub margin_opacity: Option<u8>,
    /// 選択した行の背景の不透明度（%。 `ui/13.17`）。 全体の既定を引き継がない。
    pub selected_background_opacity: Option<u8>,
    /// 選択した行の背景を、一覧の背景に混ぜる割合（%。 `ui/15.4`）。 `None` は、指定なし（名前なら 20、それ以外 100）。
    pub selected_background_strength: Option<u8>,
    /// 選択した行の左端の棒（`ui/15.7`）。 `None` は、スタイルの既定（`modern` は棒、`classic` は棒なし。 `ui/16.2`）。
    pub selection_indicator: Option<SelectionIndicator>,
    /// ポインタの下の行（選択していない行）の塗り（`ui/16.4`）。 `None` は、スタイルの既定（`modern` は塗る）。
    pub hover: Option<bool>,
    /// 棒の幅（96 DPI の画素。 `ui/15.7`）。 `None` は既定（3）。
    pub selection_indicator_width: Option<u8>,
}

/// 選択した行の指標（`[ui.list] selection_indicator`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectionIndicator {
    /// 描かない。
    #[default]
    None,
    /// 左端の縦の棒。
    Bar,
}

impl SelectionIndicator {
    /// 設定の名前から。 前後の空白を除き、大文字小文字を区別しない。
    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" => Some(Self::None),
            "bar" => Some(Self::Bar),
            _ => None,
        }
    }
}

/// 指標の棒の幅の範囲（96 DPI の画素。 `ui/15.7`）。
pub const INDICATOR_WIDTH_RANGE: std::ops::RangeInclusive<i64> = 1..=8;
/// 指標の棒の幅の既定（96 DPI の画素）。
pub const INDICATOR_WIDTH_DEFAULT: u8 = 3;

/// `[ui.status]` の外観。 書式（`[[ui.status.line]]`）は、`rowfmt` が読む。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusSettings {
    /// 状態の領域を表示するか（`ui/9.17`）。 偽のとき、領域と前の間隔を配置から除く。
    pub visible: bool,
    /// 状態の上下の余白。
    pub row_padding: Option<u8>,
    /// 1 行の、文字の高さに足す高さ。
    pub line_spacing: Option<u8>,
    /// 書体。
    pub font: FontConfig,
    /// 色。
    pub colors: UserColors,
    /// 状態の行の中の背景の不透明度（%。 `ui/13.14`）。
    pub background_opacity: Option<u8>,
    /// 状態の行の区画のマージンの不透明度（%）。
    pub margin_opacity: Option<u8>,
    /// 既定の装飾（選択の記号と警告の色）を使うか（`[ui.status] default_decoration`。 `config-redesign/9.4`）。
    pub default_decoration: bool,
}

/// `[ui]` の設定。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiSettings {
    /// 候補の行数。
    pub rows: u8,
    /// 候補の一覧に、縦のスクロールバーを表示する（`[ui.list] scrollbar`。 `list-scrollbar/1.1`。 既定は偽）。
    pub scrollbar: bool,
    /// アイコンを表示する。
    pub icons: bool,
    /// アイコンの大きさ（`ui/11.1`）。
    pub icon_size: SizeSpec,
    /// 自動のときの、アイコンの最小の大きさ（96 DPI の画素。 `ui/11.2`）。
    pub icon_min_size: u8,
    /// アイコンの縮小の方式（`ui/12.1`）。
    pub icon_scaling: IconScaling,
    /// 縮小した画像を、メモリに保持する数の上限（`ui/12.7`）。
    pub icon_cache_entries: u32,
    /// 縮小した画像の保存先（環境変数を展開した、ドライブ文字で始まる絶対パス）。 `None` は既定の保存先（`ui/12.8`）。
    pub icon_cache_dir: Option<String>,
    /// 他のウィンドウがアクティブになったとき、閉じる。
    pub close_on_blur: bool,
    /// テーマ。
    pub theme: ThemeSetting,
    /// 外観のスタイル（`ui/13.1`）。
    pub style: UiStyle,
    /// 変換中も検索を更新する。
    pub ime_live: bool,
    /// フォント。 全領域の既定（`[ui.font]`）。
    pub font: FontConfig,
    /// 利用者が指定した色。 全領域の既定（`[ui.colors]`）。
    pub colors: UserColors,
    /// ウィンドウの余白と枠。
    pub window: WindowSettings,
    /// 入力ボックス。
    pub input: InputSettings,
    /// 候補の一覧。
    pub list: ListSettings,
    /// 状態の外観。
    pub status: StatusSettings,
    /// 候補の行の装飾の指定（`[ui.list]` の `default_decoration` と `allow_plain_extension`。 `ui/14.9`、`14.11`）。
    pub row: RowOptions,
    /// 読めないフォルダーがあるという警告を、画面に出すか。 偽なら、ログにだけ残す。
    pub unreadable_warning: bool,
    /// その警告を、画面に表示する秒数（ウィンドウを開いている間の合計）。 0 なら、自動で外さない（解消まで残る）。
    pub unreadable_warning_seconds: u16,
}

impl UiSettings {
    /// 状態の行の装飾の指定（`[ui.status] default_decoration`。 拡張子の補いの許可は、候補の行と同じ設定を使う）。
    #[must_use]
    pub fn status_row_options(&self) -> RowOptions {
        RowOptions {
            defaults: self.status.default_decoration,
            allow_plain_extension: self.row.allow_plain_extension,
        }
    }

    /// 余白と枠の太さ（96 DPI の画素）。
    #[must_use]
    pub fn spacing(&self) -> Spacing {
        let r = resolve_spacing(self.style, &self.user_spacing());
        Spacing {
            window_padding: i32::from(r.window_padding),
            border_width: i32::from(r.window_border),
            input_border_width: i32::from(r.input_border),
            gap: i32::from(r.gap),
            input_padding_x: i32::from(r.input_padding_x),
            input_padding_y: i32::from(r.input_padding_y),
            input_label_gap: i32::from(r.input_label_gap),
            list_row_padding: i32::from(r.list_row_padding),
            list_line_spacing: i32::from(r.list_line_spacing),
            status_row_padding: i32::from(r.status_row_padding),
            status_line_spacing: i32::from(r.status_line_spacing),
            status_visible: self.status.visible,
            list_row_height: self.list.row_height,
            input_height: self.input.height,
        }
    }

    /// 斜体のフォントを作るか。 候補の行、状態の行、ラベルのどれかが斜体を指定しているとき、真（`ui/14.13`）。
    #[must_use]
    pub fn uses_italic(&self, row_format: &Format, status_format: &Format) -> bool {
        row_format.uses_italic() || status_format.uses_italic() || self.input.label.uses_italic()
    }

    /// 利用者が指定した寸法。 指定のない項目は `None`。
    #[must_use]
    pub fn user_spacing(&self) -> UserSpacing {
        UserSpacing {
            window_padding: self.window.padding,
            window_border: self.window.border_width,
            gap: self.window.gap,
            input_border: self.input.border_width,
            input_padding_x: self.input.padding_x,
            input_padding_y: self.input.padding_y,
            input_label_gap: self.input.label_gap,
            list_row_padding: self.list.row_padding,
            list_line_spacing: self.list.line_spacing,
            status_row_padding: self.status.row_padding,
            status_line_spacing: self.status.line_spacing,
        }
    }

    /// 角の形（利用者の指定、スタイルの既定の順。 `ui/13.5`）。
    #[must_use]
    pub fn corner(&self) -> Corner {
        effective_corner(self.window.corner, self.style)
    }

    /// 背景の素材（利用者の指定、スタイルの既定の順。 ハイ コントラストの間は使わない。 `ui/13.6`、`13.10`）。
    #[must_use]
    pub fn backdrop(&self, high_contrast: bool) -> Backdrop {
        effective_backdrop(self.window.backdrop, high_contrast)
    }

    /// 利用者が指定した背景の不透明度（全体と領域ごと。 `ui/13.14`、`13.17`）。
    #[must_use]
    pub fn user_opacity(&self) -> UserOpacity {
        UserOpacity {
            window: self.window.background_opacity,
            window_margin: self.window.margin_opacity,
            input: self.input.background_opacity,
            input_margin: self.input.margin_opacity,
            list: self.list.background_opacity,
            list_margin: self.list.margin_opacity,
            selected: self.list.selected_background_opacity,
            status: self.status.background_opacity,
            status_margin: self.status.margin_opacity,
        }
    }

    /// 選択した行の指標の棒の幅（96 DPI の画素）。 指標を使わないとき `None`（`ui/15.7`）。
    #[must_use]
    pub fn indicator_width(&self) -> Option<u8> {
        let default = match self.style {
            UiStyle::Modern => SelectionIndicator::Bar,
            UiStyle::Classic => SelectionIndicator::None,
        };
        match self.list.selection_indicator.unwrap_or(default) {
            SelectionIndicator::None => None,
            SelectionIndicator::Bar => Some(
                self.list
                    .selection_indicator_width
                    .unwrap_or(INDICATOR_WIDTH_DEFAULT),
            ),
        }
    }

    /// ポインタの下の行を塗るか（`ui/16.4`）。 指定がなければ、スタイルの既定（`modern` は塗る）。
    #[must_use]
    pub fn hover_enabled(&self) -> bool {
        self.list.hover.unwrap_or(self.style == UiStyle::Modern)
    }

    /// 入力ボックスの下端に、フォーカスの線を描くか（`ui/16.6`）。 指定がなければ、スタイルの既定（`modern` は描く）。
    #[must_use]
    pub fn focus_line_enabled(&self) -> bool {
        self.input
            .focus_line
            .unwrap_or(self.style == UiStyle::Modern)
    }

    /// 素材の上の層の選択（`resolve_opacity`。 `ui/16.7`、`config-redesign/10.3`）。 配色がダークなら真（層は、ライト 50 %、ダーク 30 %）。
    /// `modern` と `classic` で同じである。 `os_dark` は、OS のアプリのテーマがダークか。
    #[must_use]
    pub fn layer_dark(&self, os_dark: bool) -> bool {
        self.theme.is_dark(os_dark)
    }

    /// 選択した行の不透明度の既定が、利用者が書いた一覧の不透明度に追従するか（`ui/16.13`、`17.2`）。 `modern`、または
    /// `transparent` のときだけである。 層の選択（`layer_dark`）とは、別の判定である。
    #[must_use]
    pub fn selected_follows_list(&self, backdrop: Backdrop) -> bool {
        self.style == UiStyle::Modern || backdrop == Backdrop::Transparent
    }

    /// `layered` のときの、ウィンドウの全体の不透明度（%。 `ui/17.3`）。 `layered` でなければ `None`。
    #[must_use]
    pub fn window_alpha(&self, backdrop: Backdrop) -> Option<u8> {
        (backdrop == Backdrop::Layered)
            .then(|| self.window.window_opacity.unwrap_or(WINDOW_OPACITY_DEFAULT))
    }

    /// Acrylic の上で、アクセント色の文字を、通常の文字の色にするか（`ui/16.8`）。 `modern` だけである。
    #[must_use]
    pub fn avoids_accent_text_on_acrylic(&self) -> bool {
        self.style == UiStyle::Modern
    }

    /// 内側の要素（選択した行、ポインタの下の行、入力ボックス）の角の半径（画素。 `ui/16.5`）。
    #[must_use]
    pub fn item_corner_px(&self, dpi: u32) -> i32 {
        item_corner_radius(effective_corner(self.window.corner, self.style), dpi)
    }

    /// 利用者が指定した色（全体と領域ごと）。
    #[must_use]
    pub fn user_style(&self) -> UserStyle {
        UserStyle {
            global: self.colors,
            input: self.input.colors,
            list: self.list.colors,
            status: self.status.colors,
        }
    }

    /// 3 つの領域の書体を決める（`ui/9.1`、`9.2`、`9.10`、`9.15`）。
    pub fn area_fonts(&self, probe: &dyn FontProbe, bag: &mut DiagBag) -> AreaFontSet {
        let style = style_fonts(self.style);
        resolve_fonts(
            &FontSources {
                global: &self.font,
                input: &self.input.font,
                list: &self.list.font,
                list_same_as_input: self.list.same_as_input,
                status: &self.status.font,
                style: &style,
            },
            probe,
            bag,
        )
    }

    /// 診断を、画面の警告にするか。 設定で出さないとした警告は、ログにだけ残す。
    #[must_use]
    pub fn shows_warning(&self, d: &Diag) -> bool {
        self.unreadable_warning || d.id != crate::watch::WatchDiag::AccessDenied.id()
    }

    /// 自動で外す警告を、表示する時間。 0 のとき、外さない。
    #[must_use]
    pub fn auto_dismiss_after(&self) -> std::time::Duration {
        std::time::Duration::from_secs(u64::from(self.unreadable_warning_seconds))
    }
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            rows: 10,
            scrollbar: false,
            icons: true,
            icon_size: SizeSpec::Auto,
            icon_min_size: 16,
            icon_scaling: IconScaling::SmoothCached,
            icon_cache_entries: DEFAULT_ENTRIES as u32,
            icon_cache_dir: None,
            close_on_blur: false,
            theme: ThemeSetting::System,
            style: UiStyle::default(),
            ime_live: false,
            font: FontConfig::default(),
            colors: UserColors::default(),
            window: WindowSettings {
                padding: None,
                border_width: None,
                gap: None,
                remember_position: false,
                title_bar: false,
                corner: None,
                backdrop: None,
                background_opacity: None,
                margin_opacity: None,
                window_opacity: None,
                placement: PlacementSettings::default(),
            },
            input: InputSettings {
                border_width: None,
                padding_x: None,
                padding_y: None,
                label_gap: None,
                label: LabelStyle::default(),
                height: SizeSpec::Auto,
                focus_line: None,
                font: FontConfig::default(),
                colors: InputUserColors::default(),
                background_opacity: None,
                margin_opacity: None,
            },
            list: ListSettings {
                row_padding: None,
                line_spacing: None,
                row_height: SizeSpec::Auto,
                font: FontConfig::default(),
                same_as_input: false,
                colors: UserColors::default(),
                background_opacity: None,
                margin_opacity: None,
                selected_background_opacity: None,
                selected_background_strength: None,
                selection_indicator: None,
                hover: None,
                selection_indicator_width: None,
            },
            status: StatusSettings {
                visible: true,
                default_decoration: true,
                row_padding: None,
                line_spacing: None,
                font: FontConfig::default(),
                colors: UserColors::default(),
                background_opacity: None,
                margin_opacity: None,
            },
            row: RowOptions::default(),
            unreadable_warning: true,
            unreadable_warning_seconds: 10,
        }
    }
}

/// `[ui]` を読む。 誤りは、その項目だけ既定にして警告する。 `lookup` は、`icon_cache_dir` の環境変数の展開に使う。
pub fn read_ui(
    doc: &ConfigDoc,
    lookup: &dyn Fn(&str) -> Option<String>,
    bag: &mut DiagBag,
) -> UiSettings {
    let d = UiSettings::default();
    let sec = doc.section("ui", bag);
    // `[ui.list]` が表でないときの警告は、書式の読み取り（`rowfmt`）が出す。 ここでは重ねない。
    let list_sec = sec.subsection_or_empty("list", &mut DiagBag::new());
    let rows = list_sec.get_int("rows", ROWS_MIN..=ROWS_MAX, i64::from(d.rows), bag);
    let scrollbar = list_sec.get_bool("scrollbar", d.scrollbar, bag);
    // 旧い版の真偽値の `ui.icons` は、`config_legacy` が案内済み（型の誤りとして、二重に警告しない）。
    let icons_sec = sec.subsection_or_empty("icons", bag);
    let icons = icons_sec.get_bool("enabled", d.icons, bag);
    let icon_size = read_size(&icons_sec, "size", ICON_SIZE_RANGE, bag);
    let icon_min_size =
        icons_sec.get_int("min_size", ICON_SIZE_RANGE, i64::from(d.icon_min_size), bag);
    let icon_scaling = match icons_sec.get_opt_str("scaling", bag) {
        None => d.icon_scaling,
        Some(s) => parse_icon_scaling(&s).unwrap_or_else(|| {
            bag.push(Diag::new(
                CommonDiag::ConfigInvalidValue,
                key_detail("ui.icons.scaling"),
            ));
            d.icon_scaling
        }),
    };
    let icon_cache_entries = icons_sec.get_int(
        "cache_entries",
        ICON_CACHE_ENTRIES_RANGE,
        i64::from(d.icon_cache_entries),
        bag,
    );
    let icon_cache_dir = icons_sec.get_path("cache_dir", lookup, bag).and_then(|p| {
        if is_drive_absolute(&p) {
            Some(p)
        } else {
            bag.push(Diag::new(
                CommonDiag::ConfigInvalidValue,
                key_detail("ui.icons.cache_dir"),
            ));
            None
        }
    });
    let close_on_blur = sec.get_bool("close_on_blur", d.close_on_blur, bag);
    let ime_live = sec.get_bool("ime_live", d.ime_live, bag);
    let warnings_sec = sec.subsection_or_empty("warnings", bag);
    let unreadable_warning = warnings_sec.get_bool("unreadable", d.unreadable_warning, bag);
    let unreadable_seconds = warnings_sec.get_int(
        "unreadable_seconds",
        0..=UNREADABLE_WARNING_SECONDS_MAX,
        i64::from(d.unreadable_warning_seconds),
        bag,
    );
    let theme = match sec.get_opt_str("theme", bag) {
        None => d.theme,
        Some(s) => ThemeSetting::from_name(&s).unwrap_or_else(|| {
            bag.push(Diag::new(UiDiag::ThemeUnknown, key_detail("ui.theme")));
            d.theme
        }),
    };
    let style = read_named(&sec, "style", "ui.style", UiStyle::from_name, bag).unwrap_or(d.style);
    let font = sec
        .subsection("font", bag)
        .map(|f| read_font(&f, true, bag))
        .unwrap_or_default();
    let colors = sec
        .subsection("colors", bag)
        .map(|c| read_user_colors(&c, "ui.colors", ColorKeys::GLOBAL, bag))
        .unwrap_or_default();
    let window = read_window(&sec, &d.window, bag);
    let input = read_input(&sec, &d.input, bag);
    let list = read_list(&list_sec, &d.list, bag);
    let status = read_status(&sec, &d.status, bag);
    let row = read_row_options(&list_sec, d.row, bag);
    UiSettings {
        rows: u8::try_from(rows).unwrap_or(d.rows),
        scrollbar,
        icons,
        icon_size,
        icon_min_size: u8::try_from(icon_min_size).unwrap_or(d.icon_min_size),
        icon_scaling,
        icon_cache_entries: u32::try_from(icon_cache_entries).unwrap_or(d.icon_cache_entries),
        icon_cache_dir,
        close_on_blur,
        theme,
        style,
        ime_live,
        font,
        colors,
        window,
        input,
        list,
        status,
        row,
        unreadable_warning,
        unreadable_warning_seconds: u16::try_from(unreadable_seconds)
            .unwrap_or(d.unreadable_warning_seconds),
    }
}

/// `[ui] icon_scaling` の値。 ASCII の大文字と小文字を区別しない。
fn parse_icon_scaling(s: &str) -> Option<IconScaling> {
    [
        ("fast", IconScaling::Fast),
        ("smooth", IconScaling::Smooth),
        ("smooth_cached", IconScaling::SmoothCached),
        ("none", IconScaling::None),
    ]
    .into_iter()
    .find(|(name, _)| s.trim().eq_ignore_ascii_case(name))
    .map(|(_, v)| v)
}

/// ドライブ文字で始まる絶対パス（`C:\` または `C:/`）か。 相対パス、ネットワークのパス（`\\` で始まる）、
/// ドライブ相対（`C:foo`）は、保存先にしない（`ui/12.15`）。
fn is_drive_absolute(path: &str) -> bool {
    let b = path.as_bytes();
    matches!(b, [d, b':', b'\\' | b'/', ..] if d.is_ascii_alphabetic())
}

/// フォントの名前（`face`、`cjk_face`）。 単一の文字列、または文字列の配列で書ける（`config-redesign/11.4`）。
/// 空の文字列は、無効な値として 1 回警告し、読み飛ばす。 空の配列は、指定なし（既定の書体）と同じで、警告しない。
fn read_face_names(f: &Section<'_>, key: &str, bag: &mut DiagBag) -> Vec<String> {
    let names = f.get_str_or_array(key, bag).unwrap_or_default();
    if names.iter().any(String::is_empty) {
        f.warn_invalid(key, bag);
    }
    // 自由な文字列のため、変換しない（`config-redesign/11.2`）。
    names.into_iter().filter(|n| !n.is_empty()).collect()
}

/// 書体の表（`face`、`size`。 `allow_cjk` のとき `cjk_face` も）を読む。 読まないキーは、未知のキーとして警告される。
fn read_font(f: &Section<'_>, allow_cjk: bool, bag: &mut DiagBag) -> FontConfig {
    let faces = read_face_names(f, "face", bag);
    let cjk_faces = if allow_cjk {
        read_face_names(f, "cjk_face", bag)
    } else {
        Vec::new()
    };
    // 0.1 ポイント単位の小数を受け付ける（`ui/13.4`）。 範囲は 6〜72 ポイント。
    let size_tenths = f
        .get_opt_tenths("size", 60..=720, bag)
        .and_then(|v| u16::try_from(v).ok());
    FontConfig {
        faces,
        cjk_faces,
        size_tenths,
    }
}

/// 色の 1 項目の読み取りの結果。
#[derive(Clone, Copy, Debug, Default)]
struct ColorRead {
    /// `#RRGGBB` の値。
    rgb: Option<Rgb>,
    /// Windows の色の名前。
    named: Option<WindowsColor>,
    /// `auto`（`selected_foreground` だけ）。
    auto: bool,
}

/// 色の 1 項目を読む。 `#RRGGBB`、Windows の色の名前、`auto`（`allow_auto` のとき）を受け付ける。
/// 形式の誤りは、その項目だけ指定なしにして警告する（`ui/15.11`）。
fn read_color_value(
    c: &Section<'_>,
    path: &str,
    key: &str,
    allow_auto: bool,
    bag: &mut DiagBag,
) -> ColorRead {
    let Some(text) = c.get_opt_str(key, bag) else {
        return ColorRead::default();
    };
    match parse_color_value(&text, allow_auto) {
        Ok(ColorValue::Rgb(rgb)) => ColorRead {
            rgb: Some(rgb),
            ..ColorRead::default()
        },
        Ok(ColorValue::Windows(w)) => ColorRead {
            named: Some(w),
            ..ColorRead::default()
        },
        Ok(ColorValue::Auto) => ColorRead {
            auto: true,
            ..ColorRead::default()
        },
        Err(_) => {
            bag.push(Diag::new(
                UiDiag::ColorInvalid,
                key_detail(&format!("{path}.{key}")),
            ));
            ColorRead::default()
        }
    }
}

/// 色の表が読むキーの範囲。 背景、文字、`dim`、`accent`、`mark` は、すべての表が読む。 範囲にないキーは、読まない
/// （未知のキーとして警告される）。
#[derive(Clone, Copy)]
struct ColorKeys {
    /// `border`（全体だけ）。
    border: bool,
    /// `hover_background`（ポインタの下の行の背景。 候補の一覧だけ。 `ui/16.4`）。
    hover: bool,
}

impl ColorKeys {
    /// 全体（`[ui.colors]`）。 枠を読む。 選択の色は、`[ui.list.selection]` が持つ。
    const GLOBAL: Self = Self {
        border: true,
        hover: false,
    };
    /// 候補の一覧。 ポインタの下の行の背景を読む。
    const LIST: Self = Self {
        border: false,
        hover: true,
    };
    /// 状態の行。
    const STATUS: Self = Self {
        border: false,
        hover: false,
    };
}

/// 色の表（背景、文字、`dim`、`accent`、`mark`。 `keys` の範囲で、`border`、`hover_background` も）を読む。
fn read_user_colors(c: &Section<'_>, path: &str, keys: ColorKeys, bag: &mut DiagBag) -> UserColors {
    let mut u = UserColors::default();
    let r = &mut u.refs;
    let mut items = vec![
        ("background", &mut u.background, &mut r.background),
        ("foreground", &mut u.foreground, &mut r.foreground),
        ("dim", &mut u.dim, &mut r.dim),
        ("accent", &mut u.accent, &mut r.accent),
        ("mark", &mut u.mark, &mut r.mark),
    ];
    if keys.border {
        items.push(("border", &mut u.border, &mut r.border));
    }
    if keys.hover {
        items.push(("hover_background", &mut u.hover, &mut r.hover));
    }
    for (key, slot, name) in items {
        let read = read_color_value(c, path, key, false, bag);
        *slot = read.rgb;
        *name = read.named;
    }
    u
}

/// `[ui.list.selection]` の色（`background`、`foreground`、`indicator_color`）を、一覧の色に重ねる。
/// `foreground` だけが、`auto` を受け付ける。 選択を持つ領域は、一覧だけである。
fn read_selection_colors(sel: &Section<'_>, colors: &mut UserColors, bag: &mut DiagBag) {
    let path = "ui.list.selection";
    let bg = read_color_value(sel, path, "background", false, bag);
    colors.selected_background = bg.rgb;
    colors.refs.selected_background = bg.named;
    let fg = read_color_value(sel, path, "foreground", true, bag);
    colors.selected_foreground = fg.rgb;
    colors.refs.selected_foreground = fg.named;
    colors.selected_foreground_auto = fg.auto;
    let ind = read_color_value(sel, path, "indicator_color", false, bag);
    colors.indicator = ind.rgb;
    colors.refs.indicator = ind.named;
}

fn read_input_colors(c: &Section<'_>, bag: &mut DiagBag) -> InputUserColors {
    let path = "ui.input.colors";
    let mut u = InputUserColors::default();
    let r = &mut u.refs;
    for (key, slot, name) in [
        ("background", &mut u.background, &mut r.background),
        ("foreground", &mut u.foreground, &mut r.foreground),
        ("border", &mut u.border, &mut r.border),
        ("label", &mut u.label, &mut r.label),
        ("caret", &mut u.caret, &mut r.caret),
        ("focus", &mut u.focus, &mut r.focus),
    ] {
        let read = read_color_value(c, path, key, false, bag);
        *slot = read.rgb;
        *name = read.named;
    }
    u
}

/// 不透明度の 1 項目（%。 0〜100 の整数）。 省略は `None`。 範囲外、小数、型の誤りは、`None` にして警告する。
fn read_opacity(s: &Section<'_>, key: &str, bag: &mut DiagBag) -> Option<u8> {
    s.get_opt_int(key, 0..=OPACITY_MAX, bag)
        .and_then(|v| u8::try_from(v).ok())
}

/// 余白の 1 項目（96 DPI の画素）。 省略は `None`（引き継ぎ先を使う）。 範囲外と型の誤りは、`None` にして警告する。
fn read_px(s: &Section<'_>, key: &str, max: i64, bag: &mut DiagBag) -> Option<u8> {
    s.get_opt_int(key, 0..=max, bag)
        .and_then(|v| u8::try_from(v).ok())
}

/// 名前で選ぶ項目（`style`、`corner`、`backdrop`）。 省略は `None`。 未知の名前と型の誤りは、`None` にして警告する。
fn read_named<T>(
    s: &Section<'_>,
    key: &str,
    path: &str,
    parse: fn(&str) -> Option<T>,
    bag: &mut DiagBag,
) -> Option<T> {
    let text = s.get_opt_str(key, bag)?;
    let v = parse(&text);
    if v.is_none() {
        bag.push(Diag::new(CommonDiag::ConfigInvalidValue, key_detail(path)));
    }
    v
}

/// `"auto"` または画素の値（`ui/11.1`、`11.11`）。 誤りは、自動にして警告する。
fn read_size(
    s: &Section<'_>,
    key: &str,
    range: std::ops::RangeInclusive<i64>,
    bag: &mut DiagBag,
) -> SizeSpec {
    s.get_auto_or_int(key, range, bag)
        .and_then(|v| i32::try_from(v).ok())
        .map_or(SizeSpec::Auto, SizeSpec::Px)
}

fn read_window(sec: &Section<'_>, d: &WindowSettings, bag: &mut DiagBag) -> WindowSettings {
    let w = sec.subsection_or_empty("window", bag);
    let b = sec.subsection_or_empty("backdrop", bag);
    WindowSettings {
        padding: read_px(&w, "padding", WINDOW_PADDING_MAX, bag),
        border_width: read_px(&w, "border_width", BORDER_WIDTH_MAX, bag),
        gap: read_px(&w, "gap", GAP_MAX, bag),
        remember_position: w.get_bool("remember_position", d.remember_position, bag),
        title_bar: w.get_bool("title_bar", d.title_bar, bag),
        corner: read_named(&w, "corner", "ui.window.corner", Corner::from_name, bag),
        backdrop: read_named(&b, "type", "ui.backdrop.type", Backdrop::from_name, bag),
        background_opacity: read_opacity(&b, "background_opacity", bag),
        margin_opacity: read_opacity(&b, "margin_opacity", bag),
        window_opacity: b
            .get_opt_int("window_opacity", WINDOW_OPACITY_RANGE, bag)
            .and_then(|v| u8::try_from(v).ok()),
        placement: read_placement(&w, bag),
    }
}

/// 真偽の項目（省略は `None`）。 型の誤りは、`None` にして、`config.invalid_value` を警告する。
fn read_opt_bool(s: &Section<'_>, key: &str, path: &str, bag: &mut DiagBag) -> Option<bool> {
    if !s.contains(key) {
        return None;
    }
    let mut trial = DiagBag::new();
    let value = s.get_bool(key, false, &mut trial);
    if trial.all().is_empty() {
        return Some(value);
    }
    bag.push(Diag::new(
        CommonDiag::ConfigInvalidValue,
        key_detail(&format!("{path}.{key}")),
    ));
    None
}

/// ラベルの装飾の 1 つの表（`bold`、`italic`、`underline`、`strike`、`color`）。 誤りは、その項目だけを指定なしにして警告する。
fn read_label_patch(s: &Section<'_>, path: &str, bag: &mut DiagBag) -> Patch {
    let color = s.get_opt_str("color", bag).and_then(|text| {
        let spec = ColorSpec::parse(&text, true);
        if spec.is_none() {
            bag.push(Diag::new(
                CommonDiag::ConfigInvalidValue,
                key_detail(&format!("{path}.color")),
            ));
        }
        spec
    });
    Patch {
        bold: read_opt_bool(s, "bold", path, bag),
        italic: read_opt_bool(s, "italic", path, bag),
        underline: read_opt_bool(s, "underline", path, bag),
        strike: read_opt_bool(s, "strike", path, bag),
        color,
    }
}

/// `[ui.input.label]` と、その下の `args`、`run`（`ui/14.12`）。
fn read_label_style(input: &Section<'_>, bag: &mut DiagBag) -> LabelStyle {
    let Some(label) = input.subsection("label", bag) else {
        return LabelStyle::default();
    };
    let path = "ui.input.label";
    let nested = |key: &str, bag: &mut DiagBag| {
        label
            .subsection(key, bag)
            .map(|s| read_label_patch(&s, &format!("{path}.{key}"), bag))
            .unwrap_or_default()
    };
    LabelStyle {
        common: read_label_patch(&label, path, bag),
        args: nested("args", bag),
        run: nested("run", bag),
    }
}

/// `[ui.list]` の `default_decoration` と `allow_plain_extension`（`line` は `rowfmt` が読む）。
fn read_row_options(list: &Section<'_>, d: RowOptions, bag: &mut DiagBag) -> RowOptions {
    RowOptions {
        defaults: list.get_bool("default_decoration", d.defaults, bag),
        allow_plain_extension: list.get_bool("allow_plain_extension", d.allow_plain_extension, bag),
    }
}

fn read_input(sec: &Section<'_>, d: &InputSettings, bag: &mut DiagBag) -> InputSettings {
    let Some(i) = sec.subsection("input", bag) else {
        return d.clone();
    };
    InputSettings {
        border_width: read_px(&i, "border_width", BORDER_WIDTH_MAX, bag),
        padding_x: read_px(&i, "padding_x", INPUT_PADDING_MAX, bag),
        padding_y: read_px(&i, "padding_y", INPUT_PADDING_MAX, bag),
        label_gap: read_px(&i, "label_gap", LABEL_GAP_MAX, bag),
        label: read_label_style(&i, bag),
        height: read_size(&i, "height", INPUT_HEIGHT_RANGE, bag),
        focus_line: i.get_opt_bool("focus_line", bag),
        font: i
            .subsection("font", bag)
            .map(|f| read_font(&f, false, bag))
            .unwrap_or_default(),
        colors: i
            .subsection("colors", bag)
            .map(|c| read_input_colors(&c, bag))
            .unwrap_or_default(),
        background_opacity: read_opacity(&i, "background_opacity", bag),
        margin_opacity: read_opacity(&i, "margin_opacity", bag),
    }
}

fn read_list(l: &Section<'_>, d: &ListSettings, bag: &mut DiagBag) -> ListSettings {
    let mut same_as_input = d.same_as_input;
    let font = match l.subsection("font", bag) {
        Some(f) => {
            same_as_input = f.get_bool("same_as_input", d.same_as_input, bag);
            read_font(&f, true, bag)
        }
        None => FontConfig::default(),
    };
    let mut colors = l
        .subsection("colors", bag)
        .map(|c| read_user_colors(&c, "ui.list.colors", ColorKeys::LIST, bag))
        .unwrap_or_default();
    let sel = l.subsection_or_empty("selection", bag);
    read_selection_colors(&sel, &mut colors, bag);
    ListSettings {
        row_padding: read_px(l, "row_padding", ROW_PADDING_MAX, bag),
        line_spacing: read_px(l, "line_spacing", LINE_SPACING_MAX, bag),
        row_height: read_size(l, "row_height", ROW_HEIGHT_RANGE, bag),
        font,
        same_as_input,
        colors,
        background_opacity: read_opacity(l, "background_opacity", bag),
        margin_opacity: read_opacity(l, "margin_opacity", bag),
        selected_background_opacity: read_opacity(&sel, "background_opacity", bag),
        selected_background_strength: read_opacity(&sel, "background_strength", bag),
        selection_indicator: read_named(
            &sel,
            "indicator",
            "ui.list.selection.indicator",
            SelectionIndicator::from_name,
            bag,
        ),
        hover: l.get_opt_bool("hover", bag),
        selection_indicator_width: sel
            .get_opt_int("indicator_width", INDICATOR_WIDTH_RANGE, bag)
            .and_then(|v| u8::try_from(v).ok()),
    }
}

/// `[ui.status]` の外観。 表そのものの型の誤りは、書式の読み取り（`rowfmt`）が警告するため、ここでは捨てる。
fn read_status(sec: &Section<'_>, d: &StatusSettings, bag: &mut DiagBag) -> StatusSettings {
    let mut discarded = DiagBag::new();
    let Some(s) = sec.subsection("status", &mut discarded) else {
        return d.clone();
    };
    StatusSettings {
        visible: s.get_bool("visible", d.visible, bag),
        default_decoration: s.get_bool("default_decoration", d.default_decoration, bag),
        row_padding: read_px(&s, "row_padding", ROW_PADDING_MAX, bag),
        line_spacing: read_px(&s, "line_spacing", LINE_SPACING_MAX, bag),
        font: s
            .subsection("font", bag)
            .map(|f| read_font(&f, true, bag))
            .unwrap_or_default(),
        colors: s
            .subsection("colors", bag)
            .map(|c| read_user_colors(&c, "ui.status.colors", ColorKeys::STATUS, bag))
            .unwrap_or_default(),
        background_opacity: read_opacity(&s, "background_opacity", bag),
        margin_opacity: read_opacity(&s, "margin_opacity", bag),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::config_read::{ConfigLoad, parse};
    use crate::common::diag::Detail;
    use crate::ui::style::resolve_opacity;
    use crate::ui::textstyle::Attrs;
    use crate::ui::theme::Rgb;

    fn read(text: &str) -> (UiSettings, Vec<&'static str>) {
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(text.as_bytes(), &mut bag) else {
            panic!("parse")
        };
        let s = read_ui(&doc, &|_| None, &mut bag);
        (s, bag.all().iter().map(|d| d.id).collect())
    }

    #[test]
    fn ui_3_4_defaults() {
        let (s, ids) = read("");
        assert_eq!(s, UiSettings::default());
        assert!(ids.is_empty());
        assert_eq!(
            (s.rows, s.icons, s.close_on_blur, s.ime_live, s.theme),
            (10, true, false, false, ThemeSetting::System)
        );
    }

    /// 画面の診断の文は、固定の英語の 1 文（要件 ui/8.6 の警告の表示）。
    #[test]
    fn ui_8_6_ui_diag_messages_are_fixed_english_sentences() {
        for (kind, id, text) in [
            (
                UiDiag::BackdropUnsupported,
                "ui.backdrop_unsupported",
                "This version of Windows cannot show the backdrop. It is turned off.",
            ),
            (
                UiDiag::CornerUnsupported,
                "ui.corner_unsupported",
                "This version of Windows cannot round the window corners.",
            ),
            (
                UiDiag::BackdropHidden,
                "ui.backdrop_hidden",
                "The backdrop is hidden because every part is opaque.",
            ),
            (
                UiDiag::OpacityIgnored,
                "ui.opacity_ignored",
                "The area opacity settings have no effect without a translucent backdrop.",
            ),
            (
                UiDiag::MonitorEnumFailed,
                "ui.monitor_enum_failed",
                "The monitors could not be listed. The monitor of the active window is used.",
            ),
            (
                UiDiag::MonitorUnavailable,
                "ui.monitor_unavailable",
                "The monitor set in the settings is not connected. The monitor of the active window is used.",
            ),
        ] {
            // 画面には、詳細のない固定の文を出す。 HRESULT（`Detail::OsError`）は、ログの記録にだけ付ける（`furler-win`）。
            let d = Diag::new(kind, Detail::None);
            assert_eq!((d.id, d.render().as_str()), (id, text));
            assert_eq!(kind.severity(), Severity::Warn);
        }
        assert_eq!(
            Diag::new(UiDiag::RowInvalid, Detail::None).render(),
            "Invalid result row format. The default format is used."
        );
        for k in [
            UiDiag::ThemeUnknown,
            UiDiag::ColorInvalid,
            UiDiag::FontMissing,
            UiDiag::RowInvalid,
            UiDiag::StatusInvalid,
            UiDiag::ResourceFailed,
            UiDiag::HeightRaised,
            UiDiag::ShellNotifyFailed,
            UiDiag::IconCacheWriteFailed,
            UiDiag::IconCacheUnreadable,
            UiDiag::IconCacheLoaded,
            UiDiag::MonitorUnavailable,
        ] {
            let m = k.message();
            assert!(
                m.is_ascii() && m.ends_with('.') && m.contains(' '),
                "{k:?}: {m}"
            );
            // 読み込みの件数の記録だけが通知（画面の警告にならない）。
            let info = k == UiDiag::IconCacheLoaded;
            assert_eq!(k.severity() == Severity::Info, info, "{k:?}");
        }
    }

    /// list-scrollbar/1.1、1.3: `[ui.list] scrollbar` は真偽値。 既定は偽。 型の誤りは、その項目だけ既定にして警告する。
    #[test]
    fn list_scrollbar_1_1_scrollbar_is_a_boolean_that_defaults_to_false() {
        assert!(!read("").0.scrollbar);
        assert!(!read("[ui.list]\nrows = 5\n").0.scrollbar);
        let (s, ids) = read("[ui.list]\nscrollbar = true\n");
        assert!(s.scrollbar && ids.is_empty(), "{ids:?}");
        let (s, ids) = read("[ui.list]\nscrollbar = false\n");
        assert!(!s.scrollbar && ids.is_empty(), "{ids:?}");
        for bad in ["\"true\"", "1", "0", "1.5", "[true]"] {
            let (s, ids) = read(&format!("[ui.list]\nscrollbar = {bad}\nrows = 4\n"));
            assert!(!s.scrollbar, "{bad}");
            assert_eq!(s.rows, 4, "{bad}: 他の項目に影響しない");
            assert_eq!(ids, vec!["config.invalid_value"], "{bad}");
        }
    }

    #[test]
    fn ui_3_4_rows_boundaries() {
        for (text, want, warn) in [
            ("0", 10, true),
            ("1", 1, false),
            ("30", 30, false),
            ("31", 10, true),
            ("-3", 10, true),
        ] {
            let (s, ids) = read(&format!("[ui.list]\nrows = {text}\n"));
            assert_eq!(s.rows, want, "rows = {text}");
            assert_eq!(!ids.is_empty(), warn, "rows = {text}");
        }
        for bad in ["\"10\"", "10.5", "true", "[10]"] {
            let (s, ids) = read(&format!("[ui.list]\nrows = {bad}\n"));
            assert_eq!(s.rows, 10, "{bad}");
            assert_eq!(ids.len(), 1, "{bad}");
        }
    }

    /// 読めないフォルダーの警告の設定（既定、範囲、型の誤り、出すかどうか）。
    #[test]
    fn ui_5_8_the_unreadable_warning_can_be_hidden_and_its_seconds_changed() {
        let (s, ids) = read("");
        assert!(s.unreadable_warning && s.unreadable_warning_seconds == 10 && ids.is_empty());
        assert_eq!(s.auto_dismiss_after(), std::time::Duration::from_secs(10));
        let (s, ids) = read("[ui.warnings]\nunreadable = false\nunreadable_seconds = 0\n");
        assert!(!s.unreadable_warning && s.unreadable_warning_seconds == 0 && ids.is_empty());
        assert!(s.auto_dismiss_after().is_zero());
        for (text, want, warn) in [("3600", 3600, false), ("3601", 10, true), ("-1", 10, true)] {
            let (s, ids) = read(&format!("[ui.warnings]\nunreadable_seconds = {text}\n"));
            assert_eq!(s.unreadable_warning_seconds, want, "{text}");
            assert_eq!(!ids.is_empty(), warn, "{text}");
        }
        let (s, ids) = read("[ui.warnings]\nunreadable = \"no\"\n");
        assert!(s.unreadable_warning);
        assert_eq!(ids.len(), 1);
        // 出さない設定は、読めないフォルダーの警告だけを、画面から外す。
        let off = UiSettings {
            unreadable_warning: false,
            ..UiSettings::default()
        };
        let denied = Diag::new(crate::watch::WatchDiag::AccessDenied, Detail::Count(1));
        let other = Diag::new(crate::watch::WatchDiag::RootGone, Detail::None);
        assert!(!off.shows_warning(&denied) && off.shows_warning(&other));
        assert!(UiSettings::default().shows_warning(&denied));
    }

    #[test]
    fn ui_3_3_icons_and_other_flags_can_be_changed_and_wrong_types_fall_back() {
        let (s, ids) =
            read("[ui]\nclose_on_blur = true\nime_live = true\n[ui.icons]\nenabled = false\n");
        assert_eq!((s.icons, s.close_on_blur, s.ime_live), (false, true, true));
        assert!(ids.is_empty());
        let (s, ids) = read("[ui]\nclose_on_blur = 1\n[ui.icons]\nenabled = \"no\"\n");
        assert_eq!((s.icons, s.close_on_blur), (true, false));
        assert_eq!(ids.len(), 2);
    }

    #[test]
    fn ui_7_5_theme_values_and_unknown_theme_fall_back_with_a_warning() {
        for (v, want) in [
            ("system", ThemeSetting::System),
            ("light", ThemeSetting::Light),
            ("dark", ThemeSetting::Dark),
        ] {
            let (s, ids) = read(&format!("[ui]\ntheme = \"{v}\"\n"));
            assert_eq!(s.theme, want);
            assert!(ids.is_empty());
        }
        let (s, ids) = read("[ui]\ntheme = \"solarized\"\n");
        assert_eq!(s.theme, ThemeSetting::System);
        assert_eq!(ids, vec!["ui.theme_unknown"]);
    }

    #[test]
    fn ui_7_5_font_size_range_and_types() {
        let (s, ids) = read("[ui.font]\nface = [\"Yu Gothic UI\", \"Meiryo UI\"]\nsize = 10\n");
        assert_eq!(
            s.font,
            FontConfig {
                faces: vec!["Yu Gothic UI".into(), "Meiryo UI".into()],
                cjk_faces: Vec::new(),
                size_tenths: Some(100)
            }
        );
        assert!(ids.is_empty());
        // 0.1 ポイント単位の小数を受け付ける（`ui/13.4`）。 丸めた後に範囲を確かめる。
        for (v, want) in [
            ("6", 60),
            ("72", 720),
            ("10.5", 105),
            ("5.96", 60),
            ("72.04", 720),
            ("9.25", 93),
        ] {
            let (s, ids) = read(&format!("[ui.font]\nsize = {v}\n"));
            assert_eq!(s.font.size_tenths, Some(want), "size = {v}");
            assert!(ids.is_empty(), "size = {v}");
        }
        for bad in [
            "5", "73", "0", "-1", "\"big\"", "[1]", "5.94", "72.06", "nan", "inf", "-inf", "-10.5",
        ] {
            let (s, ids) = read(&format!("[ui.font]\nsize = {bad}\n"));
            assert_eq!(s.font.size_tenths, None, "size = {bad}");
            assert_eq!(ids, vec!["config.invalid_value"], "size = {bad}");
        }
        let (s, ids) = read("[ui.font]\nface = \"Yu Gothic UI\"\n");
        assert_eq!(s.font.faces, vec!["Yu Gothic UI".to_string()]);
        assert!(ids.is_empty(), "{ids:?}");
    }

    #[test]
    fn ui_7_5_colors_are_parsed_per_item_and_invalid_ones_are_skipped() {
        let (s, ids) = read(
            "[ui.colors]\nbackground = \"#202020\"\nforeground = \"#fff\"\n[ui.list.selection]\nbackground = \"#264F78\"\nforeground = 3\n",
        );
        assert_eq!(s.colors.background, Some(Rgb(0x20, 0x20, 0x20)));
        assert_eq!(s.colors.foreground, None);
        assert_eq!(
            s.list.colors.selected_background,
            Some(Rgb(0x26, 0x4F, 0x78))
        );
        assert_eq!(s.list.colors.selected_foreground, None);
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&"ui.color_invalid"));
    }

    /// 色の項目は、`#RRGGBB`、Windows の色の名前、`auto`（`selected_foreground` だけ）を受け付ける（`ui/15.1`〜`15.3`、`15.6`）。
    #[test]
    fn ui_15_11_color_items_accept_names_and_auto_where_allowed() {
        use crate::ui::wincolor::WindowsColor::{Accent, AccentBase, Highlight, HighlightText};
        let (s, ids) = read(
            "[ui.colors]\naccent = \"Windows_Accent_Base\"\nborder = \"windows_highlight\"\n\
             [ui.list.selection]\nbackground = \"windows_accent\"\nforeground = \"auto\"\n\
             indicator_color = \"windows_accent\"\n\
             [ui.status.colors]\nmark = \"windows_highlight_text\"\n\
             [ui.input.colors]\ncaret = \"windows_accent\"\nlabel = \"#102030\"\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(s.colors.refs.accent, Some(AccentBase));
        assert_eq!(s.colors.accent, None, "名前の項目の色は、解決の後に入る");
        assert_eq!(s.colors.refs.border, Some(Highlight));
        assert_eq!(s.list.colors.refs.selected_background, Some(Accent));
        assert!(s.list.colors.selected_foreground_auto);
        assert_eq!(s.list.colors.selected_foreground, None);
        assert_eq!(s.list.colors.refs.indicator, Some(Accent));
        assert_eq!(s.status.colors.refs.mark, Some(HighlightText));
        assert_eq!(s.input.colors.refs.caret, Some(Accent));
        assert_eq!(s.input.colors.label, Some(Rgb(0x10, 0x20, 0x30)));
        assert_eq!(s.input.colors.refs.label, None);
    }

    /// `auto` は `selected_foreground` 以外では不正。 未知の名前は不正。 不正な項目は、その項目だけ指定なし。
    #[test]
    fn ui_15_11_auto_elsewhere_and_unknown_names_are_invalid_per_item() {
        let (s, ids) = read(
            "[ui.list.colors]\nforeground = \"windows_foo\"\n\
             [ui.list.selection]\nbackground = \"auto\"\nforeground = \"Auto\"\n\
             [ui.colors]\nbackground = \"windows_accent \"\n",
        );
        // `windows_accent ` は、前後の空白を除いて、有効である。
        assert_eq!(ids, vec!["ui.color_invalid"; 2]);
        assert_eq!(s.list.colors.selected_background, None);
        assert_eq!(s.list.colors.refs.selected_background, None);
        assert_eq!(s.list.colors.foreground, None);
        assert!(
            s.list.colors.selected_foreground_auto,
            "選択の `auto` は有効"
        );
        assert_eq!(s.colors.refs.background, Some(WindowsColor::Accent));
    }

    /// `indicator_color` は `[ui.list.selection]` だけ。 旧い場所（`indicator`）は、未知のキーとして警告される（旧い版の
    /// キーは、`config_legacy` が案内する）。
    #[test]
    fn ui_15_7_the_indicator_color_belongs_to_the_list_selection_only() {
        let (s, _, unknown) = read_checked("[ui.list.selection]\nindicator_color = \"#FF0000\"\n");
        assert!(unknown.is_empty(), "{unknown:?}");
        assert_eq!(s.list.colors.indicator, Some(Rgb(0xFF, 0, 0)));
        let (s, _, unknown) = read_checked(
            "[ui.list.colors]\nindicator = \"#FF0000\"\n[ui.colors]\nindicator_color = \"#FF0000\"\n\
             [ui.status.colors]\nindicator_color = \"#FF0000\"\n",
        );
        assert_eq!(unknown.len(), 3, "{unknown:?}");
        assert_eq!(
            (
                s.colors.indicator,
                s.list.colors.indicator,
                s.status.colors.indicator
            ),
            (None, None, None)
        );
    }

    /// 選択の色（`background`、`foreground`）は、`[ui.list.selection]` だけが読む。 全体、一覧の色、状態の色の表では、
    /// 未知のキーとして警告される（`config-redesign/9.8`）。
    #[test]
    fn config_redesign_9_8_the_selection_colors_belong_to_the_list_selection_only() {
        let (s, _, unknown) =
            read_checked("[ui.list.selection]\nbackground = \"#0000FF\"\nforeground = \"auto\"\n");
        assert!(unknown.is_empty(), "{unknown:?}");
        assert_eq!(s.list.colors.selected_background, Some(Rgb(0, 0, 0xFF)));
        assert!(s.list.colors.selected_foreground_auto);
        assert_eq!(s.colors.selected_background, None);
        let (s, _, unknown) = read_checked(
            "[ui.colors]\nselected_background = \"#FF0000\"\n\
             [ui.list.colors]\nselected_foreground = \"#00FF00\"\n\
             [ui.status.colors]\nselected_background = \"#FF0000\"\n",
        );
        assert_eq!(unknown.len(), 3, "{unknown:?}");
        assert_eq!(s.colors.selected_background, None);
        assert_eq!(s.list.colors.selected_foreground, None);
        assert_eq!(s.status.colors.selected_background, None);
    }

    /// `hover_background` は `[ui.list.colors]` だけ。 色と名前を受け付け、全体と状態では、未知のキーとして警告される
    /// （`ui/16.4`）。 旧い `hover`（色）は、読まない。 `[ui.list] hover`（真偽値）とは別のキーである。
    #[test]
    fn ui_16_4_the_hover_color_belongs_to_the_list_colors_only() {
        let (s, _, unknown) = read_checked("[ui.list.colors]\nhover_background = \"#102030\"\n");
        assert!(unknown.is_empty(), "{unknown:?}");
        assert_eq!(s.list.colors.hover, Some(Rgb(0x10, 0x20, 0x30)));
        let (s, _, unknown) =
            read_checked("[ui.list.colors]\nhover_background = \"windows_accent\"\n");
        assert!(unknown.is_empty(), "{unknown:?}");
        assert_eq!(s.list.colors.hover, None);
        assert_eq!(s.list.colors.refs.hover, Some(WindowsColor::Accent));
        let (s, _, unknown) = read_checked(
            "[ui.colors]\nhover_background = \"#102030\"\n[ui.status.colors]\nhover_background = \"#102030\"\n",
        );
        assert_eq!(unknown.len(), 2, "{unknown:?}");
        assert_eq!((s.colors.hover, s.status.colors.hover), (None, None));
        // 不正な値は、その項目だけ指定なし。
        let (s, ids) = read("[ui.list.colors]\nhover_background = \"not-a-color\"\n");
        assert_eq!(s.list.colors.hover, None);
        assert_eq!(ids, vec!["ui.color_invalid"]);
        // 旧い `hover`（色）は、読まれず、未知のキーである。 真偽値の `[ui.list] hover` は、読む。
        let (s, _, unknown) =
            read_checked("[ui.list.colors]\nhover = \"#102030\"\n[ui.list]\nhover = true\n");
        assert_eq!(
            unknown,
            vec!["config.unknown_key:ui.list.colors.hover".to_string()]
        );
        assert_eq!((s.list.colors.hover, s.list.hover), (None, Some(true)));
    }

    /// ホバーの塗りと入力ボックスの線: 既定はスタイルで決まり、明示の指定が優先する。 型の誤りは、指定なしにして警告する
    /// （`ui/16.4`、`16.6`）。
    #[test]
    fn ui_16_4_hover_and_focus_line_defaults_follow_the_style_and_explicit_values_win() {
        let (m, ids) = read("");
        assert!(ids.is_empty());
        assert_eq!((m.list.hover, m.input.focus_line), (None, None));
        assert!(
            m.hover_enabled() && m.focus_line_enabled(),
            "`modern` は、どちらも既定で有効"
        );
        let (c, _) = read("[ui]\nstyle = \"classic\"\n");
        assert!(
            !c.hover_enabled() && !c.focus_line_enabled(),
            "`classic` は、どちらも既定で無効"
        );
        let (off, ids) = read("[ui.list]\nhover = false\n[ui.input]\nfocus_line = false\n");
        assert!(ids.is_empty());
        assert!(!off.hover_enabled() && !off.focus_line_enabled());
        let (on, _) = read(
            "[ui]\nstyle = \"classic\"\n[ui.list]\nhover = true\n[ui.input]\nfocus_line = true\n",
        );
        assert!(on.hover_enabled() && on.focus_line_enabled());
        for bad in ["1", "\"yes\""] {
            let (s, ids) = read(&format!(
                "[ui.list]\nhover = {bad}\n[ui.input]\nfocus_line = {bad}\n"
            ));
            assert_eq!((s.list.hover, s.input.focus_line), (None, None), "{bad}");
            assert_eq!(
                ids,
                vec!["config.invalid_value", "config.invalid_value"],
                "{bad}"
            );
        }
    }

    /// 入力ボックスの `focus` は、色と名前を受け付け、ほかの表には置けない（`ui/16.6`）。
    #[test]
    fn ui_16_6_the_focus_color_belongs_to_the_input_colors_only() {
        let (s, _, unknown) = read_checked("[ui.input.colors]\nfocus = \"#102030\"\n");
        assert!(unknown.is_empty(), "{unknown:?}");
        assert_eq!(s.input.colors.focus, Some(Rgb(0x10, 0x20, 0x30)));
        let (s, _, unknown) = read_checked("[ui.input.colors]\nfocus = \"windows_accent\"\n");
        assert!(unknown.is_empty(), "{unknown:?}");
        assert_eq!(s.input.colors.focus, None);
        assert_eq!(s.input.colors.refs.focus, Some(WindowsColor::Accent));
        let (_, _, unknown) = read_checked(
            "[ui.colors]\nfocus = \"#102030\"\n[ui.list.colors]\nfocus = \"#102030\"\n",
        );
        assert_eq!(unknown.len(), 2, "{unknown:?}");
    }

    /// 内側の要素の角の半径は、ウィンドウの角（指定、スタイルの既定の順）に従う（`ui/16.5`）。
    #[test]
    fn ui_16_5_the_item_corner_follows_the_window_corner_setting() {
        let (m, _) = read("");
        assert_eq!(m.item_corner_px(96), 4, "`modern` は `round`");
        assert_eq!(m.item_corner_px(192), 8);
        let (c, _) = read("[ui]\nstyle = \"classic\"\n");
        assert_eq!(c.item_corner_px(96), 0, "`classic` は `system`");
        for (name, want) in [("round", 4), ("small", 2), ("square", 0), ("system", 0)] {
            let (s, _) = read(&format!("[ui.window]\ncorner = \"{name}\"\n"));
            assert_eq!(s.item_corner_px(96), want, "{name}");
        }
    }

    /// 割合と指標の読み取り: 正常、範囲外、小数、型の誤り、未知の値（`ui/15.4`、`15.7`、`15.11`）。
    #[test]
    fn ui_15_11_strength_and_indicator_settings_are_read_and_validated_per_item() {
        let (s, ids) = read(
            "[ui.list.selection]\nbackground_strength = 35\nindicator = \"Bar\"\nindicator_width = 5\n",
        );
        assert!(ids.is_empty());
        assert_eq!(s.list.selected_background_strength, Some(35));
        assert_eq!(s.list.selection_indicator, Some(SelectionIndicator::Bar));
        assert_eq!(s.list.selection_indicator_width, Some(5));
        assert_eq!(s.indicator_width(), Some(5));
        let (d, ids) = read("");
        assert!(ids.is_empty());
        assert_eq!(d.list.selected_background_strength, None);
        assert_eq!(d.list.selection_indicator, None);
        assert_eq!(
            d.indicator_width(),
            Some(INDICATOR_WIDTH_DEFAULT),
            "`modern` の既定は棒（`ui/16.2`）"
        );
        let (c, _) = read("[ui]\nstyle = \"classic\"\n");
        assert_eq!(c.indicator_width(), None, "`classic` の既定は棒なし");
        let (n, _) = read("[ui.list.selection]\nindicator = \"none\"\n");
        assert_eq!(n.indicator_width(), None, "明示の `none` は棒なし");
        let (cb, _) = read("[ui]\nstyle = \"classic\"\n[ui.list.selection]\nindicator = \"bar\"\n");
        assert_eq!(cb.indicator_width(), Some(INDICATOR_WIDTH_DEFAULT));
        let (b, _) = read("[ui.list.selection]\nindicator = \"bar\"\n");
        assert_eq!(
            b.indicator_width(),
            Some(INDICATOR_WIDTH_DEFAULT),
            "幅の既定"
        );
        for (bound, want) in [("0", Some(0)), ("100", Some(100))] {
            let (s, ids) = read(&format!(
                "[ui.list.selection]\nbackground_strength = {bound}\n"
            ));
            assert_eq!(s.list.selected_background_strength, want);
            assert!(ids.is_empty());
        }
        for bad in ["101", "-1", "50.5", "\"20\"", "true"] {
            let (s, ids) = read(&format!(
                "[ui.list.selection]\nbackground_strength = {bad}\n"
            ));
            assert_eq!(s.list.selected_background_strength, None, "{bad}");
            assert_eq!(ids, vec!["config.invalid_value"], "{bad}");
        }
        for (v, want) in [("1", Some(1)), ("8", Some(8))] {
            let (s, ids) = read(&format!("[ui.list.selection]\nindicator_width = {v}\n"));
            assert_eq!(s.list.selection_indicator_width, want);
            assert!(ids.is_empty());
        }
        for bad in ["0", "9", "3.5", "\"3\""] {
            let (s, ids) = read(&format!("[ui.list.selection]\nindicator_width = {bad}\n"));
            assert_eq!(s.list.selection_indicator_width, None, "{bad}");
            assert_eq!(ids, vec!["config.invalid_value"], "{bad}");
        }
        for bad in ["\"line\"", "1", "\"\""] {
            let (s, ids) = read(&format!("[ui.list.selection]\nindicator = {bad}\n"));
            assert_eq!(s.list.selection_indicator, None, "{bad}");
            assert_eq!(ids, vec!["config.invalid_value"], "{bad}");
        }
    }

    /// ダークの取得元の記録は、情報で、ログだけに残し（画面に出さない）、取得元の名前を詳細に持つ（`ui/16.12`）。
    #[test]
    fn ui_16_12_the_dark_colors_source_is_a_log_only_info_diag() {
        let d = Diag::new(
            UiDiag::DarkColorsSource,
            Detail::Name(crate::common::diag::SafeText::from_config("os")),
        );
        assert_eq!(d.id, "ui.dark_colors_source");
        assert_eq!(d.severity, Severity::Info);
        assert!(d.log_only, "画面に出さない");
        assert_eq!(
            d.log_text(),
            "INFO ui.dark_colors_source The source of the dark theme background and text colors. [name: os]"
        );
        for other in [UiDiag::ColorChangeReceived, UiDiag::WindowsColorUnavailable] {
            assert!(!Diag::new(other, Detail::None).log_only, "{}", other.id());
        }
    }

    /// 色の変更の通知の記録は、情報（画面の警告にならない）で、通知の名前を詳細に持つ（`ui/15.8`）。
    #[test]
    fn ui_15_8_the_color_change_notification_is_an_info_diag_with_the_message_name() {
        let d = Diag::new(
            UiDiag::ColorChangeReceived,
            Detail::Name(crate::common::diag::SafeText::from_config(
                "WM_SETTINGCHANGE ImmersiveColorSet",
            )),
        );
        assert_eq!(d.id, "ui.color_change_received");
        assert_eq!(d.severity, Severity::Info);
        assert_eq!(
            d.log_text(),
            "INFO ui.color_change_received A Windows color change notification was received. [name: WM_SETTINGCHANGE ImmersiveColorSet]"
        );
    }

    /// 診断: 識別子、重大度、文言は、他と重ならない（`ui/15.9`）。
    #[test]
    fn ui_15_9_the_unavailable_color_diag_is_a_warning_with_its_own_id_and_message() {
        let d = Diag::new(
            UiDiag::WindowsColorUnavailable,
            key_detail("ui.list.colors.selected_background"),
        );
        assert_eq!(d.id, "ui.windows_color_unavailable");
        assert_eq!(d.severity, Severity::Warn);
        assert_eq!(
            d.render(),
            "A Windows color could not be read. The default color is used for this item. [key: ui.list.colors.selected_background]"
        );
    }

    /// `ui` の設定、行と状態の書式、未知のキーの検査まで、実際の読み込みと同じ順に行う。
    fn read_checked(text: &str) -> (UiSettings, crate::ui::rowfmt::Format, Vec<String>) {
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(text.as_bytes(), &mut bag) else {
            panic!("parse")
        };
        let s = read_ui(&doc, &|_| None, &mut bag);
        let _ = crate::ui::rowfmt::read_row_format(&doc, &mut bag);
        let status = crate::ui::rowfmt::read_status_format(&doc, &mut bag);
        doc.report_unknown(&mut bag);
        let ids = bag
            .all()
            .iter()
            .map(|d| match &d.detail {
                Detail::Key { key, .. } => format!("{}:{}", d.id, key.as_str()),
                _ => d.id.to_string(),
            })
            .collect();
        (s, status, ids)
    }

    #[test]
    fn ui_9_12_classic_without_other_settings_equals_the_previous_fixed_values() {
        let (s, _, ids) = read_checked("[ui]\nstyle = \"classic\"\n");
        assert!(ids.is_empty());
        assert_eq!(s.style, UiStyle::Classic);
        assert_eq!(s.spacing(), Spacing::default());
        assert_eq!(s.user_style(), UserStyle::default());
        assert_eq!(s.corner(), Corner::System);
        assert_eq!(s.backdrop(false), Backdrop::None);
        // 要件 16 は、`classic` を変えない: 棒、ポインタの塗り、入力ボックスの線、丸い角、素材の上の層、Acrylic の文字。
        assert_eq!(s.indicator_width(), None);
        assert!(!s.hover_enabled() && !s.focus_line_enabled());
        assert_eq!(s.item_corner_px(96), 0);
        assert_eq!(s.item_corner_px(192), 0);
        // `classic` も、層は、`modern` と同じ（ライト 50、ダーク 30）。 選択した行は、`transparent` 以外は、追従しない。
        assert_eq!((s.layer_dark(false), s.layer_dark(true)), (false, true));
        assert!(!s.selected_follows_list(Backdrop::Mica));
        assert!(s.selected_follows_list(Backdrop::Transparent));
        assert!(!s.avoids_accent_text_on_acrylic());
        let layer = |os_dark| {
            resolve_opacity(
                Backdrop::Mica,
                &s.user_opacity(),
                s.layer_dark(os_dark),
                s.selected_follows_list(Backdrop::Mica),
            )
        };
        let light = layer(false);
        assert_eq!(
            (light.list.inner, light.status.inner, light.input.inner),
            (50, 50, 100),
            "`classic` の素材の上は、ライトの層"
        );
        assert_eq!(layer(true).list.inner, 30, "ダークの層");
        assert!(!s.list.same_as_input);
        assert!(s.input.font == FontConfig::default() && s.list.font == FontConfig::default());
        let mut bag = DiagBag::new();
        let set = s.area_fonts(&NoFonts, &mut bag);
        assert_eq!(
            (set.list.latin.face.clone(), set.list.latin.size_tenths),
            (None, None)
        );
        assert!(bag.all().is_empty());
    }

    struct NoFonts;
    impl FontProbe for NoFonts {
        fn is_installed(&self, _: &str) -> bool {
            false
        }
    }

    #[test]
    fn ui_13_1_without_a_style_the_modern_defaults_are_used() {
        let (s, _, ids) = read_checked("");
        // `modern` の既定: 層はテーマで決まり（ライト 50、ダーク 30）、Acrylic の文字の規則を使う（`ui/16.7`、`16.8`）。
        assert_eq!((s.layer_dark(false), s.layer_dark(true)), (false, true));
        assert!(s.selected_follows_list(Backdrop::Mica));
        assert!(s.avoids_accent_text_on_acrylic());
        let light = resolve_opacity(
            Backdrop::Mica,
            &s.user_opacity(),
            s.layer_dark(false),
            s.selected_follows_list(Backdrop::Mica),
        );
        assert_eq!((light.list.inner, light.status.inner), (50, 50));
        let (dark, _, _) = read_checked("[ui]\ntheme = \"dark\"\n");
        assert!(dark.layer_dark(false), "テーマの指定が、OS に優先する");
        assert!(ids.is_empty());
        assert_eq!(s.style, UiStyle::Modern);
        let m = crate::ui::style::style_spacing(UiStyle::Modern);
        let sp = s.spacing();
        assert_eq!(
            (
                sp.window_padding,
                sp.border_width,
                sp.input_border_width,
                sp.gap
            ),
            (
                i32::from(m.window_padding),
                i32::from(m.window_border),
                i32::from(m.input_border),
                i32::from(m.gap)
            )
        );
        assert_eq!(
            (sp.window_padding, sp.border_width, sp.input_border_width),
            (12, 0, 1)
        );
        assert_eq!(s.corner(), Corner::Round);
        assert_eq!(s.backdrop(false), Backdrop::None);
        let mut bag = DiagBag::new();
        let set = s.area_fonts(&NoFonts, &mut bag);
        assert_eq!(set.list.latin.size_tenths, Some(105));
        assert_eq!(set.status.latin.size_tenths, Some(90));
        assert!(bag.all().is_empty(), "スタイルの書体がなくても警告しない");
    }

    /// `backdrop` の新しい値 `transparent` と `layered` を読む。 既定は `none`。 ハイ コントラストでは、使わない（`ui/17.8`、`17.11`）。
    #[test]
    fn ui_17_the_transparent_and_layered_backdrops_are_read() {
        for (text, want) in [
            ("transparent", Backdrop::Transparent),
            ("Layered", Backdrop::Layered),
        ] {
            let (s, ids) = read(&format!("[ui.backdrop]\ntype = \"{text}\"\n"));
            assert!(ids.is_empty(), "{text}: {ids:?}");
            assert_eq!(s.backdrop(false), want, "{text}");
            assert_eq!(
                s.backdrop(true),
                Backdrop::None,
                "{text}: ハイ コントラスト"
            );
        }
        assert_eq!(read("").0.backdrop(false), Backdrop::None);
    }

    /// `window_opacity`: 10〜100 の整数。 範囲外、小数、型の誤りは、その項目だけ指定なし（既定の 80）にして警告する。
    /// `layered` でない間は、値があっても使わない（`ui/17.3`、`17.5`）。
    #[test]
    fn ui_17_5_window_opacity_is_read_in_range_and_used_only_by_layered() {
        let layered = |extra: &str| read(&format!("[ui.backdrop]\ntype = \"layered\"\n{extra}"));
        let (s, ids) = layered("");
        assert!(ids.is_empty());
        assert_eq!(s.window_alpha(Backdrop::Layered), Some(80), "既定");
        for ok in [10, 55, 100] {
            let (s, ids) = layered(&format!("window_opacity = {ok}\n"));
            assert!(ids.is_empty(), "{ok}: {ids:?}");
            assert_eq!(s.window_alpha(Backdrop::Layered), Some(ok as u8), "{ok}");
        }
        for bad in ["9", "0", "101", "-1", "50.5", "\"80\"", "true"] {
            let (s, ids) = layered(&format!("window_opacity = {bad}\n"));
            assert_eq!(ids, vec!["config.invalid_value"], "{bad}");
            assert_eq!(s.window_alpha(Backdrop::Layered), Some(80), "{bad}");
        }
        // `layered` 以外では、値があっても使わず、警告しない。
        let (s, ids) = read("[ui.backdrop]\ntype = \"transparent\"\nwindow_opacity = 30\n");
        assert!(ids.is_empty());
        for b in [
            Backdrop::None,
            Backdrop::Mica,
            Backdrop::Acrylic,
            Backdrop::MicaAlt,
            Backdrop::Transparent,
        ] {
            assert_eq!(s.window_alpha(b), None, "{b:?}");
        }
        assert_eq!(s.window.window_opacity, Some(30));
    }

    /// 層の選択は、スタイルによらず、配色（テーマ、OS）で決まる。 選択した行の追従は、`modern`、または `transparent`
    /// のときだけである（`ui/17.2`、`16.7`、`config-redesign/10.3`）。
    #[test]
    fn ui_17_2_the_layer_follows_the_theme_and_the_selection_follows_only_modern_or_transparent() {
        let classic = read("[ui]\nstyle = \"classic\"\ntheme = \"dark\"\n").0;
        let modern = read("[ui]\nstyle = \"modern\"\ntheme = \"light\"\n").0;
        assert!(classic.layer_dark(false));
        assert!(!modern.layer_dark(true));
        for (s, b, want) in [
            (&classic, Backdrop::Transparent, true),
            (&classic, Backdrop::Mica, false),
            (&classic, Backdrop::None, false),
            (&classic, Backdrop::Layered, false),
            (&modern, Backdrop::Transparent, true),
            (&modern, Backdrop::Mica, true),
            (&modern, Backdrop::Layered, true),
        ] {
            assert_eq!(s.selected_follows_list(b), want, "{:?} {b:?}", s.style);
        }
    }

    #[test]
    fn ui_13_12_style_corner_and_backdrop_are_read_and_bad_values_warn() {
        let (s, _, ids) = read_checked(
            "[ui]\nstyle = \"Classic\"\n[ui.window]\ncorner = \"small\"\n[ui.backdrop]\ntype = \"mica_alt\"\n[ui.input]\nborder_width = 3\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(s.style, UiStyle::Classic);
        assert_eq!(s.corner(), Corner::Small);
        assert_eq!(s.backdrop(false), Backdrop::MicaAlt);
        assert_eq!(s.backdrop(true), Backdrop::None);
        assert_eq!(s.input.border_width, Some(3));
        assert_eq!(
            (s.spacing().input_border_width, s.spacing().border_width),
            (3, 1)
        );
        for (text, path) in [
            ("[ui]\nstyle = \"fluent\"\n", "ui.style"),
            ("[ui]\nstyle = 1\n", "ui.style"),
            ("[ui.window]\ncorner = \"rounded\"\n", "ui.window.corner"),
            ("[ui.window]\ncorner = true\n", "ui.window.corner"),
            ("[ui.backdrop]\ntype = \"tabbed\"\n", "ui.backdrop.type"),
            ("[ui.backdrop]\ntype = [\"mica\"]\n", "ui.backdrop.type"),
            ("[ui.input]\nborder_width = 9\n", "ui.input.border_width"),
            ("[ui.input]\nborder_width = -1\n", "ui.input.border_width"),
        ] {
            let (s, _, ids) = read_checked(text);
            assert_eq!(ids, vec![format!("config.invalid_value:{path}")], "{text}");
            assert_eq!(s.style, UiStyle::Modern, "{text}");
            assert_eq!(s.corner(), Corner::Round, "{text}");
            assert_eq!(s.backdrop(false), Backdrop::None, "{text}");
            assert_eq!(s.input.border_width, None, "{text}");
        }
        for (v, want) in [("0", 0u8), ("8", 8)] {
            let (s, _, ids) = read_checked(&format!("[ui.input]\nborder_width = {v}\n"));
            assert!(ids.is_empty(), "{v}");
            assert_eq!(s.input.border_width, Some(want));
        }
    }

    /// 余白の各キー: 下限、上限は受け付け、上限 + 1、負、型の誤りは、既定値にして警告する（キーのパスを含む）。
    #[test]
    fn ui_9_9_spacing_keys_have_exact_ranges_and_fall_back_with_a_warning() {
        type Get = fn(&UiSettings) -> Option<u8>;
        let cases: [(&str, &str, i64, Get); 10] = [
            ("window", "padding", WINDOW_PADDING_MAX, |s| {
                s.window.padding
            }),
            ("window", "border_width", BORDER_WIDTH_MAX, |s| {
                s.window.border_width
            }),
            ("window", "gap", GAP_MAX, |s| s.window.gap),
            ("input", "border_width", BORDER_WIDTH_MAX, |s| {
                s.input.border_width
            }),
            ("input", "padding_x", INPUT_PADDING_MAX, |s| {
                s.input.padding_x
            }),
            ("input", "padding_y", INPUT_PADDING_MAX, |s| {
                s.input.padding_y
            }),
            ("list", "row_padding", ROW_PADDING_MAX, |s| {
                s.list.row_padding
            }),
            ("list", "line_spacing", LINE_SPACING_MAX, |s| {
                s.list.line_spacing
            }),
            ("status", "row_padding", ROW_PADDING_MAX, |s| {
                s.status.row_padding
            }),
            ("status", "line_spacing", LINE_SPACING_MAX, |s| {
                s.status.line_spacing
            }),
        ];
        assert_eq!(
            (
                WINDOW_PADDING_MAX,
                BORDER_WIDTH_MAX,
                GAP_MAX,
                INPUT_PADDING_MAX
            ),
            (64, 8, 32, 32)
        );
        assert_eq!((ROW_PADDING_MAX, LINE_SPACING_MAX), (16, 32));
        for (table, key, max, get) in cases {
            let path = format!("ui.{table}.{key}");
            for (v, want, warn) in [
                (0, Some(0u8), false),
                (1, Some(1), false),
                (max, Some(u8::try_from(max).unwrap()), false),
                (max + 1, None, true),
                (-1, None, true),
            ] {
                let (s, _, ids) = read_checked(&format!("[ui.{table}]\n{key} = {v}\n"));
                assert_eq!(get(&s), want, "{path} = {v}");
                assert_eq!(
                    ids,
                    if warn {
                        vec![format!("config.invalid_value:{path}")]
                    } else {
                        vec![]
                    },
                    "{path} = {v}"
                );
            }
            for bad in ["\"3\"", "2.5", "true", "[1]"] {
                let (s, _, ids) = read_checked(&format!("[ui.{table}]\n{key} = {bad}\n"));
                assert_eq!(get(&s), None, "{path} = {bad}");
                assert_eq!(
                    ids,
                    vec![format!("config.invalid_value:{path}")],
                    "{path} = {bad}"
                );
            }
        }
    }

    #[test]
    fn ui_10_1_position_memory_and_title_bar_default_to_off_and_do_not_touch_the_spacing() {
        let (s, _, ids) = read_checked("");
        assert!(ids.is_empty());
        assert!(!s.window.remember_position && !s.window.title_bar);
        let (s, _, ids) =
            read_checked("[ui.window]\nremember_position = true\ntitle_bar = true\npadding = 12\n");
        assert!(ids.is_empty(), "{ids:?}");
        assert!(s.window.remember_position && s.window.title_bar);
        assert_eq!(s.spacing().window_padding, 12);
        // 片方だけ
        let (s, _, _) = read_checked("[ui.window]\ntitle_bar = true\n");
        assert!(!s.window.remember_position && s.window.title_bar);
        let (s, _, _) = read_checked("[ui.window]\nremember_position = true\n");
        assert!(s.window.remember_position && !s.window.title_bar);
    }

    #[test]
    fn ui_10_1_a_wrong_type_falls_back_to_off_for_that_item_only_with_a_warning() {
        let (s, _, ids) =
            read_checked("[ui.window]\nremember_position = \"yes\"\ntitle_bar = true\n");
        assert!(!s.window.remember_position, "型の誤りは既定（偽）");
        assert!(s.window.title_bar, "ほかの項目に影響しない");
        assert_eq!(ids.len(), 1, "{ids:?}");
        assert!(ids[0].contains("remember_position"), "{ids:?}");
    }

    #[test]
    fn ui_9_7_spacing_values_reach_the_layout_spacing() {
        let (s, _, ids) = read_checked(
            "[ui.window]\npadding = 12\nborder_width = 2\ngap = 6\n[ui.input]\npadding_x = 9\npadding_y = 8\n[ui.list]\nrow_padding = 5\nline_spacing = 7\n[ui.status]\nrow_padding = 1\nline_spacing = 2\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(
            s.spacing(),
            Spacing {
                window_padding: 12,
                border_width: 2,
                input_border_width: 1,
                gap: 6,
                input_padding_x: 9,
                input_padding_y: 8,
                list_row_padding: 5,
                list_line_spacing: 7,
                status_row_padding: 1,
                status_line_spacing: 2,
                input_label_gap: 8,
                status_visible: true,
                list_row_height: SizeSpec::Auto,
                input_height: SizeSpec::Auto,
            }
        );
    }

    #[test]
    fn ui_9_1_fonts_are_read_per_area_and_the_input_ignores_cjk_face() {
        let (s, _, ids) = read_checked(
            "[ui.font]\nface = [\"Consolas\"]\ncjk_face = [\"BIZ UDGothic\", \"Meiryo UI\"]\nsize = 10\n\
             [ui.input.font]\nface = [\"Cascadia Mono\"]\nsize = 12\n\
             [ui.list.font]\nsize = 9\ncjk_face = [\"Yu Gothic UI\"]\n\
             [ui.status.font]\nface = [\"Segoe UI\"]\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(s.font.cjk_faces, vec!["BIZ UDGothic", "Meiryo UI"]);
        assert_eq!(s.font.size_tenths, Some(100));
        assert_eq!(s.input.font.faces, vec!["Cascadia Mono"]);
        assert_eq!(s.input.font.size_tenths, Some(120));
        assert_eq!(s.list.font.size_tenths, Some(90));
        assert_eq!(s.list.font.cjk_faces, vec!["Yu Gothic UI"]);
        assert!(s.list.font.faces.is_empty());
        assert_eq!(s.status.font.faces, vec!["Segoe UI"]);
        // 入力欄は 1 つの書体で、`cjk_face` を読まない（未知のキーの警告）。
        let (s, _, ids) = read_checked("[ui.input.font]\ncjk_face = [\"X\"]\n");
        assert!(s.input.font.cjk_faces.is_empty());
        assert_eq!(ids, vec!["config.unknown_key:ui.input.font.cjk_face"]);
        // 領域の大きさの誤りは、その項目だけ指定なしにする。
        let (s, _, ids) = read_checked("[ui.list.font]\nsize = 73\nface = [\"A\"]\n");
        assert_eq!(
            (s.list.font.size_tenths, s.list.font.faces),
            (None, vec!["A".to_string()])
        );
        assert_eq!(ids, vec!["config.invalid_value:ui.list.font.size"]);
    }

    #[test]
    fn ui_9_9_per_area_colors_are_read_and_invalid_ones_are_skipped_with_their_path() {
        let (s, _, ids) = read_checked(
            "[ui.colors]\ndim = \"#111111\"\naccent = \"#222222\"\nmark = \"#333333\"\nborder = \"#444444\"\n\
             [ui.input.colors]\nbackground = \"#2B2B2B\"\nforeground = \"#EEEEEE\"\nborder = \"#555555\"\nlabel = \"#00FF00\"\n\
             [ui.list.colors]\nbackground = \"#101010\"\n[ui.list.selection]\nbackground = \"#202020\"\n\
             [ui.status.colors]\nforeground = \"#303030\"\n",
        );
        assert_eq!(s.colors.border, Some(Rgb(0x44, 0x44, 0x44)));
        assert_eq!(s.colors.dim, Some(Rgb(0x11, 0x11, 0x11)));
        assert_eq!(s.input.colors.background, Some(Rgb(0x2B, 0x2B, 0x2B)));
        assert_eq!(s.input.colors.label, Some(Rgb(0, 0xFF, 0)));
        assert_eq!(s.list.colors.background, Some(Rgb(0x10, 0x10, 0x10)));
        assert_eq!(
            s.list.colors.selected_background,
            Some(Rgb(0x20, 0x20, 0x20))
        );
        assert_eq!(s.status.colors.foreground, Some(Rgb(0x30, 0x30, 0x30)));
        assert!(ids.is_empty(), "{ids:?}");
        // 配色の決定へ渡す色も、全体と領域ごとの指定を持つ。
        let style = s.user_style();
        assert_eq!(style.global.dim, Some(Rgb(0x11, 0x11, 0x11)));
        assert_eq!(style.input.background, Some(Rgb(0x2B, 0x2B, 0x2B)));
        assert_eq!(style.list.background, Some(Rgb(0x10, 0x10, 0x10)));
        assert_eq!(style.status.foreground, Some(Rgb(0x30, 0x30, 0x30)));
        let (s, _, ids) =
            read_checked("[ui.status.colors]\nmark = \"red\"\nforeground = \"#303030\"\n");
        assert_eq!(s.status.colors.mark, None);
        assert_eq!(s.status.colors.foreground, Some(Rgb(0x30, 0x30, 0x30)));
        assert_eq!(ids, vec!["ui.color_invalid:ui.status.colors.mark"]);
        // 一覧の色の表に、`border` はない（未知のキーの警告）。
        let (s, _, ids) = read_checked("[ui.list.colors]\nborder = \"#123456\"\n");
        assert_eq!(s.list.colors.border, None);
        assert_eq!(ids, vec!["config.unknown_key:ui.list.colors.border"]);
    }

    /// 不透明度の 9 つのキー: 0 と 100 は受け付け、101、-1、小数、文字列は、指定なしにして警告する（キーのパスを含む）。
    #[test]
    fn ui_13_14_opacity_keys_accept_0_to_100_and_fall_back_with_a_warning() {
        type Get = fn(&UserOpacity) -> Option<u8>;
        let cases: [(&str, &str, Get); 9] = [
            ("backdrop", "background_opacity", |o| o.window),
            ("backdrop", "margin_opacity", |o| o.window_margin),
            ("input", "background_opacity", |o| o.input),
            ("input", "margin_opacity", |o| o.input_margin),
            ("list", "background_opacity", |o| o.list),
            ("list", "margin_opacity", |o| o.list_margin),
            ("list.selection", "background_opacity", |o| o.selected),
            ("status", "background_opacity", |o| o.status),
            ("status", "margin_opacity", |o| o.status_margin),
        ];
        assert_eq!(OPACITY_MAX, 100);
        for (table, key, get) in cases {
            let path = format!("ui.{table}.{key}");
            for (v, want) in [("0", Some(0u8)), ("100", Some(100)), ("37", Some(37))] {
                let (s, _, ids) = read_checked(&format!("[ui.{table}]\n{key} = {v}\n"));
                assert_eq!(get(&s.user_opacity()), want, "{path} = {v}");
                assert!(ids.is_empty(), "{path} = {v}: {ids:?}");
                // ほかの 8 つの項目は、指定なしのまま（読み取り先の取り違えがない）。
                let others = cases
                    .iter()
                    .filter(|(t, k, _)| (*t, *k) != (table, key))
                    .map(|(_, _, g)| g(&s.user_opacity()));
                assert!(others.into_iter().all(|o| o.is_none()), "{path}");
            }
            for v in ["101", "-1", "50.5", "\"50\""] {
                let (s, _, ids) = read_checked(&format!("[ui.{table}]\n{key} = {v}\n"));
                assert_eq!(get(&s.user_opacity()), None, "{path} = {v}");
                assert_eq!(ids, vec![format!("config.invalid_value:{path}")], "{v}");
            }
        }
        assert_eq!(read_checked("").0.user_opacity(), UserOpacity::default());
    }

    /// カーソルの色は、入力ボックスの色の表だけで読む（`label` と同じ）。 全体の表では、未知のキーとして警告する。
    #[test]
    fn ui_13_18_caret_color_is_read_only_from_the_input_colors() {
        let (s, _, ids) = read_checked("[ui.input.colors]\ncaret = \"#1a2B3c\"\n");
        assert_eq!(s.input.colors.caret, Some(Rgb(0x1A, 0x2B, 0x3C)));
        assert_eq!(s.user_style().input.caret, Some(Rgb(0x1A, 0x2B, 0x3C)));
        assert!(ids.is_empty(), "{ids:?}");
        let (s, _, ids) = read_checked("[ui.input.colors]\ncaret = \"#123\"\n");
        assert_eq!(s.input.colors.caret, None);
        assert_eq!(ids, vec!["ui.color_invalid:ui.input.colors.caret"]);
        let (s, _, ids) = read_checked("[ui.colors]\ncaret = \"#123456\"\n");
        assert_eq!(s.input.colors.caret, None);
        assert_eq!(ids, vec!["config.unknown_key:ui.colors.caret"]);
    }

    #[test]
    fn ui_9_15_same_as_input_is_read_from_the_list_font_table() {
        let (s, _, ids) = read_checked("[ui.list.font]\nsame_as_input = true\n");
        assert!(s.list.same_as_input && ids.is_empty());
        let (s, _, ids) = read_checked("[ui.list.font]\nsame_as_input = \"yes\"\n");
        assert!(!s.list.same_as_input);
        assert_eq!(ids, vec!["config.invalid_value:ui.list.font.same_as_input"]);
        // 入力ボックスと状態の書体の表には、このキーがない。
        let (_, _, ids) = read_checked("[ui.input.font]\nsame_as_input = true\n");
        assert_eq!(ids, vec!["config.unknown_key:ui.input.font.same_as_input"]);
        let (_, _, ids) = read_checked("[ui.status.font]\nsame_as_input = true\n");
        assert_eq!(ids, vec!["config.unknown_key:ui.status.font.same_as_input"]);
    }

    /// `[ui.status]` の書式と外観が同じ表に共存しても、未知のキーの警告が出ず、書式も読める。
    #[test]
    fn ui_9_9_the_status_table_holds_both_the_format_and_the_appearance() {
        let (s, f, ids) = read_checked(
            "[ui.status]\nrow_padding = 2\nline_spacing = 4\n[ui.status.font]\nface = [\"Segoe UI\"]\n[ui.status.colors]\nforeground = \"#A0A0A0\"\n\
             [[ui.status.line]]\nelements = [{ type = \"count\" }]\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(
            (s.status.row_padding, s.status.line_spacing),
            (Some(2), Some(4))
        );
        assert_eq!(s.status.font.faces, vec!["Segoe UI"]);
        assert_eq!(f.lines.len(), 1);
        assert_ne!(f, crate::ui::rowfmt::default_status_format());
    }

    #[test]
    fn ui_9_1_area_fonts_resolve_through_the_settings() {
        struct All;
        impl FontProbe for All {
            fn is_installed(&self, _: &str) -> bool {
                true
            }
        }
        let (s, _, _) = read_checked(
            "[ui.input.font]\nface = [\"Consolas\"]\nsize = 11\n[ui.list.font]\nsame_as_input = true\ncjk_face = [\"BIZ UDGothic\"]\n",
        );
        let mut bag = DiagBag::new();
        let set = s.area_fonts(&All, &mut bag);
        assert!(bag.all().is_empty());
        assert_eq!(set.list.latin.face.as_deref(), Some("Consolas"));
        assert_eq!(set.list.latin.size_tenths, Some(110));
        assert_eq!(set.list.cjk.face.as_deref(), Some("BIZ UDGothic"));
        // 状態は、入力ボックスを引き継がず、スタイル（既定の modern）の書体になる。
        assert_eq!(
            set.status.latin.face.as_deref(),
            Some("Segoe UI Variable Text")
        );
    }

    #[test]
    fn ui_9_16_label_gap_defaults_to_8_and_accepts_0_to_32() {
        let (s, _, ids) = read_checked("");
        assert_eq!((s.input.label_gap, s.spacing().input_label_gap), (None, 8));
        assert!(ids.is_empty(), "{ids:?}");
        for v in [0, 1, 32] {
            let (s, _, ids) = read_checked(&format!("[ui.input]\nlabel_gap = {v}\n"));
            assert_eq!(s.spacing().input_label_gap, v, "{v}");
            assert!(ids.is_empty(), "{v} {ids:?}");
        }
    }

    #[test]
    fn ui_9_16_a_bad_label_gap_falls_back_to_the_default_with_a_warning() {
        for bad in ["33", "-1", "\"wide\"", "2.5", "true"] {
            let (s, _, ids) =
                read_checked(&format!("[ui.input]\nlabel_gap = {bad}\npadding_x = 3\n"));
            assert_eq!(s.input.label_gap, None, "{bad}");
            assert_eq!(s.input.padding_x, Some(3), "他の項目は、読む {bad}");
            assert_eq!(
                ids,
                vec!["config.invalid_value:ui.input.label_gap"],
                "{bad}"
            );
        }
    }

    #[test]
    fn ui_9_17_status_visible_defaults_to_true_and_reads_a_bool_without_unknown_key_warnings() {
        let (s, f, ids) = read_checked("");
        assert!(s.status.visible && s.spacing().status_visible);
        assert!(ids.is_empty(), "{ids:?}");
        let (s, f2, ids) = read_checked("[ui.status]\nvisible = false\n");
        assert!(!s.status.visible && !s.spacing().status_visible);
        assert!(ids.is_empty(), "未知の項目の警告が出ない {ids:?}");
        assert_eq!(f, f2, "状態の書式は、変わらない");
        let (s, _, ids) = read_checked("[ui.status]\nvisible = true\nrow_padding = 1\n");
        assert!(
            s.status.visible && s.status.row_padding == Some(1) && ids.is_empty(),
            "{ids:?}"
        );
    }

    #[test]
    fn ui_9_17_a_bad_status_visible_falls_back_to_true_with_a_warning() {
        for bad in ["\"no\"", "0", "1"] {
            let (s, _, ids) = read_checked(&format!("[ui.status]\nvisible = {bad}\n"));
            assert!(s.status.visible, "{bad}");
            assert_eq!(ids, vec!["config.invalid_value:ui.status.visible"], "{bad}");
        }
    }

    #[test]
    fn ui_11_1_ui_11_11_icon_size_row_height_and_input_height_are_auto_by_default() {
        let (s, _, ids) = read_checked("");
        assert!(ids.is_empty());
        assert_eq!(
            (
                s.icon_size,
                s.icon_min_size,
                s.list.row_height,
                s.input.height
            ),
            (SizeSpec::Auto, 16, SizeSpec::Auto, SizeSpec::Auto)
        );
        let (s, _, ids) = read_checked(
            "[ui.icons]\nsize = \"auto\"\nmin_size = 20\n[ui.list]\nrow_height = \"auto\"\n[ui.input]\nheight = \"auto\"\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(
            (
                s.icon_size,
                s.icon_min_size,
                s.list.row_height,
                s.input.height
            ),
            (SizeSpec::Auto, 20, SizeSpec::Auto, SizeSpec::Auto)
        );
        let (s, _, ids) = read_checked(
            "[ui.icons]\nsize = 32\n[ui.list]\nrow_height = 40\n[ui.input]\nheight = 36\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(s.icon_size, SizeSpec::Px(32));
        let sp = s.spacing();
        assert_eq!(
            (sp.list_row_height, sp.input_height),
            (SizeSpec::Px(40), SizeSpec::Px(36))
        );
    }

    #[test]
    fn ui_11_11_size_ranges_are_exact_and_errors_fall_back_with_a_warning() {
        // （表、キー、下限、上限）
        for (table, key, lo, hi) in [
            ("ui.icons", "size", 12, 64),
            ("ui.list", "row_height", 12, 128),
            ("ui.input", "height", 16, 128),
        ] {
            let get = |s: &UiSettings| match key {
                "size" => s.icon_size,
                "row_height" => s.list.row_height,
                _ => s.input.height,
            };
            for (v, want) in [
                (lo - 1, SizeSpec::Auto),
                (lo, SizeSpec::Px(lo)),
                (hi, SizeSpec::Px(hi)),
                (hi + 1, SizeSpec::Auto),
            ] {
                let (s, _, ids) = read_checked(&format!("[{table}]\n{key} = {v}\n"));
                assert_eq!(get(&s), want, "{key} = {v}");
                let warned = want == SizeSpec::Auto;
                assert_eq!(
                    ids,
                    if warned {
                        vec![format!("config.invalid_value:{table}.{key}")]
                    } else {
                        Vec::<String>::new()
                    },
                    "{key} = {v}"
                );
            }
            // config-redesign/11.1: `auto` は、前後の空白と大文字小文字を区別しない。
            for ok in ["\"Auto\"", "\" AUTO \""] {
                let (s, _, ids) = read_checked(&format!("[{table}]\n{key} = {ok}\n"));
                assert_eq!(get(&s), SizeSpec::Auto, "{key} = {ok}");
                assert!(ids.is_empty(), "{ok}: {ids:?}");
            }
            for bad in ["\"big\"", "20.5", "true", "[20]"] {
                let (s, _, ids) = read_checked(&format!("[{table}]\n{key} = {bad}\n"));
                assert_eq!(get(&s), SizeSpec::Auto, "{key} = {bad}");
                assert_eq!(
                    ids,
                    vec![format!("config.invalid_value:{table}.{key}")],
                    "{bad}"
                );
            }
        }
        for (v, want, warned) in [
            ("11", 16, true),
            ("12", 12, false),
            ("64", 64, false),
            ("65", 16, true),
            ("\"auto\"", 16, true),
        ] {
            let (s, _, ids) = read_checked(&format!("[ui.icons]\nmin_size = {v}\n"));
            assert_eq!(s.icon_min_size, want, "icon_min_size = {v}");
            assert_eq!(ids.len(), usize::from(warned), "{v}: {ids:?}");
        }
        // 誤りは、その項目だけ。 ほかの項目に影響しない。
        let (s, _, ids) = read_checked("[ui.icons]\nsize = 99\nmin_size = 20\n");
        assert_eq!((s.icon_size, s.icon_min_size), (SizeSpec::Auto, 20));
        assert_eq!(ids.len(), 1);
    }

    fn read_env(text: &str) -> (UiSettings, Vec<&'static str>) {
        let mut bag = DiagBag::new();
        let ConfigLoad::Loaded(doc) = parse(text.as_bytes(), &mut bag) else {
            panic!("parse")
        };
        let lookup =
            |name: &str| (name == "LOCALAPPDATA").then(|| r"C:\Users\u\AppData\Local".to_string());
        let s = read_ui(&doc, &lookup, &mut bag);
        doc.report_unknown(&mut bag);
        (s, bag.all().iter().map(|d| d.id).collect())
    }

    #[test]
    fn ui_12_1_icon_scaling_defaults_to_smooth_cached_and_accepts_four_values() {
        let (s, ids) = read_env("");
        assert_eq!(
            (s.icon_scaling, s.icon_cache_entries, s.icon_cache_dir),
            (IconScaling::SmoothCached, 256, None)
        );
        assert!(ids.is_empty());
        for (text, want) in [
            ("fast", IconScaling::Fast),
            ("smooth", IconScaling::Smooth),
            ("smooth_cached", IconScaling::SmoothCached),
            ("none", IconScaling::None),
            ("Fast", IconScaling::Fast),
            ("SMOOTH_CACHED", IconScaling::SmoothCached),
        ] {
            let (s, ids) = read_env(&format!("[ui.icons]\nscaling = \"{text}\"\n"));
            assert_eq!(s.icon_scaling, want, "{text}");
            assert!(ids.is_empty(), "{text}: {ids:?}");
        }
    }

    #[test]
    fn ui_12_15_unknown_or_mistyped_scaling_falls_back_with_a_warning() {
        for bad in ["\"smoth\"", "\"\"", "1", "true"] {
            let (s, ids) = read_env(&format!("[ui.icons]\nscaling = {bad}\n"));
            assert_eq!(s.icon_scaling, IconScaling::SmoothCached, "{bad}");
            assert_eq!(ids.len(), 1, "{bad}: {ids:?}");
        }
    }

    #[test]
    fn ui_12_15_icon_cache_entries_range_boundaries() {
        for (v, want, warns) in [
            ("31", 256, 1),
            ("32", 32, 0),
            ("65536", 65536, 0),
            ("65537", 256, 1),
            ("\"many\"", 256, 1),
        ] {
            let (s, ids) = read_env(&format!("[ui.icons]\ncache_entries = {v}\n"));
            assert_eq!(s.icon_cache_entries, want, "{v}");
            assert_eq!(ids.len(), warns, "{v}: {ids:?}");
        }
    }

    #[test]
    fn ui_12_15_icon_cache_dir_must_be_a_drive_absolute_path() {
        for (v, want) in [
            (r"'D:\cache'", Some(r"D:\cache")),
            ("'d:/cache'", Some("d:/cache")),
            (
                r"'%LOCALAPPDATA%\Furler\ic'",
                Some(r"C:\Users\u\AppData\Local\Furler\ic"),
            ),
        ] {
            let (s, ids) = read_env(&format!("[ui.icons]\ncache_dir = {v}\n"));
            assert_eq!(s.icon_cache_dir.as_deref(), want, "{v}");
            assert!(ids.is_empty(), "{v}: {ids:?}");
        }
        for v in [
            "'cache'",
            r"'.\cache'",
            r"'\cache'",
            r"'\\server\share\cache'",
            "'C:cache'",
            "''",
            "'1:/x'",
            r"'%UNDEFINED%\x'",
            "5",
        ] {
            let (s, ids) = read_env(&format!("[ui.icons]\ncache_dir = {v}\n"));
            assert_eq!(s.icon_cache_dir, None, "{v}");
            assert_eq!(ids.len(), 1, "{v}: {ids:?}");
        }
    }

    // ---- 文字の装飾の設定（要件 14。 13.7） ----

    /// `[ui.row]` がない、または `line` だけなら、既定（既定の装飾が有効、補いを許さない）。 警告しない。
    #[test]
    fn ui_14_9_row_options_default_when_absent_or_only_lines() {
        for text in [
            "",
            "[ui.list]\n",
            "[[ui.list.line]]\nelements = [{ type = \"name\" }]\n",
        ] {
            let (s, ids) = read(text);
            assert_eq!(s.row, RowOptions::default(), "{text}");
            assert!(ids.is_empty(), "{text}: {ids:?}");
        }
        assert!(RowOptions::default().defaults);
        assert!(!RowOptions::default().allow_plain_extension);
    }

    /// `defaults` と `allow_plain_extension` を読む。
    #[test]
    fn ui_14_9_row_options_are_read() {
        let (s, ids) =
            read("[ui.list]\ndefault_decoration = false\nallow_plain_extension = true\n");
        assert!(ids.is_empty());
        assert!(!s.row.defaults);
        assert!(s.row.allow_plain_extension);
        let (s, ids) =
            read("[ui.list]\ndefault_decoration = true\nallow_plain_extension = false\n");
        assert!(ids.is_empty());
        assert_eq!(s.row, RowOptions::default());
    }

    /// 未知の値と型の誤りは、その項目だけ既定にして `config.invalid_value` を警告する（要件 14.14）。
    #[test]
    fn ui_14_14_invalid_row_options_fall_back_per_item() {
        for text in [
            "[ui.list]\ndefault_decoration = \"some\"\nallow_plain_extension = true\n",
            "[ui.list]\ndefault_decoration = 1\nallow_plain_extension = true\n",
            "[ui.list]\ndefault_decoration = \"none\"\nallow_plain_extension = true\n",
        ] {
            let (s, ids) = read(text);
            assert!(s.row.defaults, "{text}: defaults falls back to all");
            assert!(
                s.row.allow_plain_extension,
                "{text}: the valid item is kept"
            );
            assert_eq!(ids, vec!["config.invalid_value"], "{text}");
        }
        let (s, ids) =
            read("[ui.list]\ndefault_decoration = false\nallow_plain_extension = \"yes\"\n");
        assert!(!s.row.defaults, "the valid item is kept");
        assert!(!s.row.allow_plain_extension);
        assert_eq!(ids, vec!["config.invalid_value"]);
        // `row` が表でない場合の警告は `rowfmt`（`ui.row_invalid`）が出す。 ここでは重ねない。
        let (s, ids) = read("[ui]\nlist = 3\n");
        assert_eq!(s.row, RowOptions::default());
        assert!(ids.is_empty(), "{ids:?}");
    }

    /// ラベルの装飾: 共通の指定に、モードの指定を、属性ごとに重ねる。 色がなければ既定（`[ui.input.colors] label`）。
    #[test]
    fn ui_14_12_label_style_overlays_mode_on_common_per_attribute() {
        let (s, ids) = read(
            "[ui.input.label]\nitalic = true\nunderline = true\ncolor = \"dim\"\n\
             [ui.input.label.args]\nbold = true\nunderline = false\n\
             [ui.input.label.run]\nstrike = true\ncolor = \"#102030\"\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        let args = s.input.label.resolve(LabelKind::Args);
        assert!(args.attrs.has(Attrs::BOLD) && args.attrs.has(Attrs::ITALIC));
        assert!(
            !args.attrs.has(Attrs::UNDERLINE),
            "the mode overrides the common value"
        );
        assert!(!args.attrs.has(Attrs::STRIKE));
        assert_eq!(args.color, ColorSpec::Dim, "color is inherited");
        let run = s.input.label.resolve(LabelKind::Run);
        assert!(run.attrs.has(Attrs::ITALIC) && run.attrs.has(Attrs::UNDERLINE));
        assert!(run.attrs.has(Attrs::STRIKE) && !run.attrs.has(Attrs::BOLD));
        assert_eq!(run.color, ColorSpec::Rgb(Rgb(0x10, 0x20, 0x30)));
    }

    /// ラベルの指定がない、または色がない: 装飾なし、色は既定（描画側が `[ui.input.colors] label` を使う）。
    #[test]
    fn ui_14_12_label_style_defaults_to_no_decoration_and_default_color() {
        let (s, ids) = read("");
        assert!(ids.is_empty());
        assert_eq!(s.input.label, LabelStyle::default());
        for kind in [LabelKind::Args, LabelKind::Run] {
            assert_eq!(s.input.label.resolve(kind), Decor::default());
        }
        let (s, _) = read("[ui.input.label.run]\nbold = true\n");
        assert_eq!(s.input.label.resolve(LabelKind::Args), Decor::default());
        assert_eq!(
            s.input.label.resolve(LabelKind::Run).color,
            ColorSpec::Default
        );
        // `color = "default"` は、共通の色を解除する。
        let (s, _) = read(
            "[ui.input.label]\ncolor = \"accent\"\n[ui.input.label.run]\ncolor = \"default\"\n",
        );
        assert_eq!(
            s.input.label.resolve(LabelKind::Args).color,
            ColorSpec::Accent
        );
        assert_eq!(
            s.input.label.resolve(LabelKind::Run).color,
            ColorSpec::Default
        );
    }

    /// 型の誤りと色の書式の誤りは、その項目だけを指定なしにして警告する。 ほかの項目と、ほかの表は残る。
    #[test]
    fn ui_14_14_invalid_label_items_are_dropped_individually() {
        let (s, ids) = read(
            "[ui.input.label]\nbold = \"yes\"\nitalic = true\ncolor = \"red\"\n\
             [ui.input.label.args]\nunderline = 1\ncolor = 5\nstrike = true\n\
             [ui.input.label.run]\ncolor = \"#FFF\"\nbold = true\n",
        );
        // bold = "yes"、color = "red"、underline = 1、color = 5、color = "#FFF" の 5 件。
        assert_eq!(ids, vec!["config.invalid_value"; 5]);
        assert_eq!(s.input.label.common.bold, None);
        assert_eq!(s.input.label.common.italic, Some(true));
        assert_eq!(s.input.label.common.color, None);
        assert_eq!(s.input.label.args.underline, None);
        assert_eq!(s.input.label.args.color, None);
        assert_eq!(s.input.label.args.strike, Some(true));
        assert_eq!(s.input.label.run.color, None);
        assert_eq!(s.input.label.run.bold, Some(true));
        // 表でない値は、警告して、指定なし。
        let (s, ids) = read("[ui.input]\nlabel = 3\n");
        assert_eq!(s.input.label, LabelStyle::default());
        assert_eq!(ids, vec!["config.invalid_value"]);
        let (s, ids) = read("[ui.input.label]\nargs = 3\nitalic = true\n");
        assert_eq!(s.input.label.args, Patch::default());
        assert_eq!(s.input.label.common.italic, Some(true));
        assert_eq!(ids, vec!["config.invalid_value"]);
    }

    /// 斜体の使用: 書式、状態の行、ラベルのどれかが指定していれば真。
    #[test]
    fn ui_14_13_uses_italic_combines_formats_and_label() {
        use crate::ui::rowfmt::{default_row_format, default_status_format};
        let none = default_row_format();
        let status = default_status_format();
        let (plain, _) = read("");
        assert!(!plain.uses_italic(&none, &status));
        let (label_only, _) = read("[ui.input.label.run]\nitalic = true\n");
        assert!(label_only.input.label.uses_italic());
        assert!(label_only.uses_italic(&none, &status));
        let (false_only, _) = read("[ui.input.label]\nitalic = false\nbold = true\n");
        assert!(!false_only.input.label.uses_italic());
        assert!(!false_only.uses_italic(&none, &status));
        // 書式が斜体を使うとき、ラベルの指定がなくても真。
        let mut italic_row = default_row_format();
        italic_row.lines[0].elements[2].attrs = Attrs::default().with(Attrs::ITALIC, true);
        assert!(plain.uses_italic(&italic_row, &status));
        let mut italic_status = default_status_format();
        italic_status.lines[0].elements[0].attrs = Attrs::default().with(Attrs::ITALIC, true);
        assert!(plain.uses_italic(&none, &italic_status));
    }

    /// 拡張子の補いの警告: 固定の英語の 1 文。 重さは警告。
    #[test]
    fn ui_14_10_ext_plain_restored_diag_is_a_fixed_warning() {
        let d = UiDiag::ExtPlainRestored;
        assert_eq!(d.id(), "ui.ext_plain_restored");
        assert_eq!(d.severity(), Severity::Warn);
        assert_eq!(
            d.message(),
            "The file extension was made distinct because its style matched the rest of the name."
        );
    }

    /// config-redesign/9.1、9.2、9.3、9.6、9.7: アイコン、警告、候補の行数、背景の素材の 13 キーを、新しい配置から読む。
    #[test]
    fn config_redesign_9_1_the_thirteen_moved_keys_are_read_from_their_new_tables() {
        let (s, _, ids) = read_checked(
            "[ui.icons]\nenabled = false\nsize = 32\nmin_size = 20\nscaling = \"fast\"\ncache_entries = 64\n\
             [ui.warnings]\nunreadable = false\nunreadable_seconds = 3\n\
             [ui.list]\nrows = 4\n\
             [ui.backdrop]\ntype = \"layered\"\nbackground_opacity = 10\nmargin_opacity = 20\nwindow_opacity = 30\n",
        );
        assert!(ids.is_empty(), "{ids:?}");
        assert!(!s.icons);
        assert_eq!((s.icon_size, s.icon_min_size), (SizeSpec::Px(32), 20));
        assert_eq!(
            (s.icon_scaling, s.icon_cache_entries),
            (IconScaling::Fast, 64)
        );
        assert!(!s.unreadable_warning);
        assert_eq!(s.unreadable_warning_seconds, 3);
        assert_eq!(s.rows, 4);
        assert_eq!(s.backdrop(false), Backdrop::Layered);
        assert_eq!(
            (
                s.window.background_opacity,
                s.window.margin_opacity,
                s.window.window_opacity
            ),
            (Some(10), Some(20), Some(30))
        );
    }

    /// config-redesign/2.1: 移った 13 個の旧キーは、読まれず、移行の案内になる（旧い真偽値の `ui.icons` を含む）。
    /// 型の誤り（`config.invalid_value`）や未知のキーの警告を、重ねない。
    #[test]
    fn config_redesign_2_1_the_old_locations_of_the_moved_keys_are_migrated_not_read() {
        use crate::common::config_legacy::report_legacy;
        let mut bag = DiagBag::new();
        let text = "[ui]\nrows = 3\nicons = false\nicon_size = 32\nicon_min_size = 20\nicon_scaling = \"fast\"\nicon_cache_entries = 64\nicon_cache_dir = 'C:\\c'\nunreadable_warning = false\nunreadable_warning_seconds = 1\n\
                    [ui.window]\nbackdrop = \"mica\"\nbackground_opacity = 1\nmargin_opacity = 2\nwindow_opacity = 30\nremember_position = true\n";
        let ConfigLoad::Loaded(doc) = parse(text.as_bytes(), &mut bag) else {
            panic!("parse")
        };
        report_legacy(&doc, &mut bag);
        let s = read_ui(&doc, &|_| None, &mut bag);
        doc.report_unknown(&mut bag);
        let ids: Vec<&str> = bag.all().iter().map(|d| d.id).collect();
        assert_eq!(ids, vec!["config.migrated_key"; 13], "{ids:?}");
        let d = UiSettings::default();
        assert_eq!(
            (s.rows, s.icons, s.icon_size),
            (d.rows, d.icons, d.icon_size)
        );
        assert_eq!(s.backdrop(false), Backdrop::None);
        assert!(s.window.remember_position, "an unmoved key is still read");
    }

    /// config-redesign/9.4: 既定の装飾は、候補の行（`[ui.list]`）と状態の行（`[ui.status]`）の、それぞれの真偽値で指定する。
    #[test]
    fn config_redesign_9_4_default_decoration_is_set_per_area() {
        let (s, ids) = read("");
        assert!(ids.is_empty());
        assert!(s.row.defaults && s.status.default_decoration);
        assert_eq!(s.status_row_options(), RowOptions::default());
        let (s, ids) = read("[ui.list]\ndefault_decoration = false\n");
        assert!(ids.is_empty(), "{ids:?}");
        assert!(!s.row.defaults && s.status.default_decoration);
        assert!(s.status_row_options().defaults);
        let (s, ids) = read("[ui.status]\ndefault_decoration = false\n");
        assert!(ids.is_empty(), "{ids:?}");
        assert!(s.row.defaults && !s.status.default_decoration);
        assert!(!s.status_row_options().defaults);
        let (s, ids) = read("[ui.status]\ndefault_decoration = \"none\"\n");
        assert!(
            s.status.default_decoration,
            "a wrong type falls back to true"
        );
        assert_eq!(ids, vec!["config.invalid_value"]);
    }

    /// config-redesign/9.5: 状態の行の通知の既定の色は、状態の行の指定（`[ui.status] default_decoration`）で変わる。
    /// 候補の行の指定には、影響されない。
    #[test]
    fn config_redesign_9_5_the_notice_color_follows_the_status_row_setting() {
        use crate::ui::decor::{DecorEnv, Role, effective_color};
        use crate::ui::textstyle::ColorSpec;
        use crate::ui::theme::Palette;
        let palette = Palette {
            bg: Rgb(0, 0, 0),
            fg: Rgb(1, 1, 1),
            sel_bg: Rgb(0, 0, 0),
            sel_fg: Rgb(0, 0, 0),
            dim: Rgb(0, 0, 0),
            accent: Rgb(0, 0, 0),
            mark: Rgb(2, 2, 2),
        };
        let notice = |s: &UiSettings| {
            let env = DecorEnv {
                opts: s.status_row_options(),
                palette,
                high_contrast: false,
            };
            effective_color(ColorSpec::Default, Role::Notice, false, &env)
        };
        let (on, _) = read("[ui.list]\ndefault_decoration = false\n");
        assert_eq!(
            notice(&on),
            Rgb(2, 2, 2),
            "the list setting does not matter"
        );
        let (off, _) = read("[ui.status]\ndefault_decoration = false\n");
        assert_eq!(notice(&off), Rgb(1, 1, 1));
    }

    /// config-redesign/2.1、9.8: 選択行の旧い 10 個のキーは、読まれず、移行の案内になる。 `[ui.list] hover`（真偽値）は、旧キーでない。
    #[test]
    fn config_redesign_9_8_the_old_selection_keys_are_migrated_not_read() {
        use crate::common::config_legacy::report_legacy;
        let mut bag = DiagBag::new();
        let text = "[ui.colors]\nselected_background = \"#111111\"\nselected_foreground = \"#222222\"\n\
                    [ui.list]\nhover = true\nselected_background_opacity = 5\nselected_background_strength = 6\nselection_indicator = \"bar\"\nselection_indicator_width = 7\n\
                    [ui.list.colors]\nselected_background = \"#333333\"\nselected_foreground = \"#444444\"\nindicator = \"#555555\"\nhover = \"#666666\"\n";
        let ConfigLoad::Loaded(doc) = parse(text.as_bytes(), &mut bag) else {
            panic!("parse")
        };
        report_legacy(&doc, &mut bag);
        let s = read_ui(&doc, &|_| None, &mut bag);
        doc.report_unknown(&mut bag);
        let ids: Vec<&str> = bag.all().iter().map(|d| d.id).collect();
        assert_eq!(ids, vec!["config.migrated_key"; 10], "{ids:?}");
        let d = UiSettings::default();
        assert_eq!(
            s.list,
            ListSettings {
                hover: Some(true),
                ..d.list
            }
        );
        assert_eq!(s.colors, d.colors);
    }

    /// config-redesign/10.1、10.2: 背景色の指定は、不透明度を 100 % にしない。 不透明度を書いたときは、その値を使う。
    #[test]
    fn config_redesign_10_1_a_background_color_does_not_change_the_opacity() {
        let opacity = |text: &str| {
            let (s, _) = read(text);
            resolve_opacity(
                Backdrop::Mica,
                &s.user_opacity(),
                s.layer_dark(false),
                s.selected_follows_list(Backdrop::Mica),
            )
        };
        let plain = opacity("");
        for text in [
            "[ui.colors]\nbackground = \"#102030\"\n",
            "[ui.list.colors]\nbackground = \"#102030\"\n[ui.status.colors]\nbackground = \"windows_accent\"\n",
            "[ui.input.colors]\nbackground = \"#102030\"\n",
        ] {
            assert_eq!(opacity(text), plain, "{text}");
        }
        let written = opacity(
            "[ui.list.colors]\nbackground = \"#102030\"\n[ui.list]\nbackground_opacity = 70\n",
        );
        assert_eq!(written.list.inner, 70);
        assert_eq!(written.status.inner, plain.status.inner);
    }

    /// config-redesign/11.4: フォントの名前は、単一の文字列、または文字列の配列で書ける。 空の文字列は警告して読み飛ばし、
    /// 空の配列とは区別する（空の配列は、警告しない）。 自由な文字列は、変換しない（`11.2`）。
    #[test]
    fn config_redesign_11_4_font_names_accept_a_string_or_an_array_and_warn_on_an_empty_string() {
        let (s, ids) = read("[ui.font]\nface = \"Yu Gothic UI\"\ncjk_face = [\" Meiryo UI\"]\n");
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(s.font.faces, vec!["Yu Gothic UI".to_string()]);
        assert_eq!(
            s.font.cjk_faces,
            vec![" Meiryo UI".to_string()],
            "not converted"
        );
        let (s, ids) = read("[ui.font]\nface = []\n");
        assert!(s.font.faces.is_empty() && ids.is_empty(), "{ids:?}");
        let (s, ids) = read("[ui.font]\nface = \"\"\n");
        assert!(s.font.faces.is_empty());
        assert_eq!(ids, vec!["config.invalid_value"]);
        let (s, ids) = read("[ui.font]\nface = [\"A\", \"\", \"B\"]\n");
        assert_eq!(s.font.faces, vec!["A".to_string(), "B".to_string()]);
        assert_eq!(ids, vec!["config.invalid_value"]);
        let (_, ids) = read("[ui.font]\nface = 3\n");
        assert_eq!(ids, vec!["config.invalid_value"]);
    }
}
