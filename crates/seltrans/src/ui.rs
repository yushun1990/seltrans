//! One reusable native GTK/libadwaita window, owned by the resident process.
//! Passage and word selections are analyzed off the GTK thread; completions are
//! fenced by invocation sequence so a stale response never overwrites a
//! newer invocation.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use adw::{gio, glib, gtk};

use crate::highlight::render_highlighted_passage;
use crate::logos::seltrans_logo_texture;
use crate::notebook_ui::{NotebookHandle, NotebookView, save_toggle_button};
use crate::settings_ui::{ProviderHandle, SettingsView, matches_accelerator};
use crate::speech::SpeechPlayer;

pub const APP_ID: &str = "io.github.yushun1990.seltrans";
const APP_DBUS_PATH: &str = "/io/github/yushun1990/seltrans";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupMode {
    Hidden,
    PresentWindow,
    OpenSettings,
}
use seltrans_core::analysis::{
    ExpressionKind, ExpressionNote, PassageAnalysis, ProviderError, TranslationProvider,
    VocabularyNote, WordSense,
};
use seltrans_core::classifier::{classify_selection, trim_selection_punctuation};
use seltrans_core::domain::{LearningItemKind, SaveDraft, SelectionMode};
use seltrans_core::ipc::Invocation;
use seltrans_core::notebook::LearningRepository;
use seltrans_core::pronunciation::{dj_ipa, us_ipa};

/// Cooldown after auto-collapsing or auto-expanding the passage panel so
/// trackpad inertia never causes rapid oscillation.
const COLLAPSE_COOLDOWN: Duration = Duration::from_millis(350);

/// Application-level styling beyond the libadwaita defaults.
/// Only semantic named theme colors are referenced so light, dark and
/// high-contrast styles stay crisp and legible without per-variant overrides.
const APP_CSS: &str = "
.mode-badge {
    border-radius: 9999px;
    padding: 3px 10px;
    background-color: alpha(@accent_color, 0.14);
    color: @accent_color;
    font-size: 82%;
    font-weight: 700;
}
.section-label {
    font-size: 82%;
    font-weight: 700;
    opacity: 0.72;
}
.accent-label {
    color: @accent_color;
    opacity: 1.0;
}
.card-pad {
    padding: 16px 18px;
}
.source-card {
    background-color: alpha(@window_fg_color, 0.035);
    box-shadow: none;
    border: 1px solid alpha(@window_fg_color, 0.09);
}
.translation-card {
    border: 1px solid alpha(@accent_color, 0.22);
}
.loading-card {
    padding: 20px 18px;
    border: 1px solid alpha(@window_fg_color, 0.08);
}
.error-card {
    background-color: alpha(@error_color, 0.06);
    box-shadow: none;
    border: 1px solid alpha(@error_color, 0.28);
}
.error-title {
    color: @error_color;
    font-weight: 700;
}
.source-text {
    line-height: 1.65;
    opacity: 0.94;
}
.translation-text {
    font-size: 106%;
    line-height: 1.72;
}
.word-title {
    font-size: 190%;
    font-weight: 700;
    line-height: 1.2;
}
.sense-row {
    padding-top: 10px;
    padding-bottom: 10px;
}
.sense-meaning {
    font-size: 104%;
    line-height: 1.62;
}
.pos-pill {
    border-radius: 6px;
    padding: 2px 8px;
    background-color: alpha(@accent_color, 0.13);
    color: @accent_color;
    font-size: 85%;
    font-weight: 700;
    min-width: 44px;
}
button.copy-btn {
    padding: 2px 8px;
    min-width: 68px;
    min-height: 26px;
    font-size: 84%;
    opacity: 0.78;
}
button.copy-btn:hover {
    opacity: 1.0;
}
button.collapse-btn {
    padding: 2px 8px;
    min-height: 26px;
    font-size: 82%;
    opacity: 0.74;
}
button.collapse-btn:hover {
    opacity: 1.0;
}
button.collapsed-passage-bar {
    padding: 8px 14px;
    border-radius: 10px;
    background-color: alpha(@accent_color, 0.08);
    border: 1px solid alpha(@accent_color, 0.22);
    transition: background-color 140ms ease, border-color 140ms ease;
}
button.collapsed-passage-bar:hover {
    background-color: alpha(@accent_color, 0.14);
    border-color: alpha(@accent_color, 0.36);
}
.collapsed-pill {
    border-radius: 9999px;
    padding: 2px 8px;
    background-color: alpha(@accent_color, 0.16);
    color: @accent_color;
    font-size: 78%;
    font-weight: 700;
}
button.speech-btn {
    border-radius: 9999px;
    padding: 3px 11px;
    min-width: 76px;
    min-height: 28px;
    font-size: 86%;
    background-color: alpha(@window_fg_color, 0.07);
}
button.speech-btn:hover {
    background-color: alpha(@accent_color, 0.14);
    color: @accent_color;
}
button.speech-btn.playing {
    background-color: alpha(@accent_color, 0.18);
    color: @accent_color;
}
button.speech-icon-btn {
    border-radius: 9999px;
    padding: 4px 6px;
    min-width: 28px;
    min-height: 26px;
    background-color: alpha(@window_fg_color, 0.06);
}
button.speech-icon-btn:hover {
    background-color: alpha(@accent_color, 0.14);
    color: @accent_color;
}
button.speech-icon-btn.playing {
    background-color: alpha(@accent_color, 0.18);
    color: @accent_color;
}
button.save-btn {
    border-radius: 9999px;
    padding: 2px 10px;
    min-height: 26px;
    font-size: 84%;
    background-color: alpha(@window_fg_color, 0.06);
}
button.save-btn:hover {
    background-color: alpha(@warning_color, 0.15);
    color: @warning_color;
}
button.save-icon-btn {
    border-radius: 9999px;
    padding: 4px 6px;
    min-width: 28px;
    min-height: 26px;
    background-color: alpha(@window_fg_color, 0.06);
}
button.save-icon-btn:hover {
    background-color: alpha(@warning_color, 0.15);
    color: @warning_color;
}
button.saved-star {
    background-color: alpha(@warning_color, 0.18);
    color: @warning_color;
}
button.saved-elsewhere {
    background-color: alpha(@accent_color, 0.14);
    color: @accent_color;
}
button.delete-icon-btn {
    border-radius: 9999px;
    padding: 4px 6px;
    min-width: 28px;
    min-height: 26px;
    opacity: 0.72;
}
button.delete-icon-btn:hover {
    opacity: 1.0;
    background-color: alpha(@error_color, 0.14);
    color: @error_color;
}
button.notebook-nav-btn {
    padding: 3px 10px;
    border-radius: 8px;
}
button.notebook-nav-btn.active-nav {
    background-color: alpha(@accent_color, 0.16);
    color: @accent_color;
}
button.filter-chip {
    border-radius: 9999px;
    padding: 3px 11px;
    min-height: 26px;
    font-size: 84%;
    font-weight: 600;
    background-color: alpha(@window_fg_color, 0.06);
    border: 1px solid transparent;
}
button.filter-chip:hover {
    background-color: alpha(@window_fg_color, 0.11);
}
button.filter-chip:checked {
    background-color: alpha(@accent_color, 0.16);
    color: @accent_color;
    border-color: alpha(@accent_color, 0.30);
}
button.context-toggle {
    padding: 2px 8px;
    min-height: 24px;
    font-size: 82%;
    opacity: 0.76;
}
button.context-toggle:hover {
    opacity: 1.0;
}
.context-quote {
    padding: 10px 12px;
    border-radius: 8px;
    background-color: alpha(@window_fg_color, 0.04);
    border: 1px solid alpha(@window_fg_color, 0.08);
}
.ipa-badge {
    border-radius: 4px;
    padding: 1px 6px;
    background-color: alpha(@window_fg_color, 0.09);
    font-size: 78%;
    font-weight: 700;
    opacity: 0.82;
}
.ipa-text {
    font-family: monospace;
    font-size: 93%;
    opacity: 0.78;
}
.lemma-tag {
    border-radius: 6px;
    padding: 1px 7px;
    background-color: alpha(@window_fg_color, 0.07);
    font-size: 82%;
    opacity: 0.78;
}
.legend-dot {
    min-width: 8px;
    min-height: 8px;
    border-radius: 9999px;
}
.legend-dot-vocab {
    background-color: @accent_color;
}
.legend-dot-expr {
    background-color: @warning_color;
}
.legend-text {
    font-size: 78%;
    opacity: 0.72;
}
.row-pad {
    padding: 14px 16px;
}
.note-term {
    font-size: 107%;
    font-weight: 700;
    line-height: 1.35;
}
.note-meaning {
    line-height: 1.56;
}
.pill {
    border-radius: 9999px;
    padding: 2px 10px;
    background-color: alpha(@accent_color, 0.13);
    color: @accent_color;
    font-size: 82%;
    font-weight: 600;
}
.pill-warm {
    background-color: alpha(@warning_color, 0.16);
    color: @warning_color;
}
.pill-tech {
    background-color: alpha(@success_color, 0.15);
    color: @success_color;
}
.count-pill {
    border-radius: 9999px;
    padding: 1px 8px;
    background-color: alpha(@accent_color, 0.14);
    color: @accent_color;
    font-size: 80%;
    font-weight: 700;
}
.count-pill-expr {
    border-radius: 9999px;
    padding: 1px 8px;
    background-color: alpha(@warning_color, 0.16);
    color: @warning_color;
    font-size: 80%;
    font-weight: 700;
}
.guide-card {
    padding: 16px 18px;
}
.keycap {
    border-radius: 5px;
    padding: 2px 7px;
    background-color: alpha(@window_fg_color, 0.08);
    border: 1px solid alpha(@window_fg_color, 0.16);
    font-family: monospace;
    font-size: 82%;
    font-weight: 600;
}
button.provider-tile {
    border-radius: 12px;
    padding: 8px 6px;
    background-color: alpha(@window_fg_color, 0.04);
    border: 1.5px solid alpha(@window_fg_color, 0.10);
    transition: background-color 120ms ease, border-color 120ms ease;
}
button.provider-tile:hover {
    background-color: alpha(@window_fg_color, 0.08);
    border-color: alpha(@window_fg_color, 0.22);
}
button.provider-tile-selected {
    background-color: alpha(@accent_color, 0.13);
    border-color: alpha(@accent_color, 0.72);
}
.provider-tile-label {
    font-weight: 600;
}
button.shortcut-recorder-btn {
    border-radius: 8px;
    padding: 4px 8px;
    min-height: 30px;
}
button.recording-active {
    background-color: alpha(@accent_color, 0.14);
    border: 1px solid alpha(@accent_color, 0.45);
}
";

/// Why an analysis could not be produced, combining configuration
/// problems (resident startup) with provider failures (request time).
#[derive(Debug, Clone)]
enum AnalysisFailure {
    NotConfigured(String),
    Provider(ProviderError),
}

impl AnalysisFailure {
    fn summary_and_detail(&self) -> (&'static str, String) {
        match self {
            Self::NotConfigured(reason) => ("翻译服务未配置", reason.clone()),
            Self::Provider(error) => match error {
                ProviderError::MissingApiKey { env_var } => (
                    "未设置 API 密钥",
                    format!(
                        "可点击「配置 AI 服务」将密钥安全存入系统密钥环，或在启动前设置环境变量 {env_var}"
                    ),
                ),
                ProviderError::Timeout { after_secs } => (
                    "请求超时",
                    format!("服务在 {after_secs} 秒内未响应，请稍后点击重试"),
                ),
                ProviderError::Auth { status } => (
                    "API 密钥验证失败",
                    format!(
                        "服务拒绝了当前密钥（HTTP {status}），请点击「配置 AI 服务」检查密钥与模型访问权限"
                    ),
                ),
                ProviderError::RateLimited => (
                    "请求过于频繁",
                    "翻译服务当前正在限流，请稍后重试".to_owned(),
                ),
                ProviderError::Network(reason) => ("无法连接到翻译服务", reason.clone()),
                ProviderError::MalformedResponse(reason) => {
                    ("服务返回内容无法解析", reason.clone())
                }
                ProviderError::Api { status, message } => {
                    ("翻译服务返回错误", format!("HTTP {status}：{message}"))
                }
            },
        }
    }

    fn shows_settings_action(&self) -> bool {
        matches!(
            self,
            Self::NotConfigured(_)
                | Self::Provider(
                    ProviderError::MissingApiKey { .. }
                        | ProviderError::Auth { .. }
                        | ProviderError::Network(_)
                        | ProviderError::Api { .. }
                )
        )
    }

    fn prefers_settings_action(&self) -> bool {
        matches!(
            self,
            Self::NotConfigured(_)
                | Self::Provider(ProviderError::MissingApiKey { .. } | ProviderError::Auth { .. })
        )
    }
}

enum ReadingResult {
    Word(Vec<WordSense>),
    Passage(PassageAnalysis),
}

/// The display drops any result whose invocation has been superseded.
struct AnalysisOutcome {
    sequence: u64,
    result: Result<ReadingResult, AnalysisFailure>,
}

struct HighlightState {
    source: String,
    vocabulary: Vec<VocabularyNote>,
    expressions: Vec<ExpressionNote>,
}

/// Inline error card with full wrapped diagnostics, setup shortcut, and retry.
#[derive(Clone)]
struct ErrorCard {
    root: gtk::Box,
    title: gtk::Label,
    detail: gtk::Label,
    settings_button: gtk::Button,
    retry_button: gtk::Button,
}

impl ErrorCard {
    fn new() -> Self {
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .build();
        root.add_css_class("card");
        root.add_css_class("card-pad");
        root.add_css_class("error-card");

        let header = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .valign(gtk::Align::Center)
            .build();

        let icon = gtk::Image::from_icon_name("dialog-warning-symbolic");
        icon.add_css_class("error");
        header.append(&icon);

        let title = gtk::Label::new(None);
        title.set_xalign(0.0);
        title.set_hexpand(true);
        title.add_css_class("error-title");
        header.append(&title);

        let settings_button = gtk::Button::new();
        settings_button.set_child(Some(
            &adw::ButtonContent::builder()
                .icon_name("emblem-system-symbolic")
                .label("配置 AI 服务")
                .build(),
        ));
        settings_button.set_tooltip_text(Some("打开 AI 服务与 API Key 配置向导 (Ctrl+,)"));
        settings_button.set_visible(false);
        header.append(&settings_button);

        let retry_button = gtk::Button::new();
        retry_button.set_child(Some(
            &adw::ButtonContent::builder()
                .icon_name("view-refresh-symbolic")
                .label("重试")
                .build(),
        ));
        retry_button.add_css_class("suggested-action");
        retry_button.set_tooltip_text(Some("重新请求分析 (Ctrl+R)"));
        header.append(&retry_button);

        root.append(&header);

        let detail = selectable_label(None);
        detail.add_css_class("caption");
        detail.add_css_class("dim-label");
        root.append(&detail);

        Self {
            root,
            title,
            detail,
            settings_button,
            retry_button,
        }
    }

    fn set_failure(&self, failure: &AnalysisFailure) {
        let (summary, detail) = failure.summary_and_detail();
        self.title.set_text(summary);
        self.detail.set_text(&detail);
        self.detail.select_region(0, 0);
        self.settings_button
            .set_visible(failure.shows_settings_action());
        if failure.prefers_settings_action() {
            self.settings_button.add_css_class("suggested-action");
            self.retry_button.remove_css_class("suggested-action");
        } else {
            self.settings_button.remove_css_class("suggested-action");
            self.retry_button.add_css_class("suggested-action");
        }
    }
}

/// Coordinated two-region passage reading view:
/// - Top region: collapsible `原文 + 译文` panel (`gtk::Revealer`) paired with
///   a single-line sticky summary bar when collapsed.
/// - Bottom region: independent scrollable `重点词汇` + `表达与用法` lists.
///
/// Scrolling down in the notes list smoothly collapses the top region without
/// viewport rebound jitter; clicking the bar or scrolling up at the top of the
/// notes list expands it back.
#[derive(Clone)]
struct PassageView {
    root: gtk::Box,
    collapsed_bar_revealer: gtk::Revealer,
    collapsed_preview: gtk::Label,
    passage_revealer: gtk::Revealer,
    passage_scroll: gtk::ScrolledWindow,
    collapse_button: gtk::Button,
    notes_separator: gtk::Separator,
    notes_scroll: gtk::ScrolledWindow,
    is_collapsed: Rc<Cell<bool>>,
    has_notes: Rc<Cell<bool>>,
    last_toggle_at: Rc<Cell<Option<Instant>>>,
    source_plain: Rc<RefCell<String>>,
    highlight_state: Rc<RefCell<Option<HighlightState>>>,
    source_label: gtk::Label,
    legend_vocab: gtk::Box,
    legend_expr: gtk::Box,
    result_stack: gtk::Stack,
    loading_spinner: gtk::Spinner,
    translation_label: gtk::Label,
    vocabulary_section: gtk::Box,
    vocabulary_count: gtk::Label,
    vocabulary_notes: gtk::ListBox,
    expressions_section: gtk::Box,
    expressions_count: gtk::Label,
    expression_notes: gtk::ListBox,
    error_card: ErrorCard,
}

impl PassageView {
    fn new(overlay: &adw::ToastOverlay, speech: &Rc<SpeechPlayer>) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_vexpand(true);

        let is_collapsed = Rc::new(Cell::new(false));
        let has_notes = Rc::new(Cell::new(false));
        let last_toggle_at = Rc::new(Cell::new(None::<Instant>));
        let source_plain = Rc::new(RefCell::new(String::new()));
        let highlight_state = Rc::new(RefCell::new(None::<HighlightState>));

        // Compact sticky bar revealed while the passage cards are collapsed.
        let collapsed_bar_revealer = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::SlideDown)
            .transition_duration(180)
            .reveal_child(false)
            .build();
        let bar_inner = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .valign(gtk::Align::Center)
            .build();
        let bar_pill = gtk::Label::new(Some("原文与译文"));
        bar_pill.add_css_class("collapsed-pill");
        bar_inner.append(&bar_pill);

        let collapsed_preview = gtk::Label::new(None);
        collapsed_preview.set_xalign(0.0);
        collapsed_preview.set_hexpand(true);
        collapsed_preview.set_single_line_mode(true);
        collapsed_preview.set_ellipsize(gtk::pango::EllipsizeMode::End);
        collapsed_preview.add_css_class("caption");
        collapsed_preview.add_css_class("dim-label");
        bar_inner.append(&collapsed_preview);

        let expand_hint = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(4)
            .valign(gtk::Align::Center)
            .build();
        let expand_label = gtk::Label::new(Some("展开"));
        expand_label.add_css_class("caption");
        expand_label.add_css_class("accent-label");
        expand_hint.append(&expand_label);
        let expand_icon = gtk::Image::from_icon_name("pan-down-symbolic");
        expand_icon.add_css_class("accent-label");
        expand_hint.append(&expand_icon);
        bar_inner.append(&expand_hint);

        let collapsed_bar_btn = gtk::Button::new();
        collapsed_bar_btn.set_child(Some(&bar_inner));
        collapsed_bar_btn.add_css_class("collapsed-passage-bar");
        collapsed_bar_btn.set_tooltip_text(Some("点击展开原文与译文"));

        collapsed_bar_btn.set_hexpand(true);
        let bar_wrap = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .margin_top(10)
            .margin_bottom(6)
            .margin_start(20)
            .margin_end(20)
            .build();
        bar_wrap.append(&collapsed_bar_btn);
        let bar_clamp = adw::Clamp::builder()
            .maximum_size(740)
            .tightening_threshold(580)
            .child(&bar_wrap)
            .build();
        collapsed_bar_revealer.set_child(Some(&bar_clamp));
        root.append(&collapsed_bar_revealer);

        // Top collapsible region: Original text + Translation / Loading / Error.
        let passage_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(14)
            .margin_top(16)
            .margin_bottom(14)
            .margin_start(20)
            .margin_end(20)
            .build();

        // Original passage card: always anchored at the top.
        let source_card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .build();
        source_card.add_css_class("card");
        source_card.add_css_class("card-pad");
        source_card.add_css_class("source-card");

        let source_header = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .valign(gtk::Align::Center)
            .build();
        let source_title = section_label("原文");
        source_header.append(&source_title);

        let legend_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        let legend_vocab = legend_item("legend-dot-vocab", "重点词汇");
        let legend_expr = legend_item("legend-dot-expr", "表达与用法");
        legend_box.append(&legend_vocab);
        legend_box.append(&legend_expr);
        source_header.append(&legend_box);

        let source_label = selectable_label(None);
        source_label.add_css_class("source-text");
        let read = source_speech_button(&source_label, speech, overlay);
        source_header.append(&read);

        // Keep the same start/stop control available when notes collapse the source.
        let compact = gtk::ToggleButton::new();
        compact.add_css_class("flat");
        compact.add_css_class("speech-icon-btn");
        compact.set_icon_name("audio-volume-high-symbolic");
        compact.set_sensitive(read.is_sensitive());
        compact.set_focus_on_click(false);
        compact.connect_toggled(|button| {
            button.set_icon_name(if button.is_active() {
                "media-playback-stop-symbolic"
            } else {
                "audio-volume-high-symbolic"
            });
        });
        read.bind_property("active", &compact, "active")
            .bidirectional()
            .build();
        read.bind_property("tooltip-text", &compact, "tooltip-text")
            .sync_create()
            .build();
        bar_wrap.append(&compact);

        let copy_source = copy_button("复制原文", "已复制原文", overlay, {
            let source_plain = source_plain.clone();
            move || source_plain.borrow().clone()
        });
        source_header.append(&copy_source);

        source_card.append(&source_header);
        source_card.append(&source_label);
        passage_box.append(&source_card);

        // Result slot below the original text: loading / translation card / error.
        let result_stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(140)
            .vhomogeneous(false)
            .build();

        let (loading_card, loading_spinner) = build_loading_card(
            "正在翻译并整理词汇和表达…",
            "译文、原文关键词标注、重点词汇与表达用法将在完成后显示",
        );
        result_stack.add_named(&loading_card, Some("loading"));

        let (translation_card, translation_header, translation_label) = build_reading_card(
            "译文",
            "复制译文 (Ctrl+C)",
            "已复制译文",
            &["card", "card-pad", "translation-card"],
            true,
            overlay,
        );
        translation_label.add_css_class("translation-text");

        let collapse_button = gtk::Button::new();
        collapse_button.set_child(Some(
            &adw::ButtonContent::builder()
                .icon_name("pan-up-symbolic")
                .label("收起")
                .build(),
        ));
        collapse_button.add_css_class("flat");
        collapse_button.add_css_class("collapse-btn");
        collapse_button.set_tooltip_text(Some("收起原文与译文，专注查看下方词汇与表达"));
        collapse_button.set_visible(false);
        translation_header.append(&collapse_button);

        result_stack.add_named(&translation_card, Some("content"));

        let error_card = ErrorCard::new();
        result_stack.add_named(&error_card.root, Some("error"));
        result_stack.set_visible_child_name("loading");

        passage_box.append(&result_stack);

        let passage_clamp = adw::Clamp::builder()
            .maximum_size(740)
            .tightening_threshold(580)
            .child(&passage_box)
            .build();
        let passage_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .vexpand(true)
            .child(&passage_clamp)
            .build();

        let passage_revealer = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::SlideUp)
            .transition_duration(200)
            .reveal_child(true)
            .vexpand(true)
            .child(&passage_scroll)
            .build();
        root.append(&passage_revealer);

        let notes_separator = gtk::Separator::new(gtk::Orientation::Horizontal);
        notes_separator.set_visible(false);
        root.append(&notes_separator);

        // Bottom independent scrollable notes region (Vocabulary + Expressions).
        let notes_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(20)
            .margin_top(14)
            .margin_bottom(28)
            .margin_start(20)
            .margin_end(20)
            .build();

        let vocabulary_notes = notes_list();
        let (vocabulary_section, vocabulary_count) = notes_inline_section(
            "重点词汇",
            "仅精选较难、少见或具语境含义的词汇",
            "legend-dot-vocab",
            "count-pill",
            &vocabulary_notes,
        );
        vocabulary_section.set_visible(false);
        notes_box.append(&vocabulary_section);

        let expression_notes = notes_list();
        let (expressions_section, expressions_count) = notes_inline_section(
            "表达与用法",
            "短语动词、习语、固定搭配、句型与技术语境用法",
            "legend-dot-expr",
            "count-pill-expr",
            &expression_notes,
        );
        expressions_section.set_visible(false);
        notes_box.append(&expressions_section);

        let notes_clamp = adw::Clamp::builder()
            .maximum_size(740)
            .tightening_threshold(580)
            .child(&notes_box)
            .build();
        let notes_scroll = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .visible(false)
            .child(&notes_clamp)
            .build();
        root.append(&notes_scroll);

        let view = Self {
            root,
            collapsed_bar_revealer,
            collapsed_preview,
            passage_revealer,
            passage_scroll,
            collapse_button: collapse_button.clone(),
            notes_separator,
            notes_scroll: notes_scroll.clone(),
            is_collapsed,
            has_notes,
            last_toggle_at,
            source_plain,
            highlight_state,
            source_label,
            legend_vocab,
            legend_expr,
            result_stack,
            loading_spinner,
            translation_label,
            vocabulary_section,
            vocabulary_count,
            vocabulary_notes,
            expressions_section,
            expressions_count,
            expression_notes,
            error_card,
        };

        // Wire manual expand/collapse buttons.
        collapsed_bar_btn.connect_clicked({
            let view = view.clone();
            move |_| view.set_collapsed(false)
        });
        collapse_button.connect_clicked({
            let view = view.clone();
            move |_| view.set_collapsed(true)
        });

        // Auto-collapse when the user scrolls down inside the notes list.
        notes_scroll.vadjustment().connect_value_changed({
            let view = view.clone();
            move |adj| {
                if adj.value() > 24.0 && !view.is_collapsed.get() && view.cooldown_elapsed() {
                    view.set_collapsed(true);
                }
            }
        });

        // Smooth wheel/trackpad handling: scrolling down over notes collapses
        // even short lists; scrolling up at the very top of notes re-expands.
        let scroll_controller =
            gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        scroll_controller.connect_scroll({
            let view = view.clone();
            move |_, _, dy| {
                if !view.has_notes.get() || !view.cooldown_elapsed() {
                    return glib::Propagation::Proceed;
                }
                if dy > 0.35 && !view.is_collapsed.get() {
                    view.set_collapsed(true);
                } else if dy < -0.35
                    && view.is_collapsed.get()
                    && view.notes_scroll.vadjustment().value() <= 1.0
                {
                    view.set_collapsed(false);
                }
                glib::Propagation::Proceed
            }
        });
        notes_scroll.add_controller(scroll_controller);

        view
    }

    fn cooldown_elapsed(&self) -> bool {
        self.last_toggle_at
            .get()
            .is_none_or(|t| t.elapsed() >= COLLAPSE_COOLDOWN)
    }

    fn set_collapsed(&self, collapsed: bool) {
        let collapsed = collapsed && self.has_notes.get();
        if self.is_collapsed.get() == collapsed {
            return;
        }
        self.is_collapsed.set(collapsed);
        self.last_toggle_at.set(Some(Instant::now()));
        self.passage_revealer.set_reveal_child(!collapsed);
        self.collapsed_bar_revealer.set_reveal_child(collapsed);
        self.notes_separator
            .set_visible(!collapsed && self.has_notes.get());
    }

    fn reset_expanded(&self) {
        self.is_collapsed.set(false);
        self.last_toggle_at.set(None);
        self.collapsed_bar_revealer.set_reveal_child(false);
        self.passage_revealer.set_reveal_child(true);
    }

    fn set_notes_layout(&self, has_notes: bool) {
        self.has_notes.set(has_notes);
        self.notes_scroll.set_visible(has_notes);
        self.collapse_button.set_visible(has_notes);
        self.notes_separator
            .set_visible(has_notes && !self.is_collapsed.get());
        if has_notes {
            self.passage_revealer.set_vexpand(false);
            self.passage_scroll.set_vexpand(false);
            self.passage_scroll.set_max_content_height(360);
        } else {
            self.reset_expanded();
            self.passage_revealer.set_vexpand(true);
            self.passage_scroll.set_vexpand(true);
            self.passage_scroll.set_max_content_height(-1);
        }
    }

    fn show_loading(&self, source_text: &str) {
        self.reset_expanded();
        self.set_notes_layout(false);
        self.passage_scroll.vadjustment().set_value(0.0);
        self.notes_scroll.vadjustment().set_value(0.0);
        *self.source_plain.borrow_mut() = source_text.to_owned();
        self.highlight_state.borrow_mut().take();
        self.legend_vocab.set_visible(false);
        self.legend_expr.set_visible(false);
        self.source_label.set_text(source_text);
        self.source_label.select_region(0, 0);
        self.vocabulary_section.set_visible(false);
        self.expressions_section.set_visible(false);
        self.result_stack.set_visible_child_name("loading");
        self.loading_spinner.start();
    }

    fn restart_loading(&self) {
        self.reset_expanded();
        self.set_notes_layout(false);
        self.result_stack.set_visible_child_name("loading");
        self.loading_spinner.start();
    }

    fn show_result(
        &self,
        analysis: &PassageAnalysis,
        speech: &Rc<SpeechPlayer>,
        notebook: &NotebookHandle,
        overlay: &adw::ToastOverlay,
        is_dark: bool,
    ) {
        self.loading_spinner.stop();
        self.reset_expanded();
        self.notes_scroll.vadjustment().set_value(0.0);

        let source_text = self.source_plain.borrow().clone();
        self.translation_label.set_text(&analysis.translation);
        self.translation_label.select_region(0, 0);

        let preview = single_line_preview(&analysis.translation);
        self.collapsed_preview.set_text(&preview);

        let state = HighlightState {
            source: source_text.clone(),
            vocabulary: analysis.vocabulary.clone(),
            expressions: analysis.expressions.clone(),
        };
        self.apply_highlights(&state, is_dark);
        self.highlight_state.replace(Some(state));

        render_vocabulary(
            &self.vocabulary_notes,
            &analysis.vocabulary,
            &source_text,
            &analysis.translation,
            speech,
            notebook,
            overlay,
        );
        render_expressions(
            &self.expression_notes,
            &analysis.expressions,
            &source_text,
            &analysis.translation,
            speech,
            notebook,
            overlay,
        );

        let vocab_len = analysis.vocabulary.len();
        self.vocabulary_count.set_text(&vocab_len.to_string());
        self.vocabulary_section.set_visible(vocab_len > 0);

        let expr_len = analysis.expressions.len();
        self.expressions_count.set_text(&expr_len.to_string());
        self.expressions_section.set_visible(expr_len > 0);

        self.result_stack.set_visible_child_name("content");
        self.set_notes_layout(vocab_len > 0 || expr_len > 0);
    }

    fn refresh_theme(&self, is_dark: bool) {
        if let Some(state) = self.highlight_state.borrow().as_ref() {
            self.apply_highlights(state, is_dark);
        }
    }

    fn apply_highlights(&self, state: &HighlightState, is_dark: bool) {
        let highlighted = render_highlighted_passage(
            &state.source,
            &state.vocabulary,
            &state.expressions,
            is_dark,
        );
        self.source_label.set_markup(&highlighted.markup);
        self.source_label.select_region(0, 0);
        self.legend_vocab.set_visible(highlighted.has_vocabulary);
        self.legend_expr.set_visible(highlighted.has_expression);
    }

    fn show_error(&self, failure: &AnalysisFailure) {
        self.loading_spinner.stop();
        self.set_notes_layout(false);
        self.highlight_state.borrow_mut().take();
        self.legend_vocab.set_visible(false);
        self.legend_expr.set_visible(false);
        self.source_label.set_text(&self.source_plain.borrow());
        self.vocabulary_section.set_visible(false);
        self.expressions_section.set_visible(false);
        self.error_card.set_failure(failure);
        self.result_stack.set_visible_child_name("error");
    }
}

#[derive(Clone)]
struct WordView {
    page: gtk::ScrolledWindow,
    raw_selection_caption: gtk::Label,
    save_slot: gtk::Box,
    active_save_button: Rc<RefCell<Option<gtk::Button>>>,
    current_word: Rc<RefCell<String>>,
    headword_label: gtk::Label,
    pronunciation_box: gtk::Box,
    result_stack: gtk::Stack,
    loading_spinner: gtk::Spinner,
    senses_box: gtk::Box,
    senses_copy_text: Rc<RefCell<String>>,
    error_card: ErrorCard,
}

impl WordView {
    fn new(overlay: &adw::ToastOverlay) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 16);

        // Hero card: headword + optional raw selection context + Save + Copy + IPA & speech.
        let hero_card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .build();
        hero_card.add_css_class("card");
        hero_card.add_css_class("card-pad");
        hero_card.add_css_class("source-card");

        let hero_header = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .valign(gtk::Align::Center)
            .build();
        let eyebrow = section_label("所选单词");
        eyebrow.set_hexpand(true);
        hero_header.append(&eyebrow);

        let raw_selection_caption = gtk::Label::new(None);
        raw_selection_caption.add_css_class("caption");
        raw_selection_caption.add_css_class("dim-label");
        raw_selection_caption.set_visible(false);
        hero_header.append(&raw_selection_caption);

        let save_slot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        hero_header.append(&save_slot);

        let headword_label = selectable_label(None);
        headword_label.add_css_class("word-title");

        let copy_word = copy_button("复制单词", "已复制单词", overlay, {
            let headword = headword_label.clone();
            move || headword.text().to_string()
        });
        hero_header.append(&copy_word);
        hero_card.append(&hero_header);
        hero_card.append(&headword_label);

        let pronunciation_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .valign(gtk::Align::Center)
            .margin_top(2)
            .build();
        hero_card.append(&pronunciation_box);
        root.append(&hero_card);

        // Meanings slot below the word card.
        let result_stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(140)
            .vhomogeneous(false)
            .build();

        let (loading_card, loading_spinner) =
            build_loading_card("正在查询单词释义…", "将按词性整理常见中文释义");
        result_stack.add_named(&loading_card, Some("loading"));

        let senses_card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .build();
        senses_card.add_css_class("card");
        senses_card.add_css_class("card-pad");
        senses_card.add_css_class("translation-card");

        let senses_header = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .valign(gtk::Align::Center)
            .build();
        let senses_title = section_label("常见释义");
        senses_title.add_css_class("accent-label");
        senses_title.set_hexpand(true);
        senses_header.append(&senses_title);

        let senses_copy_text = Rc::new(RefCell::new(String::new()));
        let copy_senses = copy_button("复制释义 (Ctrl+C)", "已复制释义", overlay, {
            let text = senses_copy_text.clone();
            move || text.borrow().clone()
        });
        senses_header.append(&copy_senses);
        senses_card.append(&senses_header);

        let senses_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
        senses_card.append(&senses_box);
        result_stack.add_named(&senses_card, Some("content"));

        let error_card = ErrorCard::new();
        result_stack.add_named(&error_card.root, Some("error"));
        result_stack.set_visible_child_name("loading");

        root.append(&result_stack);

        let page = clamped_scroll_page(&root);
        Self {
            page,
            raw_selection_caption,
            save_slot,
            active_save_button: Rc::new(RefCell::new(None)),
            current_word: Rc::new(RefCell::new(String::new())),
            headword_label,
            pronunciation_box,
            result_stack,
            loading_spinner,
            senses_box,
            senses_copy_text,
            error_card,
        }
    }

    fn show_loading(
        &self,
        raw_trimmed: &str,
        word: &str,
        speech: &Rc<SpeechPlayer>,
        overlay: &adw::ToastOverlay,
    ) {
        self.page.vadjustment().set_value(0.0);
        *self.current_word.borrow_mut() = word.to_owned();
        clear_box(&self.save_slot);
        self.active_save_button.borrow_mut().take();
        self.headword_label.set_text(word);
        self.headword_label.select_region(0, 0);
        if raw_trimmed != word {
            self.raw_selection_caption
                .set_text(&format!("原选：{raw_trimmed}"));
            self.raw_selection_caption.set_visible(true);
        } else {
            self.raw_selection_caption.set_visible(false);
        }
        clear_box(&self.pronunciation_box);
        populate_word_pronunciation(&self.pronunciation_box, word, speech, overlay);
        self.senses_copy_text.borrow_mut().clear();
        self.result_stack.set_visible_child_name("loading");
        self.loading_spinner.start();
    }

    fn restart_loading(&self) {
        clear_box(&self.save_slot);
        self.active_save_button.borrow_mut().take();
        self.result_stack.set_visible_child_name("loading");
        self.loading_spinner.start();
    }

    fn show_senses(
        &self,
        senses: &[WordSense],
        notebook: &NotebookHandle,
        overlay: &adw::ToastOverlay,
    ) -> String {
        self.loading_spinner.stop();
        clear_box(&self.senses_box);
        for (idx, sense) in senses.iter().enumerate() {
            if idx > 0 {
                self.senses_box
                    .append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            }
            let row = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(12)
                .build();
            row.add_css_class("sense-row");

            let pos = gtk::Label::new(Some(&sense.part_of_speech));
            pos.add_css_class("pos-pill");
            pos.set_valign(gtk::Align::Start);
            pos.set_halign(gtk::Align::Start);
            row.append(&pos);

            let meaning = selectable_label(Some(&sense.meaning));
            meaning.add_css_class("sense-meaning");
            meaning.set_hexpand(true);
            row.append(&meaning);

            self.senses_box.append(&row);
        }
        let plain = format_word_senses(senses);
        *self.senses_copy_text.borrow_mut() = plain.clone();

        // Populate explicit Save button once meanings have loaded.
        clear_box(&self.save_slot);
        let word = self.current_word.borrow().clone();
        let draft = SaveDraft {
            kind: LearningItemKind::Word,
            canonical: word.clone(),
            surface: word.clone(),
            ipa: us_ipa(&word).map(str::to_owned),
            meaning: plain.clone(),
            note: None,
            source_text: None,
            source_translation: None,
        };
        let save_btn = save_toggle_button(draft, true, notebook, overlay);
        self.save_slot.append(&save_btn);
        self.active_save_button.replace(Some(save_btn));

        self.result_stack.set_visible_child_name("content");
        plain
    }

    fn trigger_save(&self) {
        if let Some(btn) = self.active_save_button.borrow().as_ref()
            && btn.is_sensitive()
        {
            btn.emit_clicked();
        }
    }

    fn show_error(&self, failure: &AnalysisFailure) {
        self.loading_spinner.stop();
        clear_box(&self.save_slot);
        self.active_save_button.borrow_mut().take();
        self.error_card.set_failure(failure);
        self.result_stack.set_visible_child_name("error");
    }
}

pub fn activate_running_resident(mode: StartupMode) -> Result<(), String> {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
        .map_err(|error| format!("cannot connect to session D-Bus: {error}"))?;
    let (method, params) = match mode {
        StartupMode::OpenSettings => (
            "ActivateAction",
            glib::Variant::parse(None, "('open-settings', @av [], @a{sv} {})")
                .map_err(|error| error.to_string())?,
        ),
        StartupMode::PresentWindow | StartupMode::Hidden => (
            "Activate",
            glib::Variant::parse(None, "(@a{sv} {},)").map_err(|error| error.to_string())?,
        ),
    };
    bus.call_sync(
        Some(APP_ID),
        APP_DBUS_PATH,
        "org.freedesktop.Application",
        method,
        Some(&params),
        None,
        gio::DBusCallFlags::NONE,
        2000,
        gio::Cancellable::NONE,
    )
    .map(|_| ())
    .map_err(|error| format!("seltrans is already running ({error})"))
}

pub fn run(
    receiver: async_channel::Receiver<Invocation>,
    repository: Result<Arc<dyn LearningRepository>, String>,
    startup_mode: StartupMode,
) {
    type ActionCallback = Rc<dyn Fn()>;

    let app = adw::Application::builder().application_id(APP_ID).build();
    let receiver = Rc::new(receiver);
    let activate_handler: Rc<RefCell<Option<ActionCallback>>> = Rc::new(RefCell::new(None));
    app.connect_activate(move |app| {
        // Repeated activation must never build another result window; instead,
        // bring the single resident window forward.
        if !app.windows().is_empty() {
            if let Some(cb) = activate_handler.borrow().as_ref() {
                cb();
            }
            return;
        }
        let receiver = receiver.clone();
        register_app_icons();
        load_app_css();

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Seltrans")
            .icon_name(APP_ID)
            .default_width(760)
            .default_height(640)
            .width_request(420)
            .height_request(360)
            .build();
        window.set_hide_on_close(true);

        let overlay = adw::ToastOverlay::new();
        let speech = Rc::new(SpeechPlayer::new());
        speech.preload_voice();
        window.connect_hide(glib::clone!(
            #[strong]
            speech,
            move |_| speech.stop()
        ));
        app.connect_shutdown(glib::clone!(
            #[strong]
            speech,
            move |_| speech.shutdown()
        ));

        let provider_handle = ProviderHandle::load_default();
        let notebook = NotebookHandle::new(repository.clone());
        let style_manager = adw::StyleManager::default();

        let passage_view = PassageView::new(&overlay, &speech);
        let word_view = WordView::new(&overlay);
        let notebook_view = NotebookView::new(
            notebook.clone(),
            speech.clone(),
            overlay.clone(),
            style_manager.clone(),
        );

        // Header bar: mode badge / back button on the left, title in center,
        // Notebook + Settings + main menu on the right.
        let toolbar = adw::ToolbarView::new();
        toolbar.set_top_bar_style(adw::ToolbarStyle::Raised);

        let header = adw::HeaderBar::new();

        let back_button = gtk::Button::new();
        back_button.set_child(Some(
            &adw::ButtonContent::builder()
                .icon_name("go-previous-symbolic")
                .label("返回")
                .build(),
        ));
        back_button.set_tooltip_text(Some("返回上一页 (Esc)"));
        back_button.set_visible(false);
        header.pack_start(&back_button);

        let mode_badge = gtk::Label::new(None);
        mode_badge.add_css_class("mode-badge");
        mode_badge.set_valign(gtk::Align::Center);
        mode_badge.set_visible(false);
        header.pack_start(&mode_badge);

        let window_title = adw::WindowTitle::new("Seltrans", "");
        header.set_title_widget(Some(&window_title));

        let quit = gio::SimpleAction::new("quit", None);
        quit.connect_activate(glib::clone!(
            #[weak]
            app,
            move |_, _| app.quit()
        ));
        app.add_action(&quit);
        app.set_accels_for_action("app.quit", &["<Control>q"]);

        let menu = gio::Menu::new();
        menu.append(Some("设置…"), Some("win.open-settings"));
        menu.append(Some("打开单词本"), Some("win.toggle-notebook"));
        menu.append(Some("隐藏窗口"), Some("window.close"));
        menu.append(Some("关于 Seltrans"), Some("win.about"));
        menu.append(Some("退出 Seltrans"), Some("app.quit"));
        let menu_button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text("主菜单")
            .menu_model(&menu)
            .build();
        header.pack_end(&menu_button);

        let settings_button = gtk::Button::from_icon_name("emblem-system-symbolic");
        settings_button.add_css_class("flat");
        settings_button.add_css_class("notebook-nav-btn");
        settings_button.set_tooltip_text(Some("设置：API 请求与快捷键 (Ctrl+,)"));
        header.pack_end(&settings_button);

        // Notebook navigation button with live saved-item count.
        let nb_btn_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .valign(gtk::Align::Center)
            .build();
        nb_btn_box.append(&gtk::Image::from_icon_name("user-bookmarks-symbolic"));
        let nb_btn_label = gtk::Label::new(Some("单词本"));
        nb_btn_box.append(&nb_btn_label);
        let nb_count_badge = gtk::Label::new(None);
        nb_count_badge.add_css_class("count-pill");
        nb_count_badge.set_visible(false);
        nb_btn_box.append(&nb_count_badge);

        let notebook_button = gtk::Button::new();
        notebook_button.set_child(Some(&nb_btn_box));
        notebook_button.add_css_class("flat");
        notebook_button.add_css_class("notebook-nav-btn");
        notebook_button.set_tooltip_text(Some("打开个人单词本 (Ctrl+B)"));
        header.pack_end(&notebook_button);

        toolbar.add_top_bar(&header);

        // Non-destructive banner for empty/whitespace-only triggers so an
        // accidental shortcut never blanks an active result.
        let banner = adw::Banner::builder()
            .use_markup(false)
            .button_label("知道了")
            .revealed(false)
            .build();
        banner.connect_button_clicked(|banner| banner.set_revealed(false));
        toolbar.add_top_bar(&banner);

        let (empty_page, empty_setup_btn, refresh_empty_status) =
            build_empty_status_page(&provider_handle);
        provider_handle.add_on_change(refresh_empty_status.clone());
        refresh_empty_status();

        // Top-level view stack: guide, passage mode, word mode, notebook, or settings.
        let main_stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(140)
            .vexpand(true)
            .build();
        main_stack.add_named(&empty_page, Some("empty"));
        main_stack.add_named(&passage_view.root, Some("passage"));
        main_stack.add_named(&word_view.page, Some("word"));
        main_stack.add_named(&notebook_view.root, Some("notebook"));
        main_stack.set_visible_child_name("empty");
        main_stack.connect_visible_child_notify(glib::clone!(
            #[strong]
            speech,
            move |_| speech.stop()
        ));

        overlay.set_child(Some(&main_stack));
        toolbar.set_content(Some(&overlay));
        window.set_content(Some(&toolbar));

        // Keep inline passage highlights and notebook context quotes in sync with GNOME theme.
        style_manager.connect_dark_notify({
            let passage_view = passage_view.clone();
            let notebook_view = notebook_view.clone();
            let main_stack = main_stack.clone();
            move |manager| {
                passage_view.refresh_theme(manager.is_dark());
                if main_stack.visible_child_name().as_deref() == Some("notebook") {
                    notebook_view.refresh();
                }
            }
        });

        let update_notebook_badge: Rc<dyn Fn()> = Rc::new({
            let notebook = notebook.clone();
            let nb_count_badge = nb_count_badge.clone();
            move || {
                let count = notebook.count();
                if count > 0 {
                    nb_count_badge.set_text(&count.to_string());
                    nb_count_badge.set_visible(true);
                } else {
                    nb_count_badge.set_visible(false);
                }
            }
        });
        notebook.set_on_change(update_notebook_badge.clone());
        update_notebook_badge();

        // Navigation helpers between Reading pages, Notebook, and Settings.
        let last_reading_view = Rc::new(Cell::new("empty"));
        let sync_header_chrome: Rc<dyn Fn()> = Rc::new({
            let main_stack = main_stack.clone();
            let mode_badge = mode_badge.clone();
            let back_button = back_button.clone();
            let window_title = window_title.clone();
            let notebook_button = notebook_button.clone();
            let settings_button = settings_button.clone();
            move || {
                let current = main_stack
                    .visible_child_name()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "empty".to_owned());
                match current.as_str() {
                    "notebook" => {
                        window_title.set_title("单词本");
                        mode_badge.set_visible(false);
                        back_button.set_visible(true);
                        notebook_button.add_css_class("active-nav");
                        settings_button.remove_css_class("active-nav");
                    }
                    "settings" => {
                        window_title.set_title("设置");
                        mode_badge.set_visible(false);
                        back_button.set_visible(true);
                        notebook_button.remove_css_class("active-nav");
                        settings_button.add_css_class("active-nav");
                    }
                    "word" => {
                        window_title.set_title("Seltrans");
                        mode_badge.set_text("单词");
                        mode_badge.set_visible(true);
                        back_button.set_visible(false);
                        notebook_button.remove_css_class("active-nav");
                        settings_button.remove_css_class("active-nav");
                    }
                    "passage" => {
                        window_title.set_title("Seltrans");
                        mode_badge.set_text("段落");
                        mode_badge.set_visible(true);
                        back_button.set_visible(false);
                        notebook_button.remove_css_class("active-nav");
                        settings_button.remove_css_class("active-nav");
                    }
                    _ => {
                        window_title.set_title("Seltrans");
                        mode_badge.set_visible(false);
                        back_button.set_visible(false);
                        notebook_button.remove_css_class("active-nav");
                        settings_button.remove_css_class("active-nav");
                    }
                }
            }
        });

        let open_notebook: Rc<dyn Fn()> = Rc::new({
            let main_stack = main_stack.clone();
            let notebook_view = notebook_view.clone();
            let sync_header_chrome = sync_header_chrome.clone();
            move || {
                notebook_view.refresh();
                main_stack.set_visible_child_name("notebook");
                sync_header_chrome();
            }
        });

        let return_to_reading: Rc<dyn Fn()> = Rc::new({
            let main_stack = main_stack.clone();
            let last_reading_view = last_reading_view.clone();
            let sync_header_chrome = sync_header_chrome.clone();
            move || {
                main_stack.set_visible_child_name(last_reading_view.get());
                sync_header_chrome();
            }
        });

        let toggle_notebook: Rc<dyn Fn()> = Rc::new({
            let main_stack = main_stack.clone();
            let open_notebook = open_notebook.clone();
            let return_to_reading = return_to_reading.clone();
            move || {
                if main_stack.visible_child_name().as_deref() == Some("notebook") {
                    return_to_reading();
                } else {
                    open_notebook();
                }
            }
        });

        // GTK normally exits when its last window closes. An owned application
        // hold keeps the resident process alive even while hidden.
        let keep_alive = app.hold();

        let (outcome_sender, outcome_receiver) = async_channel::bounded::<AnalysisOutcome>(64);
        let current_sequence = Rc::new(Cell::new(0_u64));
        let is_loading = Rc::new(Cell::new(false));
        let had_failed_analysis = Rc::new(Cell::new(false));
        let last_request = Rc::new(RefCell::new(None::<(u64, SelectionMode, String)>));
        let current_primary_copy = Rc::new(RefCell::new(None::<(&'static str, String)>));

        // Shared retry trigger used by ErrorCards, Ctrl+R, and post-setup auto-retry.
        let trigger_retry: Rc<dyn Fn()> = Rc::new({
            let is_loading = is_loading.clone();
            let had_failed_analysis = had_failed_analysis.clone();
            let last_request = last_request.clone();
            let current_primary_copy = current_primary_copy.clone();
            let banner = banner.clone();
            let passage_view = passage_view.clone();
            let word_view = word_view.clone();
            let provider_handle = provider_handle.clone();
            let outcome_sender = outcome_sender.clone();
            move || {
                if is_loading.get() {
                    return;
                }
                let Some((sequence, mode, text)) = last_request.borrow().clone() else {
                    return;
                };
                is_loading.set(true);
                had_failed_analysis.set(false);
                current_primary_copy.borrow_mut().take();
                banner.set_revealed(false);
                match mode {
                    SelectionMode::Passage => passage_view.restart_loading(),
                    SelectionMode::Word => word_view.restart_loading(),
                }
                spawn_analysis(
                    &provider_handle.provider(),
                    &outcome_sender,
                    sequence,
                    mode,
                    text,
                );
            }
        });

        let on_provider_saved: Rc<dyn Fn()> = Rc::new({
            let return_to_reading = return_to_reading.clone();
            let had_failed_analysis = had_failed_analysis.clone();
            let trigger_retry = trigger_retry.clone();
            move || {
                if had_failed_analysis.get() {
                    return_to_reading();
                    trigger_retry();
                }
            }
        });

        let settings_view = SettingsView::new(
            &window,
            provider_handle.clone(),
            overlay.clone(),
            on_provider_saved,
        );
        main_stack.add_named(&settings_view.root, Some("settings"));

        let open_settings: Rc<dyn Fn()> = Rc::new({
            let main_stack = main_stack.clone();
            let settings_view = settings_view.clone();
            let sync_header_chrome = sync_header_chrome.clone();
            move || {
                settings_view.populate_from_current();
                main_stack.set_visible_child_name("settings");
                sync_header_chrome();
            }
        });

        let open_provider_onboarding: Rc<dyn Fn()> = Rc::new({
            let open_settings = open_settings.clone();
            let settings_view = settings_view.clone();
            move || {
                open_settings();
                settings_view.open_provider_modal();
            }
        });

        let toggle_settings: Rc<dyn Fn()> = Rc::new({
            let main_stack = main_stack.clone();
            let open_settings = open_settings.clone();
            let return_to_reading = return_to_reading.clone();
            let settings_view = settings_view.clone();
            move || {
                if main_stack.visible_child_name().as_deref() == Some("settings") {
                    settings_view.cancel_recording();
                    return_to_reading();
                } else {
                    open_settings();
                }
            }
        });

        let toggle_nb_action = gio::SimpleAction::new("toggle-notebook", None);
        toggle_nb_action.connect_activate({
            let toggle_notebook = toggle_notebook.clone();
            move |_, _| toggle_notebook()
        });
        window.add_action(&toggle_nb_action);

        let open_settings_win_action = gio::SimpleAction::new("open-settings", None);
        open_settings_win_action.connect_activate({
            let open_settings = open_settings.clone();
            move |_, _| open_settings()
        });
        window.add_action(&open_settings_win_action);

        let about_action = gio::SimpleAction::new("about", None);
        about_action.connect_activate({
            let window = window.clone();
            move |_, _| show_about_window(&window)
        });
        window.add_action(&about_action);

        let open_settings_app_action = gio::SimpleAction::new("open-settings", None);
        open_settings_app_action.connect_activate({
            let open_settings = open_settings.clone();
            let window = window.clone();
            move |_, _| {
                open_settings();
                window.present();
            }
        });
        app.add_action(&open_settings_app_action);

        let sync_action_accels: Rc<dyn Fn()> = Rc::new({
            let app = app.clone();
            let provider_handle = provider_handle.clone();
            move || {
                let sc = provider_handle.shortcuts();
                app.set_accels_for_action("win.open-settings", &[&sc.open_settings]);
                app.set_accels_for_action("win.toggle-notebook", &[&sc.toggle_notebook]);
            }
        });
        provider_handle.add_on_change(sync_action_accels.clone());
        sync_action_accels();

        *activate_handler.borrow_mut() = Some(Rc::new({
            let window = window.clone();
            let provider_handle = provider_handle.clone();
            let open_settings = open_settings.clone();
            let main_stack = main_stack.clone();
            move || {
                if !provider_handle.is_ready()
                    && main_stack.visible_child_name().as_deref() == Some("empty")
                {
                    open_settings();
                }
                window.present();
            }
        }));

        notebook_button.connect_clicked({
            let toggle_notebook = toggle_notebook.clone();
            let settings_view = settings_view.clone();
            move |_| {
                settings_view.cancel_recording();
                toggle_notebook();
            }
        });
        settings_button.connect_clicked({
            let toggle_settings = toggle_settings.clone();
            move |_| toggle_settings()
        });
        empty_setup_btn.connect_clicked({
            let provider_handle = provider_handle.clone();
            let open_settings = open_settings.clone();
            let open_provider_onboarding = open_provider_onboarding.clone();
            move |_| {
                if provider_handle.is_ready() {
                    open_settings();
                } else {
                    open_provider_onboarding();
                }
            }
        });
        back_button.connect_clicked({
            let return_to_reading = return_to_reading.clone();
            let settings_view = settings_view.clone();
            move |_| {
                settings_view.cancel_recording();
                return_to_reading();
            }
        });

        passage_view.error_card.retry_button.connect_clicked({
            let trigger_retry = trigger_retry.clone();
            move |_| trigger_retry()
        });
        word_view.error_card.retry_button.connect_clicked({
            let trigger_retry = trigger_retry.clone();
            move |_| trigger_retry()
        });
        passage_view.error_card.settings_button.connect_clicked({
            let open_provider_onboarding = open_provider_onboarding.clone();
            move |_| open_provider_onboarding()
        });
        word_view.error_card.settings_button.connect_clicked({
            let open_provider_onboarding = open_provider_onboarding.clone();
            move |_| open_provider_onboarding()
        });

        // Keyboard controller:
        // - Active shortcut recorder captures next combination first
        // - Esc: return from Notebook/Settings to Reading page, else hide window
        // - Customizable window shortcuts (`[shortcuts]` in config.toml)
        // - Ctrl+F: focus Notebook search entry
        // - Ctrl+C: copy highlighted text or primary result
        let key_controller = gtk::EventControllerKey::new();
        key_controller.set_propagation_phase(gtk::PropagationPhase::Capture);
        let window_for_keys = window.downgrade();
        key_controller.connect_key_pressed({
            let main_stack = main_stack.clone();
            let return_to_reading = return_to_reading.clone();
            let toggle_notebook = toggle_notebook.clone();
            let toggle_settings = toggle_settings.clone();
            let settings_view = settings_view.clone();
            let provider_handle = provider_handle.clone();
            let notebook_view = notebook_view.clone();
            let word_view = word_view.clone();
            let overlay = overlay.clone();
            let current_primary_copy = current_primary_copy.clone();
            let trigger_retry = trigger_retry.clone();
            move |_, key, _, modifiers| {
                let current_page = main_stack.visible_child_name();
                let current_name = current_page.as_deref();
                if current_name == Some("settings")
                    && settings_view.handle_recording_key(key, modifiers)
                {
                    return glib::Propagation::Stop;
                }
                if key == gtk::gdk::Key::Escape {
                    if matches!(current_name, Some("notebook" | "settings")) {
                        settings_view.cancel_recording();
                        return_to_reading();
                    } else if let Some(window) = window_for_keys.upgrade() {
                        window.hide();
                    }
                    return glib::Propagation::Stop;
                }

                let sc = provider_handle.shortcuts();
                if matches_accelerator(key, modifiers, &sc.open_settings) {
                    toggle_settings();
                    return glib::Propagation::Stop;
                }
                if matches_accelerator(key, modifiers, &sc.toggle_notebook) {
                    settings_view.cancel_recording();
                    toggle_notebook();
                    return glib::Propagation::Stop;
                }
                if current_name == Some("word")
                    && matches_accelerator(key, modifiers, &sc.save_word)
                {
                    word_view.trigger_save();
                    return glib::Propagation::Stop;
                }
                if !matches!(current_name, Some("notebook" | "settings"))
                    && matches_accelerator(key, modifiers, &sc.retry_analysis)
                {
                    trigger_retry();
                    return glib::Propagation::Stop;
                }

                let ctrl_only = modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK)
                    && !modifiers.contains(gtk::gdk::ModifierType::ALT_MASK)
                    && !modifiers.contains(gtk::gdk::ModifierType::SHIFT_MASK)
                    && !modifiers.contains(gtk::gdk::ModifierType::SUPER_MASK);
                if !ctrl_only {
                    return glib::Propagation::Proceed;
                }
                match key {
                    gtk::gdk::Key::f | gtk::gdk::Key::F if current_name == Some("notebook") => {
                        notebook_view.focus_search();
                        return glib::Propagation::Stop;
                    }
                    gtk::gdk::Key::c | gtk::gdk::Key::C
                        if !matches!(current_name, Some("notebook" | "settings")) =>
                    {
                        let Some(window) = window_for_keys.upgrade() else {
                            return glib::Propagation::Proceed;
                        };
                        if has_active_label_selection(&window) {
                            return glib::Propagation::Proceed;
                        }
                        if let Some((toast_title, text)) = current_primary_copy.borrow().as_ref() {
                            window.clipboard().set_text(text);
                            show_toast(&overlay, toast_title);
                            return glib::Propagation::Stop;
                        }
                    }
                    _ => {}
                }
                glib::Propagation::Proceed
            }
        });
        window.add_controller(key_controller);

        // Trigger arrivals wake the main loop only when a selection is
        // actually delivered. A burst is coalesced to its newest invocation,
        // which becomes the current sequence every later completion is
        // compared against.
        glib::spawn_future_local({
            let window = window.clone();
            let main_stack = main_stack.clone();
            let last_reading_view = last_reading_view.clone();
            let sync_header_chrome = sync_header_chrome.clone();
            let banner = banner.clone();
            let passage_view = passage_view.clone();
            let word_view = word_view.clone();
            let speech = speech.clone();
            let overlay = overlay.clone();
            let current_sequence = current_sequence.clone();
            let is_loading = is_loading.clone();
            let had_failed_analysis = had_failed_analysis.clone();
            let last_request = last_request.clone();
            let current_primary_copy = current_primary_copy.clone();
            let provider_handle = provider_handle.clone();
            let outcome_sender = outcome_sender.clone();
            async move {
                let _keep_alive = keep_alive;
                let mut displayed_sequence = 0_u64;
                while let Ok(arrival) = receiver.recv().await {
                    if arrival.sequence <= displayed_sequence {
                        continue;
                    }
                    let mut latest = arrival;
                    while let Ok(next) = receiver.try_recv() {
                        if next.sequence > latest.sequence {
                            latest = next;
                        }
                    }
                    displayed_sequence = latest.sequence;
                    current_sequence.set(latest.sequence);
                    let Ok(mode) = classify_selection(&latest.text) else {
                        banner.set_title("请先选中英文，再按 Alt+Q");
                        banner.set_revealed(true);
                        continue;
                    };

                    speech.stop();
                    banner.set_revealed(false);
                    is_loading.set(true);
                    had_failed_analysis.set(false);
                    current_primary_copy.borrow_mut().take();

                    let trimmed = latest.text.trim();
                    let query = match mode {
                        SelectionMode::Word => {
                            let word = trim_selection_punctuation(trimmed).to_owned();
                            word_view.show_loading(trimmed, &word, &speech, &overlay);
                            last_reading_view.set("word");
                            main_stack.set_visible_child_name("word");
                            word
                        }
                        SelectionMode::Passage => {
                            passage_view.show_loading(trimmed);
                            last_reading_view.set("passage");
                            main_stack.set_visible_child_name("passage");
                            speech.prepare_passage(trimmed);
                            latest.text
                        }
                    };
                    sync_header_chrome();

                    window.present();
                    clear_initial_focus(&window);

                    last_request.replace(Some((latest.sequence, mode, query.clone())));
                    spawn_analysis(
                        &provider_handle.provider(),
                        &outcome_sender,
                        latest.sequence,
                        mode,
                        query,
                    );
                }
            }
        });

        // Analyses complete out of band and may finish after a newer
        // trigger; only the outcome matching the current sequence is shown.
        glib::spawn_future_local({
            let main_stack = main_stack.clone();
            let banner = banner.clone();
            let passage_view = passage_view.clone();
            let word_view = word_view.clone();
            let speech = speech.clone();
            let notebook = notebook.clone();
            let overlay = overlay.clone();
            let style_manager = style_manager.clone();
            let current_sequence = current_sequence.clone();
            let is_loading = is_loading.clone();
            let had_failed_analysis = had_failed_analysis.clone();
            let last_request = last_request.clone();
            let current_primary_copy = current_primary_copy.clone();
            async move {
                while let Ok(outcome) = outcome_receiver.recv().await {
                    if outcome.sequence != current_sequence.get() {
                        continue;
                    }
                    is_loading.set(false);
                    match outcome.result {
                        Ok(ReadingResult::Word(senses)) => {
                            had_failed_analysis.set(false);
                            banner.set_revealed(false);
                            let plain = word_view.show_senses(&senses, &notebook, &overlay);
                            current_primary_copy.replace(Some(("已复制释义", plain)));
                        }
                        Ok(ReadingResult::Passage(analysis)) => {
                            had_failed_analysis.set(false);
                            banner.set_revealed(false);
                            passage_view.show_result(
                                &analysis,
                                &speech,
                                &notebook,
                                &overlay,
                                style_manager.is_dark(),
                            );
                            current_primary_copy
                                .replace(Some(("已复制译文", analysis.translation)));
                        }
                        Err(failure) => {
                            had_failed_analysis.set(true);
                            current_primary_copy.borrow_mut().take();
                            let mode = last_request
                                .borrow()
                                .as_ref()
                                .map(|(_, mode, _)| *mode)
                                .unwrap_or(SelectionMode::Passage);
                            match mode {
                                SelectionMode::Word => word_view.show_error(&failure),
                                SelectionMode::Passage => passage_view.show_error(&failure),
                            }
                        }
                    }
                    // Repopulated wrapped labels can leave stale pixels in
                    // the GL renderer's texture cache on reused windows;
                    // force a full repaint of the result surface.
                    main_stack.queue_draw();
                }
            }
        });

        // Default resident startup (`seltrans` / login autostart) keeps the
        // window hidden until the first explicit selection trigger. Explicit
        // launcher (`--open`) or `settings` presents the window immediately.
        match startup_mode {
            StartupMode::Hidden => {}
            StartupMode::PresentWindow => {
                if !provider_handle.is_ready() {
                    open_settings();
                }
                window.present();
            }
            StartupMode::OpenSettings => {
                open_settings();
                window.present();
            }
        }
    });
    // main() has already parsed the CLI. GApplication treats a trailing
    // "run" argument as a file to open.
    app.run_with_args::<&str>(&[]);
}

/// Prevents GTK4 from auto-selecting all text in the first selectable label
/// when the window appears, which also protects the Wayland primary selection.
fn clear_initial_focus(window: &adw::ApplicationWindow) {
    GtkWindowExt::set_focus(window, gtk::Widget::NONE);
    let weak = window.downgrade();
    glib::idle_add_local_once(move || {
        if let Some(window) = weak.upgrade() {
            GtkWindowExt::set_focus(&window, gtk::Widget::NONE);
        }
    });
}

fn has_active_label_selection(window: &adw::ApplicationWindow) -> bool {
    GtkWindowExt::focus(window)
        .and_downcast::<gtk::Label>()
        .and_then(|label| label.selection_bounds())
        .is_some()
}

/// The network call happens on its own worker thread; the GTK thread only
/// ever receives the outcome tagged with the sequence it belongs to.
fn spawn_analysis(
    provider: &Result<Arc<dyn TranslationProvider>, String>,
    sender: &async_channel::Sender<AnalysisOutcome>,
    sequence: u64,
    mode: SelectionMode,
    text: String,
) {
    let provider = provider.clone();
    let sender = sender.clone();
    std::thread::spawn(move || {
        let result = match provider {
            Ok(provider) => match mode {
                SelectionMode::Word => provider.define_word(&text).map(ReadingResult::Word),
                SelectionMode::Passage => {
                    provider.analyze_passage(&text).map(ReadingResult::Passage)
                }
            }
            .map_err(AnalysisFailure::Provider),
            Err(reason) => Err(AnalysisFailure::NotConfigured(reason)),
        };
        let _ = sender.send_blocking(AnalysisOutcome { sequence, result });
    });
}

fn register_app_icons() {
    if let Some(display) = gtk::gdk::Display::default() {
        let icon_theme = gtk::IconTheme::for_display(&display);
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(exe) = std::env::current_exe()
            && let Some(exe_dir) = exe.parent()
        {
            candidates.push(exe_dir.join("../share/icons"));
            candidates.push(exe_dir.join("../../packaging/icons"));
            candidates.push(exe_dir.join("../../../packaging/icons"));
        }
        candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/icons"));

        let mut registered: Vec<PathBuf> = Vec::new();
        for dir in candidates {
            if dir.join("hicolor").is_dir() {
                let canonical = dir.canonicalize().unwrap_or(dir);
                if !registered.contains(&canonical) {
                    icon_theme.add_search_path(&canonical);
                    registered.push(canonical);
                }
            }
        }
    }
    gtk::Window::set_default_icon_name(APP_ID);
}

fn show_about_window(parent: &adw::ApplicationWindow) {
    let about = adw::AboutWindow::builder()
        .transient_for(parent)
        .modal(true)
        .application_name("Seltrans")
        .application_icon(APP_ID)
        .developer_name("Seltrans Contributors")
        .version(env!("CARGO_PKG_VERSION"))
        .website("https://github.com/yushun1990/seltrans")
        .issue_url("https://github.com/yushun1990/seltrans/issues")
        .license_type(gtk::License::MitX11)
        .comments("面向 Linux 桌面的上下文感知英文阅读与学习助手")
        .build();
    about.present();
}

fn load_app_css() {
    let provider = gtk::CssProvider::new();
    // load_from_string needs the v4_12 gtk feature; without it the
    // equivalent data loader is not yet deprecated.
    provider.load_from_data(APP_CSS);
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

fn build_empty_status_page(
    provider_handle: &ProviderHandle,
) -> (adw::StatusPage, gtk::Button, Rc<dyn Fn()>) {
    let empty = adw::StatusPage::builder()
        .title("等待选取英文")
        .description("在阅读的应用中选中英文单词或段落，按 Alt+Q 即可分析。")
        .build();
    let has_theme_icon = gtk::gdk::Display::default()
        .is_some_and(|display| gtk::IconTheme::for_display(&display).has_icon(APP_ID));
    if has_theme_icon {
        empty.set_icon_name(Some(APP_ID));
    } else if let Some(texture) = seltrans_logo_texture(256) {
        empty.set_paintable(Some(&texture));
    } else {
        empty.set_icon_name(Some("accessories-dictionary-symbolic"));
    }

    let outer = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .build();

    // Live AI service onboarding / status card at the top of the welcome page.
    let setup_card = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(12)
        .valign(gtk::Align::Center)
        .build();
    setup_card.add_css_class("card");
    setup_card.add_css_class("guide-card");

    let setup_icon = gtk::Image::from_icon_name("emblem-system-symbolic");
    setup_card.append(&setup_icon);

    let setup_text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    setup_text.set_hexpand(true);
    let setup_title = gtk::Label::new(None);
    setup_title.set_xalign(0.0);
    setup_title.add_css_class("heading");
    setup_text.append(&setup_title);

    let setup_subtitle = gtk::Label::new(None);
    setup_subtitle.set_xalign(0.0);
    setup_subtitle.set_wrap(true);
    setup_subtitle.add_css_class("caption");
    setup_subtitle.add_css_class("dim-label");
    setup_text.append(&setup_subtitle);
    setup_card.append(&setup_text);

    let setup_button = gtk::Button::with_label("配置 AI 服务");
    setup_button.set_valign(gtk::Align::Center);
    setup_card.append(&setup_button);

    outer.append(&setup_card);

    let guide = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .build();
    guide.add_css_class("card");
    guide.add_css_class("guide-card");

    for (icon, title, desc) in [
        (
            "accessories-dictionary-symbolic",
            "单词模式",
            "离线英式 DJ 与美式音标、美音朗读、按词性分组释义，并可一键收藏",
        ),
        (
            "text-x-generic-symbolic",
            "段落模式",
            "原文自动标注关键词与表达，滚动下方列表时自动收起原文与译文",
        ),
        (
            "user-bookmarks-symbolic",
            "个人单词本",
            "本地保存单词、习语、搭配与句型，并保留原句阅读语境",
        ),
    ] {
        let row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(12)
            .valign(gtk::Align::Start)
            .build();
        let img = gtk::Image::from_icon_name(icon);
        img.add_css_class("dim-label");
        img.set_margin_top(2);
        row.append(&img);

        let text_col = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let heading = gtk::Label::new(Some(title));
        heading.set_xalign(0.0);
        heading.add_css_class("heading");
        text_col.append(&heading);

        let body = gtk::Label::new(Some(desc));
        body.set_xalign(0.0);
        body.set_wrap(true);
        body.add_css_class("caption");
        body.add_css_class("dim-label");
        text_col.append(&body);

        row.append(&text_col);
        guide.append(&row);
    }

    guide.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    let shortcuts = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(10)
        .halign(gtk::Align::Center)
        .build();
    for (keys, action) in [
        ("Alt+Q", "触发分析"),
        ("Ctrl+B", "单词本"),
        ("Ctrl+,", "服务设置"),
        ("Esc", "返回/隐藏"),
    ] {
        let pair = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(5)
            .valign(gtk::Align::Center)
            .build();
        let cap = gtk::Label::new(Some(keys));
        cap.add_css_class("keycap");
        pair.append(&cap);
        let label = gtk::Label::new(Some(action));
        label.add_css_class("caption");
        label.add_css_class("dim-label");
        pair.append(&label);
        shortcuts.append(&pair);
    }
    guide.append(&shortcuts);
    outer.append(&guide);

    let clamp = adw::Clamp::builder()
        .maximum_size(480)
        .child(&outer)
        .build();
    empty.set_child(Some(&clamp));

    let refresh_status: Rc<dyn Fn()> = Rc::new({
        let provider_handle = provider_handle.clone();
        let setup_icon = setup_icon.clone();
        let setup_title = setup_title.clone();
        let setup_subtitle = setup_subtitle.clone();
        let setup_button = setup_button.clone();
        let setup_card = setup_card.clone();
        move || {
            if provider_handle.is_ready() {
                setup_card.remove_css_class("translation-card");
                setup_icon.set_icon_name(Some("emblem-ok-symbolic"));
                setup_icon.remove_css_class("warning");
                setup_icon.add_css_class("success");
                setup_title.set_text("AI 翻译服务已就绪");
                let summary = provider_handle
                    .summary_line()
                    .unwrap_or_else(|| "已配置".to_owned());
                setup_subtitle.set_text(&summary);
                setup_button.set_label("修改设置");
                setup_button.remove_css_class("suggested-action");
                setup_button.add_css_class("flat");
            } else {
                setup_card.add_css_class("translation-card");
                setup_icon.set_icon_name(Some("dialog-warning-symbolic"));
                setup_icon.remove_css_class("success");
                setup_icon.add_css_class("warning");
                setup_title.set_text("首次使用：配置 AI 服务与密钥");
                setup_subtitle.set_text(
                    "选择服务预设并粘贴 API Key，自动创建 ~/.config/seltrans/config.toml",
                );
                setup_button.set_label("立即配置");
                setup_button.remove_css_class("flat");
                setup_button.add_css_class("suggested-action");
            }
        }
    });

    (empty, setup_button, refresh_status)
}

/// Edge-to-edge scrolling with the clamped reading column inside so scrollbars
/// sit at the window edge and card shadows are never clipped by the viewport.
pub fn clamped_scroll_page(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let inner = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .margin_top(18)
        .margin_bottom(28)
        .margin_start(20)
        .margin_end(20)
        .build();
    inner.append(child);

    let clamp = adw::Clamp::builder()
        .maximum_size(740)
        .tightening_threshold(580)
        .child(&inner)
        .build();

    gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&clamp)
        .build()
}

fn legend_item(dot_class: &str, text: &str) -> gtk::Box {
    let item = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(5)
        .valign(gtk::Align::Center)
        .visible(false)
        .build();
    let dot = gtk::Box::builder().valign(gtk::Align::Center).build();
    dot.add_css_class("legend-dot");
    dot.add_css_class(dot_class);
    item.append(&dot);

    let label = gtk::Label::new(Some(text));
    label.add_css_class("legend-text");
    item.append(&label);
    item
}

fn build_reading_card(
    heading: &str,
    copy_tooltip: &'static str,
    toast_title: &'static str,
    card_classes: &[&str],
    accent_heading: bool,
    overlay: &adw::ToastOverlay,
) -> (gtk::Box, gtk::Box, gtk::Label) {
    let card = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
        .build();
    for class in card_classes {
        card.add_css_class(class);
    }

    let header = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(6)
        .valign(gtk::Align::Center)
        .build();
    let title = section_label(heading);
    if accent_heading {
        title.add_css_class("accent-label");
    }
    title.set_hexpand(true);
    header.append(&title);

    let text = selectable_label(None);
    let copy = copy_button(copy_tooltip, toast_title, overlay, {
        let text = text.clone();
        move || text.text().to_string()
    });
    header.append(&copy);

    card.append(&header);
    card.append(&text);
    (card, header, text)
}

fn build_loading_card(title: &str, subtitle: &str) -> (gtk::Box, gtk::Spinner) {
    let card = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(14)
        .valign(gtk::Align::Center)
        .build();
    card.add_css_class("card");
    card.add_css_class("loading-card");

    let spinner = gtk::Spinner::builder()
        .width_request(20)
        .height_request(20)
        .valign(gtk::Align::Center)
        .build();
    card.append(&spinner);

    let text_col = gtk::Box::new(gtk::Orientation::Vertical, 3);
    let heading = gtk::Label::new(Some(title));
    heading.set_xalign(0.0);
    heading.add_css_class("heading");
    text_col.append(&heading);

    let sub = gtk::Label::new(Some(subtitle));
    sub.set_xalign(0.0);
    sub.set_wrap(true);
    sub.add_css_class("caption");
    sub.add_css_class("dim-label");
    text_col.append(&sub);

    card.append(&text_col);
    (card, spinner)
}

fn copy_button<F>(
    tooltip: &'static str,
    toast_title: &'static str,
    overlay: &adw::ToastOverlay,
    get_text: F,
) -> gtk::Button
where
    F: Fn() -> String + 'static,
{
    let content = adw::ButtonContent::builder()
        .icon_name("edit-copy-symbolic")
        .label("复制")
        .build();
    let button = gtk::Button::new();
    button.set_child(Some(&content));
    button.add_css_class("flat");
    button.add_css_class("copy-btn");
    button.set_tooltip_text(Some(tooltip));

    let reset_generation = Rc::new(Cell::new(0_u64));
    button.connect_clicked(glib::clone!(
        #[weak]
        overlay,
        #[weak]
        content,
        move |button| {
            let text = get_text();
            if text.is_empty() {
                return;
            }
            button.clipboard().set_text(&text);
            show_toast(&overlay, toast_title);

            let generation = reset_generation.get().wrapping_add(1);
            reset_generation.set(generation);
            content.set_icon_name("object-select-symbolic");
            content.set_label("已复制");

            let reset_generation = reset_generation.clone();
            let content_weak = content.downgrade();
            glib::timeout_add_local_once(Duration::from_millis(1200), move || {
                if reset_generation.get() == generation
                    && let Some(content) = content_weak.upgrade()
                {
                    content.set_icon_name("edit-copy-symbolic");
                    content.set_label("复制");
                }
            });
        }
    ));
    button
}

pub fn show_toast(overlay: &adw::ToastOverlay, title: &str) {
    let toast = adw::Toast::builder().title(title).timeout(1).build();
    overlay.add_toast(toast);
}

fn notes_inline_section(
    heading: &str,
    subtitle: &str,
    dot_class: &str,
    count_class: &str,
    list: &gtk::ListBox,
) -> (gtk::Box, gtk::Label) {
    let container = gtk::Box::new(gtk::Orientation::Vertical, 10);

    let header = gtk::Box::new(gtk::Orientation::Vertical, 3);
    let title_row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .valign(gtk::Align::Center)
        .build();

    let dot = gtk::Box::builder().valign(gtk::Align::Center).build();
    dot.add_css_class("legend-dot");
    dot.add_css_class(dot_class);
    title_row.append(&dot);

    let title = gtk::Label::new(Some(heading));
    title.set_xalign(0.0);
    title.add_css_class("heading");
    title_row.append(&title);

    let count = gtk::Label::new(Some("0"));
    count.add_css_class(count_class);
    title_row.append(&count);
    header.append(&title_row);

    let sub = gtk::Label::new(Some(subtitle));
    sub.set_xalign(0.0);
    sub.set_wrap(true);
    sub.add_css_class("caption");
    sub.add_css_class("dim-label");
    header.append(&sub);

    container.append(&header);
    container.append(list);
    (container, count)
}

fn section_label(text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.add_css_class("section-label");
    label
}

pub fn notes_list() -> gtk::ListBox {
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk::SelectionMode::None);
    list.set_valign(gtk::Align::Start);
    list.set_hexpand(true);
    list
}

fn clear_box(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

/// The result window is reused across invocations, so each section is
/// rebuilt from scratch before new notes are appended.
pub fn clear_notes(list: &gtk::ListBox) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
}

pub fn note_row(content: &impl IsA<gtk::Widget>) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    // Reading notes are content, not a choosable list: no hover/selection
    // styling on rows.
    row.set_activatable(false);
    row.set_selectable(false);
    row.set_child(Some(content));
    row
}

pub fn note_row_box() -> gtk::Box {
    let row = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .build();
    row.add_css_class("row-pad");
    row
}

/// A rounded semantically tinted tag naming what kind of expression this is.
fn kind_pill(kind: &ExpressionKind) -> gtk::Label {
    let (text, extra_class) = match kind {
        ExpressionKind::PhrasalVerb => ("短语动词", None),
        ExpressionKind::Idiom => ("习语", Some("pill-warm")),
        ExpressionKind::Slang => ("俚语", Some("pill-warm")),
        ExpressionKind::Collocation => ("搭配", None),
        ExpressionKind::FixedExpression => ("固定表达", None),
        ExpressionKind::ContextualMeaning => ("语境义", Some("pill-tech")),
        ExpressionKind::SentencePattern => ("句型", Some("pill-tech")),
        ExpressionKind::TechnicalUsage => ("技术用法", Some("pill-tech")),
    };
    let pill = gtk::Label::new(Some(text));
    pill.add_css_class("pill");
    if let Some(class) = extra_class {
        pill.add_css_class(class);
    }
    pill.set_valign(gtk::Align::Center);
    pill.set_halign(gtk::Align::End);
    pill
}

fn dj_reading(word: &str, lemma: Option<&str>) -> Option<(&'static str, &'static str)> {
    dj_ipa(word)
        .map(|ipa| ("英 DJ", ipa))
        .or_else(|| lemma.and_then(dj_ipa).map(|ipa| ("英 DJ · 原形", ipa)))
}

pub fn ipa_inline(word: &str, lemma: Option<&str>, saved_us: Option<&str>) -> Option<gtk::Box> {
    let us = us_ipa(word).or(saved_us);
    let dj = dj_reading(word, lemma);
    if us.is_none() && dj.is_none() {
        return None;
    }
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    if let Some((badge, ipa)) = dj {
        row.append(&ipa_entry(badge, ipa, "英式 DJ 音标 · Britfone"));
    }
    if let Some(ipa) = us {
        row.append(&ipa_entry(
            "美",
            ipa,
            "美式英语词典音标 · ipa-dict / CMUdict",
        ));
    }
    Some(row)
}

fn ipa_entry(accent: &str, ipa: &str, tooltip: &str) -> gtk::Box {
    let row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(6)
        .valign(gtk::Align::Center)
        .build();
    let badge = gtk::Label::new(Some(accent));
    badge.add_css_class("ipa-badge");
    badge.set_valign(gtk::Align::Center);
    row.append(&badge);

    let label = selectable_label(Some(ipa));
    // Wrap between variants without breaking a transcription at a stress mark.
    label.set_wrap_mode(gtk::pango::WrapMode::Word);
    let attrs = gtk::pango::AttrList::new();
    let mut start = 0;
    for variant in ipa.split_inclusive(' ') {
        let mut span = gtk::pango::AttrInt::new_allow_breaks(false);
        span.set_start_index(start);
        span.set_end_index(start + variant.trim_end().len() as u32);
        attrs.insert(span);
        start += variant.len() as u32;
    }
    label.set_attributes(Some(&attrs));
    label.set_valign(gtk::Align::Center);
    label.add_css_class("ipa-text");
    label.set_tooltip_text(Some(tooltip));
    row.append(&label);
    row
}

fn source_speech_text(source: &gtk::Label) -> String {
    // Label text excludes highlight markup. GTK selection indices count characters.
    let text = source.text();
    if let Some((start, end)) = source.selection_bounds() {
        return text
            .chars()
            .skip(start as usize)
            .take((end - start) as usize)
            .collect();
    }
    text.to_string()
}

pub fn source_speech_button(
    source: &gtk::Label,
    speech: &Rc<SpeechPlayer>,
    overlay: &adw::ToastOverlay,
) -> gtk::ToggleButton {
    let hint = speech.passage_hint();
    let content = adw::ButtonContent::builder()
        .label("朗读")
        .icon_name("audio-volume-high-symbolic")
        .build();
    let read = gtk::ToggleButton::new();
    read.set_child(Some(&content));
    read.add_css_class("flat");
    read.add_css_class("speech-btn");
    read.set_focus_on_click(false);
    read.set_valign(gtk::Align::Center);
    read.set_sensitive(speech.passage_available());
    read.set_tooltip_text(Some(hint));

    // A range selection or notebook quote may differ from the Alt+Q text.
    let hover = gtk::EventControllerMotion::new();
    hover.connect_enter(glib::clone!(
        #[weak]
        source,
        #[strong]
        speech,
        move |_, _, _| speech.prepare_passage(&source_speech_text(&source))
    ));
    read.add_controller(hover);

    let active = Rc::new(Cell::new(None));
    read.connect_toggled(glib::clone!(
        #[weak]
        source,
        #[weak]
        overlay,
        #[weak]
        content,
        #[strong]
        speech,
        move |button| {
            if !button.is_active() {
                if active.take().is_some_and(|id| speech.is_current(id)) {
                    speech.stop();
                }
                button.remove_css_class("playing");
                button.set_tooltip_text(Some(hint));
                content.set_label("朗读");
                content.set_icon_name("audio-volume-high-symbolic");
                return;
            }
            let text = source_speech_text(&source);
            let generation = speech.begin();
            active.set(Some(generation));
            button.add_css_class("playing");
            button.set_tooltip_text(Some("停止朗读"));
            content.set_label("停止");
            content.set_icon_name("media-playback-stop-symbolic");
            let button = button.clone();
            let speech = speech.clone();
            let active = active.clone();
            glib::spawn_future_local(async move {
                let result = speech.play_passage(&text, generation).await;
                if active.get() != Some(generation) {
                    return;
                }
                if speech.is_current(generation)
                    && let Err(error) = result
                {
                    show_toast(&overlay, &format!("朗读失败：{error}"));
                }
                active.set(None);
                button.set_active(false);
            });
        }
    ));
    read
}

fn speech_button(
    word: &str,
    speech: &Rc<SpeechPlayer>,
    overlay: &adw::ToastOverlay,
) -> gtk::Button {
    let content = adw::ButtonContent::builder()
        .label("美音朗读")
        .icon_name("audio-volume-high-symbolic")
        .build();
    let play = gtk::Button::new();
    play.set_child(Some(&content));
    play.add_css_class("flat");
    play.add_css_class("speech-btn");
    play.set_valign(gtk::Align::Center);
    play.set_sensitive(speech.available());
    play.set_tooltip_text(Some(&speech.tooltip_for(word)));

    let speech = speech.clone();
    let word = word.to_owned();
    play.connect_clicked(glib::clone!(
        #[weak]
        overlay,
        #[weak]
        content,
        move |button| {
            let word = word.clone();
            let speech = speech.clone();
            let button = button.clone();
            let overlay = overlay.clone();
            let content = content.clone();
            button.set_sensitive(false);
            button.add_css_class("playing");
            content.set_label("朗读中");
            let generation = speech.begin();
            glib::spawn_future_local(async move {
                if let Err(error) = speech.play(&word, generation).await {
                    overlay.add_toast(adw::Toast::new(&format!("朗读失败：{error}")));
                }
                button.remove_css_class("playing");
                content.set_label("美音朗读");
                button.set_sensitive(true);
            });
        }
    ));
    play
}

pub fn speech_icon_button(
    phrase: &str,
    speech: &Rc<SpeechPlayer>,
    overlay: &adw::ToastOverlay,
) -> gtk::Button {
    let play = gtk::Button::from_icon_name("audio-volume-high-symbolic");
    play.add_css_class("flat");
    play.add_css_class("speech-icon-btn");
    play.set_valign(gtk::Align::Center);
    play.set_sensitive(speech.available());
    play.set_tooltip_text(Some(&speech.tooltip_for(phrase)));

    let speech = speech.clone();
    let phrase = phrase.to_owned();
    play.connect_clicked(glib::clone!(
        #[weak]
        overlay,
        move |button| {
            let phrase = phrase.clone();
            let speech = speech.clone();
            let button = button.clone();
            let overlay = overlay.clone();
            button.set_sensitive(false);
            button.add_css_class("playing");
            let generation = speech.begin();
            glib::spawn_future_local(async move {
                if let Err(error) = speech.play(&phrase, generation).await {
                    overlay.add_toast(adw::Toast::new(&format!("朗读失败：{error}")));
                }
                button.remove_css_class("playing");
                button.set_sensitive(true);
            });
        }
    ));
    play
}

fn populate_word_pronunciation(
    container: &gtk::Box,
    word: &str,
    speech: &Rc<SpeechPlayer>,
    overlay: &adw::ToastOverlay,
) {
    if let Some(ipa_row) = ipa_inline(word, None, None) {
        ipa_row.set_hexpand(true);
        container.append(&ipa_row);
    } else {
        let missing = gtk::Label::new(Some("暂无词典音标"));
        missing.set_xalign(0.0);
        missing.set_hexpand(true);
        missing.set_valign(gtk::Align::Center);
        missing.add_css_class("caption");
        missing.add_css_class("dim-label");
        container.append(&missing);
    }
    container.append(&speech_button(word, speech, overlay));
}

fn render_vocabulary(
    list: &gtk::ListBox,
    notes: &[VocabularyNote],
    source_text: &str,
    source_translation: &str,
    speech: &Rc<SpeechPlayer>,
    notebook: &NotebookHandle,
    overlay: &adw::ToastOverlay,
) {
    clear_notes(list);
    for note in notes {
        let row_content = note_row_box();

        let top = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .valign(gtk::Align::Center)
            .build();

        let term_group = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();

        let surface = selectable_label(Some(&note.surface));
        surface.add_css_class("note-term");
        surface.set_valign(gtk::Align::Center);
        term_group.append(&surface);

        if let Some(lemma) = note.lemma.as_deref().filter(|lemma| !lemma.is_empty())
            && lemma != note.surface
        {
            let lemma_label = selectable_label(Some(&format!("原形 {lemma}")));
            lemma_label.add_css_class("lemma-tag");
            lemma_label.set_valign(gtk::Align::Center);
            term_group.append(&lemma_label);
        }

        top.append(&term_group);

        let canonical = note
            .lemma
            .as_deref()
            .filter(|l| !l.is_empty())
            .unwrap_or(&note.surface)
            .to_owned();
        let ipa = us_ipa(&note.surface).or_else(|| us_ipa(&canonical));
        let draft = SaveDraft {
            kind: LearningItemKind::Word,
            canonical,
            surface: note.surface.clone(),
            ipa: ipa.map(str::to_owned),
            meaning: note.contextual_meaning.clone(),
            note: note.reason.clone(),
            source_text: Some(source_text.to_owned()),
            source_translation: Some(source_translation.to_owned()),
        };

        let actions = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .valign(gtk::Align::Center)
            .build();
        actions.append(&speech_button(&note.surface, speech, overlay));
        actions.append(&save_toggle_button(draft, false, notebook, overlay));
        top.append(&actions);
        row_content.append(&top);

        if let Some(row) = ipa_inline(&note.surface, note.lemma.as_deref(), None) {
            row_content.append(&row);
        }

        let meaning = selectable_label(Some(&note.contextual_meaning));
        meaning.add_css_class("note-meaning");
        row_content.append(&meaning);

        if let Some(reason) = note.reason.as_deref().filter(|reason| !reason.is_empty()) {
            let reason_label = selectable_label(Some(reason));
            reason_label.add_css_class("caption");
            reason_label.add_css_class("dim-label");
            row_content.append(&reason_label);
        }
        list.append(&note_row(&row_content));
    }
}

fn render_expressions(
    list: &gtk::ListBox,
    notes: &[ExpressionNote],
    source_text: &str,
    source_translation: &str,
    speech: &Rc<SpeechPlayer>,
    notebook: &NotebookHandle,
    overlay: &adw::ToastOverlay,
) {
    clear_notes(list);
    for note in notes {
        let row_content = note_row_box();

        let top = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .valign(gtk::Align::Start)
            .build();

        let surface = selectable_label(Some(&note.surface));
        surface.add_css_class("note-term");
        surface.set_hexpand(true);
        top.append(&surface);

        let draft = SaveDraft {
            kind: LearningItemKind::from(note.kind),
            canonical: note.surface.clone(),
            surface: note.surface.clone(),
            ipa: None,
            meaning: note.meaning.clone(),
            note: note.explanation.clone(),
            source_text: Some(source_text.to_owned()),
            source_translation: Some(source_translation.to_owned()),
        };

        let trailing = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .valign(gtk::Align::Center)
            .build();
        trailing.append(&kind_pill(&note.kind));
        if note.kind != ExpressionKind::SentencePattern {
            trailing.append(&speech_icon_button(&note.surface, speech, overlay));
        }
        trailing.append(&save_toggle_button(draft, false, notebook, overlay));
        top.append(&trailing);
        row_content.append(&top);

        let meaning = selectable_label(Some(&note.meaning));
        meaning.add_css_class("note-meaning");
        row_content.append(&meaning);

        if let Some(explanation) = note
            .explanation
            .as_deref()
            .filter(|explanation| !explanation.is_empty())
        {
            let explanation_label = selectable_label(Some(explanation));
            explanation_label.add_css_class("caption");
            explanation_label.add_css_class("dim-label");
            row_content.append(&explanation_label);
        }
        list.append(&note_row(&row_content));
    }
}

pub fn selectable_label(text: Option<&str>) -> gtk::Label {
    let label = gtk::Label::new(text);
    label.set_xalign(0.0);
    label.set_yalign(0.0);
    label.set_valign(gtk::Align::Start);
    label.set_wrap(true);
    label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    label.set_selectable(true);
    label
}

fn format_word_senses(senses: &[WordSense]) -> String {
    senses
        .iter()
        .map(|sense| format!("{}　{}", sense.part_of_speech, sense.meaning))
        .collect::<Vec<_>>()
        .join("\n")
}

fn single_line_preview(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_lemma_readings_only_when_the_selected_form_is_missing() {
        let lemma = Some("acknowledge");
        assert_eq!(
            dj_reading("acknowledged", lemma),
            Some(("英 DJ", "/əkˈnɒlɪdʒd/"))
        );
        assert_eq!(
            dj_reading("acknowledges", lemma),
            Some(("英 DJ · 原形", "/əkˈnɒlɪdʒ/"))
        );
        assert_eq!(dj_reading("acknowledges", None), None);
    }

    #[test]
    fn formats_word_senses_for_clipboard() {
        let senses = vec![
            WordSense {
                part_of_speech: "动词".to_owned(),
                meaning: "承认；确认收到".to_owned(),
            },
            WordSense {
                part_of_speech: "名词".to_owned(),
                meaning: "应答信号".to_owned(),
            },
        ];
        assert_eq!(
            format_word_senses(&senses),
            "动词　承认；确认收到\n名词　应答信号"
        );
    }

    #[test]
    fn collapses_multiline_translation_into_single_line_preview() {
        assert_eq!(
            single_line_preview("第一段内容。\n\n第二段   内容。"),
            "第一段内容。 第二段 内容。"
        );
    }

    #[test]
    fn localizes_provider_failures_into_summary_and_detail() {
        let (summary, detail) =
            AnalysisFailure::Provider(ProviderError::Timeout { after_secs: 30 })
                .summary_and_detail();
        assert_eq!(summary, "请求超时");
        assert!(detail.contains("30"));

        let (summary, detail) = AnalysisFailure::Provider(ProviderError::MissingApiKey {
            env_var: "SELTRANS_API_KEY".to_owned(),
        })
        .summary_and_detail();
        assert_eq!(summary, "未设置 API 密钥");
        assert!(detail.contains("SELTRANS_API_KEY"));
    }

    /// Captures real GTK4/libadwaita screenshots of Seltrans for README.md.
    /// Run under `gtk4-broadwayd` with `GDK_BACKEND=broadway GSK_RENDERER=cairo`:
    /// `SELTRANS_SCREENSHOT_DIR=docs/assets/screenshots cargo test -p seltrans capture_readme_screenshots -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn capture_readme_screenshots() {
        use seltrans_core::notebook::SqliteLearningRepository;
        use std::path::PathBuf;

        let out_dir = PathBuf::from(
            std::env::var("SELTRANS_SCREENSHOT_DIR")
                .unwrap_or_else(|_| "docs/assets/screenshots".to_owned()),
        );
        std::fs::create_dir_all(&out_dir).unwrap();

        adw::init().unwrap();
        load_app_css();
        if let Some(settings) = gtk::Settings::default() {
            settings.set_gtk_enable_animations(false);
        }
        let style_manager = adw::StyleManager::default();
        style_manager.set_color_scheme(adw::ColorScheme::ForceLight);

        let db_dir = std::env::temp_dir().join(format!("seltrans-shot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&db_dir);
        let repo =
            Arc::new(SqliteLearningRepository::open_at(&db_dir.join("vocabulary.db")).unwrap());
        let notebook = NotebookHandle::new(Ok(repo));

        let sample_passage = "This is not so much a performance problem as a correctness problem: \
when the processor acknowledges an interrupt out of order, it brings up subtle issues \
that can quickly get out of hand.";
        let sample_translation = "这与其说是性能问题，不如说是正确性问题：当处理器乱序响应中断时，\
会引出隐蔽的问题，并很快失控。";

        // Seed realistic saved items so stars & Notebook look authentic.
        let _ = notebook.save(&SaveDraft {
            kind: LearningItemKind::Idiom,
            canonical: "get out of hand".to_owned(),
            surface: "get out of hand".to_owned(),
            ipa: None,
            meaning: "失去控制；变得难以收拾".to_owned(),
            note: Some("口语与技术讨论中常用习语，比喻问题迅速蔓延。".to_owned()),
            source_text: Some(sample_passage.to_owned()),
            source_translation: Some(sample_translation.to_owned()),
        });
        let _ = notebook.save(&SaveDraft {
            kind: LearningItemKind::PhrasalVerb,
            canonical: "bring up".to_owned(),
            surface: "brings up".to_owned(),
            ipa: None,
            meaning: "引出；提出；触发".to_owned(),
            note: Some("此处指底层行为引出隐藏问题。".to_owned()),
            source_text: Some(sample_passage.to_owned()),
            source_translation: Some(sample_translation.to_owned()),
        });
        let _ = notebook.save(&SaveDraft {
            kind: LearningItemKind::SentencePattern,
            canonical: "not so much A as B".to_owned(),
            surface: "not so much A as B".to_owned(),
            ipa: None,
            meaning: "与其说是 A，不如说是 B".to_owned(),
            note: Some("常见对比句型，无法按字面逐词直译。".to_owned()),
            source_text: Some(sample_passage.to_owned()),
            source_translation: Some(sample_translation.to_owned()),
        });
        let _ = notebook.save(&SaveDraft {
            kind: LearningItemKind::Word,
            canonical: "acknowledge".to_owned(),
            surface: "acknowledged".to_owned(),
            ipa: us_ipa("acknowledge").map(str::to_owned),
            meaning: "响应；确认收到；承认".to_owned(),
            note: Some("硬件/协议语境中常指对中断或报文发出确认响应。".to_owned()),
            source_text: Some(
                "She acknowledged the subtle edge case during code review.".to_owned(),
            ),
            source_translation: Some("她在代码评审中指出了这个隐蔽的边界情况。".to_owned()),
        });
        let _ = notebook.save(&SaveDraft {
            kind: LearningItemKind::Word,
            canonical: "acknowledge".to_owned(),
            surface: "acknowledges".to_owned(),
            ipa: us_ipa("acknowledge").map(str::to_owned),
            meaning: "响应、确认（中断）".to_owned(),
            note: Some("技术语境下的特殊含义".to_owned()),
            source_text: Some(sample_passage.to_owned()),
            source_translation: Some(sample_translation.to_owned()),
        });

        let analysis = PassageAnalysis {
            translation: sample_translation.to_owned(),
            vocabulary: vec![
                VocabularyNote {
                    surface: "acknowledges".to_owned(),
                    lemma: Some("acknowledge".to_owned()),
                    contextual_meaning: "响应、确认（中断信号）".to_owned(),
                    reason: Some(
                        "在计算机体系结构语境中并非「承认」，而是指硬件对中断作出应答。".to_owned(),
                    ),
                },
                VocabularyNote {
                    surface: "subtle".to_owned(),
                    lemma: None,
                    contextual_meaning: "隐蔽的；微妙难察的".to_owned(),
                    reason: Some("技术文档高频词，常用来形容不易复现的边界缺陷。".to_owned()),
                },
            ],
            expressions: vec![
                ExpressionNote {
                    surface: "not so much A as B".to_owned(),
                    kind: ExpressionKind::SentencePattern,
                    meaning: "与其说是 A，不如说是 B".to_owned(),
                    explanation: Some(
                        "常见对比句型，强调重点在后半部分 B 而非前半部分 A。".to_owned(),
                    ),
                },
                ExpressionNote {
                    surface: "bring up".to_owned(),
                    kind: ExpressionKind::PhrasalVerb,
                    meaning: "引出；暴露出".to_owned(),
                    explanation: Some("此处指乱序执行导致隐蔽问题浮现。".to_owned()),
                },
                ExpressionNote {
                    surface: "get out of hand".to_owned(),
                    kind: ExpressionKind::Idiom,
                    meaning: "失控；难以收拾".to_owned(),
                    explanation: Some("形象表达事态超出掌控范围。".to_owned()),
                },
            ],
        };

        let senses = vec![
            WordSense {
                part_of_speech: "动词".to_owned(),
                meaning: "承认；认可；确认收到（信件、信号或中断）；对……表示感谢".to_owned(),
            },
            WordSense {
                part_of_speech: "计算机".to_owned(),
                meaning: "应答；向发送方返回确认信号（ACK）".to_owned(),
            },
        ];

        struct SceneWidgets {
            window_title: adw::WindowTitle,
            mode_badge: gtk::Label,
            back_button: gtk::Button,
            notebook_button: gtk::Button,
            main_stack: gtk::Stack,
            passage_view: PassageView,
            word_view: WordView,
            notebook_view: NotebookView,
            speech: Rc<SpeechPlayer>,
            overlay: adw::ToastOverlay,
        }

        let capture_scene =
            |filename: &str, width: i32, height: i32, setup: &dyn Fn(&SceneWidgets)| {
                let window = adw::ApplicationWindow::builder()
                    .title("Seltrans")
                    .default_width(width)
                    .default_height(height)
                    .build();
                let overlay = adw::ToastOverlay::new();
                let speech = Rc::new(SpeechPlayer::new());

                let passage_view = PassageView::new(&overlay, &speech);
                let word_view = WordView::new(&overlay);
                let notebook_view = NotebookView::new(
                    notebook.clone(),
                    speech.clone(),
                    overlay.clone(),
                    style_manager.clone(),
                );

                let toolbar = adw::ToolbarView::new();
                toolbar.set_top_bar_style(adw::ToolbarStyle::Raised);
                let header = adw::HeaderBar::new();

                let back_button = gtk::Button::new();
                back_button.set_child(Some(
                    &adw::ButtonContent::builder()
                        .icon_name("go-previous-symbolic")
                        .label("返回")
                        .build(),
                ));
                back_button.set_visible(false);
                header.pack_start(&back_button);

                let mode_badge = gtk::Label::new(Some("段落"));
                mode_badge.add_css_class("mode-badge");
                mode_badge.set_valign(gtk::Align::Center);
                header.pack_start(&mode_badge);

                let window_title = adw::WindowTitle::new("Seltrans", "");
                header.set_title_widget(Some(&window_title));

                let menu_button = gtk::MenuButton::builder()
                    .icon_name("open-menu-symbolic")
                    .build();
                header.pack_end(&menu_button);

                let nb_btn_box = gtk::Box::builder()
                    .orientation(gtk::Orientation::Horizontal)
                    .spacing(6)
                    .valign(gtk::Align::Center)
                    .build();
                nb_btn_box.append(&gtk::Image::from_icon_name("user-bookmarks-symbolic"));
                nb_btn_box.append(&gtk::Label::new(Some("单词本")));
                let nb_count_badge = gtk::Label::new(Some(&notebook.count().to_string()));
                nb_count_badge.add_css_class("count-pill");
                nb_btn_box.append(&nb_count_badge);
                let notebook_button = gtk::Button::new();
                notebook_button.set_child(Some(&nb_btn_box));
                notebook_button.add_css_class("flat");
                notebook_button.add_css_class("notebook-nav-btn");
                header.pack_end(&notebook_button);
                toolbar.add_top_bar(&header);

                let main_stack = gtk::Stack::builder()
                    .transition_type(gtk::StackTransitionType::None)
                    .vexpand(true)
                    .build();
                main_stack.add_named(&passage_view.root, Some("passage"));
                main_stack.add_named(&word_view.page, Some("word"));
                main_stack.add_named(&notebook_view.root, Some("notebook"));
                overlay.set_child(Some(&main_stack));
                toolbar.set_content(Some(&overlay));
                window.set_content(Some(&toolbar));

                let widgets = SceneWidgets {
                    window_title,
                    mode_badge,
                    back_button,
                    notebook_button,
                    main_stack,
                    passage_view,
                    word_view,
                    notebook_view,
                    speech,
                    overlay,
                };
                setup(&widgets);

                window.present();
                clear_initial_focus(&window);

                let path = out_dir.join(filename);
                let main_loop = glib::MainLoop::new(None, false);
                let loop_quit = main_loop.clone();
                let win_ref = window.clone();
                glib::timeout_add_local_once(Duration::from_millis(250), move || {
                    GtkWindowExt::set_focus(&win_ref, gtk::Widget::NONE);
                    let paintable = gtk::WidgetPaintable::new(Some(&win_ref));
                    let w = win_ref.width() as f32;
                    let h = win_ref.height() as f32;
                    let scale = 2.0_f32;
                    let snapshot = gtk::Snapshot::new();
                    snapshot.scale(scale, scale);
                    paintable.snapshot(&snapshot, f64::from(w), f64::from(h));
                    let node = snapshot.to_node().expect("render node");
                    let renderer = gtk::gsk::CairoRenderer::new();
                    renderer.realize(gtk::gdk::Surface::NONE).unwrap();
                    let bounds = gtk::graphene::Rect::new(0.0, 0.0, w * scale, h * scale);
                    let texture = renderer.render_texture(&node, Some(&bounds));
                    texture.save_to_png(&path).unwrap();
                    renderer.unrealize();
                    win_ref.close();
                    println!("captured {}", path.display());
                    loop_quit.quit();
                });
                main_loop.run();
            };

        // 1. Passage mode (expanded): highlights + translation + start of vocabulary.
        capture_scene("passage-mode.png", 760, 700, &|w| {
            w.mode_badge.set_text("段落");
            w.passage_view.show_loading(sample_passage);
            w.passage_view
                .show_result(&analysis, &w.speech, &notebook, &w.overlay, false);
            w.main_stack.set_visible_child_name("passage");
        });

        // 2. Passage mode (collapsed on notes scroll): compact top bar + full-height notes.
        capture_scene("passage-collapsed.png", 760, 700, &|w| {
            w.mode_badge.set_text("段落");
            w.passage_view.show_loading(sample_passage);
            w.passage_view
                .show_result(&analysis, &w.speech, &notebook, &w.overlay, false);
            w.passage_view.set_collapsed(true);
            w.main_stack.set_visible_child_name("passage");
        });

        // 3. Word mode: headword + DJ and US IPA + speech + Save + structured POS meanings.
        capture_scene("word-mode.png", 760, 440, &|w| {
            w.mode_badge.set_text("单词");
            w.word_view
                .show_loading("acknowledge", "acknowledge", &w.speech, &w.overlay);
            w.word_view.show_senses(&senses, &notebook, &w.overlay);
            w.main_stack.set_visible_child_name("word");
        });

        // 4. Personal Notebook: search + kind filters + saved items + expanded highlighted context.
        capture_scene("notebook.png", 760, 700, &|w| {
            w.window_title.set_title("单词本");
            w.mode_badge.set_visible(false);
            w.back_button.set_visible(true);
            w.notebook_button.add_css_class("active-nav");
            w.notebook_view.refresh();
            w.notebook_view.expand_first_context();
            w.main_stack.set_visible_child_name("notebook");
        });

        let _ = std::fs::remove_dir_all(&db_dir);
    }
}
