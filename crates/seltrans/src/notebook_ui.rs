//! Personal learning notebook (单词本) UI components and save-button helpers.
//! Keeps SQLite persistence strictly behind `LearningRepository` and renders
//! saved words, idioms, phrasal verbs, collocations, expressions and sentence
//! patterns with their original reading contexts.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use adw::{glib, gtk};

use seltrans_core::analysis::{ExpressionKind, ExpressionNote, VocabularyNote};
use seltrans_core::domain::{
    LearningItemId, LearningItemKind, NotebookFilter, SaveDraft, SaveOutcome, SavedContext,
    SavedLearningItem,
};
use seltrans_core::notebook::LearningRepository;

use crate::highlight::render_highlighted_passage;
use crate::speech::SpeechPlayer;
use crate::ui::{
    clamped_scroll_page, clear_notes, ipa_inline, note_row, note_row_box, notes_list,
    selectable_label, show_toast, source_speech_button, speech_icon_button,
};

type ChangeCallback = Rc<dyn Fn()>;
type SyncListener = Box<dyn Fn() -> bool>;

/// Cloneable UI handle wrapping the local `LearningRepository` and callbacks
/// to keep the HeaderBar count and all visible save stars synchronized.
#[derive(Clone)]
pub struct NotebookHandle {
    repo: Result<Arc<dyn LearningRepository>, String>,
    on_change: Rc<RefCell<Option<ChangeCallback>>>,
    sync_listeners: Rc<RefCell<Vec<SyncListener>>>,
}

impl NotebookHandle {
    pub fn new(repo: Result<Arc<dyn LearningRepository>, String>) -> Self {
        Self {
            repo,
            on_change: Rc::new(RefCell::new(None)),
            sync_listeners: Rc::new(RefCell::new(Vec::new())),
        }
    }

    pub fn set_on_change(&self, callback: Rc<dyn Fn()>) {
        *self.on_change.borrow_mut() = Some(callback);
    }

    fn register_sync(&self, listener: Box<dyn Fn() -> bool>) {
        self.sync_listeners.borrow_mut().push(listener);
    }

    fn notify_changed(&self) {
        if let Some(cb) = self.on_change.borrow().as_ref() {
            cb();
        }
        self.sync_listeners
            .borrow_mut()
            .retain(|listener| listener());
    }

    pub fn available(&self) -> bool {
        self.repo.is_ok()
    }

    pub fn error_message(&self) -> Option<&str> {
        self.repo.as_ref().err().map(String::as_str)
    }

    pub fn count(&self) -> usize {
        self.repo
            .as_ref()
            .ok()
            .and_then(|repo| repo.count().ok())
            .unwrap_or(0)
    }

    pub fn lookup(&self, kind: LearningItemKind, canonical: &str) -> Option<SavedLearningItem> {
        self.repo
            .as_ref()
            .ok()
            .and_then(|repo| repo.find_by_key(kind, canonical).ok())
            .flatten()
    }

    pub fn save(&self, draft: &SaveDraft) -> Result<SaveOutcome, String> {
        let repo = self.repo.as_ref().map_err(Clone::clone)?;
        let outcome = repo.save(draft).map_err(|error| error.to_string())?;
        self.notify_changed();
        Ok(outcome)
    }

    pub fn unsave_context(
        &self,
        kind: LearningItemKind,
        canonical: &str,
        source_text: Option<&str>,
    ) -> Result<bool, String> {
        let repo = self.repo.as_ref().map_err(Clone::clone)?;
        let changed = repo
            .remove_or_unsave_context(kind, canonical, source_text)
            .map_err(|error| error.to_string())?;
        if changed {
            self.notify_changed();
        }
        Ok(changed)
    }

    pub fn delete_item(&self, id: LearningItemId) -> Result<Option<SavedLearningItem>, String> {
        let repo = self.repo.as_ref().map_err(Clone::clone)?;
        let snapshot = repo.delete_item(id).map_err(|error| error.to_string())?;
        if snapshot.is_some() {
            self.notify_changed();
        }
        Ok(snapshot)
    }

    pub fn restore_item(&self, item: &SavedLearningItem) -> Result<SavedLearningItem, String> {
        let repo = self.repo.as_ref().map_err(Clone::clone)?;
        let restored = repo.restore_item(item).map_err(|error| error.to_string())?;
        self.notify_changed();
        Ok(restored)
    }

    pub fn list(&self, filter: &NotebookFilter) -> Result<Vec<SavedLearningItem>, String> {
        let repo = self.repo.as_ref().map_err(Clone::clone)?;
        repo.list(filter).map_err(|error| error.to_string())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SaveButtonState {
    Unsaved,
    SavedElsewhere,
    SavedHere,
}

fn compute_save_state(notebook: &NotebookHandle, draft: &SaveDraft) -> SaveButtonState {
    let Some(existing) = notebook.lookup(draft.kind, &draft.canonical) else {
        return SaveButtonState::Unsaved;
    };
    let Some(source) = draft
        .source_text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return SaveButtonState::SavedHere;
    };
    if existing
        .contexts
        .iter()
        .any(|ctx| ctx.source_text == source)
    {
        SaveButtonState::SavedHere
    } else {
        SaveButtonState::SavedElsewhere
    }
}

/// Interactive `☆` / `★` toggle button used in Word mode (labeled) and in
/// Passage vocabulary / expression rows (compact icon).
pub fn save_toggle_button(
    draft: SaveDraft,
    labeled: bool,
    notebook: &NotebookHandle,
    overlay: &adw::ToastOverlay,
) -> gtk::Button {
    let button = gtk::Button::new();
    button.add_css_class("flat");
    button.add_css_class(if labeled { "save-btn" } else { "save-icon-btn" });
    button.set_valign(gtk::Align::Center);

    let content = if labeled {
        let bc = adw::ButtonContent::builder()
            .icon_name("non-starred-symbolic")
            .label("收藏")
            .build();
        button.set_child(Some(&bc));
        Some(bc)
    } else {
        button.set_icon_name("non-starred-symbolic");
        None
    };

    let state = Rc::new(Cell::new(compute_save_state(notebook, &draft)));
    let apply_visual: Rc<dyn Fn(SaveButtonState)> = Rc::new({
        let button = button.clone();
        let content = content.clone();
        let has_context = draft.source_text.is_some();
        move |s: SaveButtonState| {
            button.remove_css_class("saved-star");
            button.remove_css_class("saved-elsewhere");
            let (icon, label, tooltip) = match s {
                SaveButtonState::Unsaved => (
                    "non-starred-symbolic",
                    "收藏",
                    if labeled {
                        "收藏到单词本 (Ctrl+S)"
                    } else {
                        "收藏到单词本"
                    },
                ),
                SaveButtonState::SavedElsewhere => {
                    button.add_css_class("saved-elsewhere");
                    (
                        "starred-symbolic",
                        "补充语境",
                        "单词本已有此项，点击补充当前段落语境",
                    )
                }
                SaveButtonState::SavedHere => {
                    button.add_css_class("saved-star");
                    (
                        "starred-symbolic",
                        "已收藏",
                        if has_context {
                            "已收藏当前语境，点击移除此语境"
                        } else if labeled {
                            "已收藏到单词本，点击取消 (Ctrl+S)"
                        } else {
                            "已收藏到单词本，点击取消"
                        },
                    )
                }
            };
            if let Some(bc) = &content {
                bc.set_icon_name(icon);
                bc.set_label(label);
            } else {
                button.set_icon_name(icon);
            }
            button.set_tooltip_text(Some(tooltip));
        }
    });
    apply_visual(state.get());

    if !notebook.available() {
        button.set_sensitive(false);
        if let Some(err) = notebook.error_message() {
            button.set_tooltip_text(Some(&format!("单词本暂不可用：{err}")));
        }
        return button;
    }

    // Keep this star accurate if the item is deleted or restored from the Notebook view.
    notebook.register_sync(Box::new({
        let button_weak = button.downgrade();
        let notebook = notebook.clone();
        let draft = draft.clone();
        let state = state.clone();
        let apply_visual = apply_visual.clone();
        move || {
            if button_weak.upgrade().is_none() {
                return false;
            }
            let next = compute_save_state(&notebook, &draft);
            if next != state.get() {
                state.set(next);
                apply_visual(next);
            }
            true
        }
    }));

    let notebook = notebook.clone();
    button.connect_clicked(glib::clone!(
        #[weak]
        overlay,
        move |_| match state.get() {
            SaveButtonState::Unsaved | SaveButtonState::SavedElsewhere => {
                match notebook.save(&draft) {
                    Ok(SaveOutcome::Created(_)) => {
                        state.set(SaveButtonState::SavedHere);
                        apply_visual(SaveButtonState::SavedHere);
                        show_toast(&overlay, "已加入单词本");
                    }
                    Ok(SaveOutcome::AddedContext(_)) => {
                        state.set(SaveButtonState::SavedHere);
                        apply_visual(SaveButtonState::SavedHere);
                        show_toast(&overlay, "已补充当前语境到单词本");
                    }
                    Ok(SaveOutcome::AlreadySaved(_)) => {
                        state.set(SaveButtonState::SavedHere);
                        apply_visual(SaveButtonState::SavedHere);
                        show_toast(&overlay, "单词本中已收藏");
                    }
                    Err(error) => {
                        show_toast(&overlay, &format!("收藏失败：{error}"));
                    }
                }
            }
            SaveButtonState::SavedHere => {
                match notebook.unsave_context(
                    draft.kind,
                    &draft.canonical,
                    draft.source_text.as_deref(),
                ) {
                    Ok(_) => {
                        let next = compute_save_state(&notebook, &draft);
                        state.set(next);
                        apply_visual(next);
                        let msg = match next {
                            SaveButtonState::SavedElsewhere => "已移除当前段落语境",
                            _ => "已从单词本移除",
                        };
                        show_toast(&overlay, msg);
                    }
                    Err(error) => {
                        show_toast(&overlay, &format!("操作失败：{error}"));
                    }
                }
            }
        }
    ));

    button
}

/// Native in-window Notebook surface: live search, kind filter chips,
/// pronunciation playback, expandable highlighted context quotes, and instant
/// delete with Undo toast.
#[derive(Clone)]
pub struct NotebookView {
    pub root: gtk::Box,
    search_entry: gtk::SearchEntry,
    selected_kind: Rc<Cell<Option<LearningItemKind>>>,
    content_stack: gtk::Stack,
    list_scroll: gtk::ScrolledWindow,
    list_box: gtk::ListBox,
    error_status: adw::StatusPage,
    summary_label: gtk::Label,
    notebook: NotebookHandle,
    speech: Rc<SpeechPlayer>,
    overlay: adw::ToastOverlay,
    style_manager: adw::StyleManager,
}

impl NotebookView {
    pub fn new(
        notebook: NotebookHandle,
        speech: Rc<SpeechPlayer>,
        overlay: adw::ToastOverlay,
        style_manager: adw::StyleManager,
    ) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_vexpand(true);

        // Top pinned search + kind-filter bar.
        let controls = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .margin_top(14)
            .margin_bottom(10)
            .margin_start(20)
            .margin_end(20)
            .build();

        let search_row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .valign(gtk::Align::Center)
            .build();

        let search_entry = gtk::SearchEntry::builder()
            .placeholder_text("搜索词条、中文释义或原句…")
            .hexpand(true)
            .build();
        search_row.append(&search_entry);

        let summary_label = gtk::Label::new(Some("0 条"));
        summary_label.add_css_class("caption");
        summary_label.add_css_class("dim-label");
        search_row.append(&summary_label);
        controls.append(&search_row);

        let selected_kind = Rc::new(Cell::new(None::<LearningItemKind>));
        let filter_row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .build();
        let filter_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Automatic)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .child(&filter_row)
            .build();
        controls.append(&filter_scroll);

        let controls_clamp = adw::Clamp::builder()
            .maximum_size(740)
            .tightening_threshold(580)
            .child(&controls)
            .build();
        root.append(&controls_clamp);
        root.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

        // Body stack: saved items list, empty notebook, no search matches, or DB error.
        let content_stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(120)
            .vexpand(true)
            .build();

        let list_box = notes_list();
        let list_scroll = clamped_scroll_page(&list_box);
        content_stack.add_named(&list_scroll, Some("list"));

        let empty_notebook = adw::StatusPage::builder()
            .icon_name("user-bookmarks-symbolic")
            .title("单词本还是空的")
            .description(
                "查词或翻译段落时，点击 ☆ 即可收藏单词、短语、习语或句型，并自动保留原句语境。",
            )
            .build();
        content_stack.add_named(&empty_notebook, Some("empty"));

        let no_match = adw::StatusPage::builder()
            .icon_name("system-search-symbolic")
            .title("没有匹配的记录")
            .description("试试其他关键词，或切换上方的分类筛选。")
            .build();
        content_stack.add_named(&no_match, Some("no-match"));

        let error_status = adw::StatusPage::builder()
            .icon_name("dialog-warning-symbolic")
            .title("无法读取单词本")
            .build();
        content_stack.add_named(&error_status, Some("error"));

        root.append(&content_stack);

        let view = Self {
            root,
            search_entry: search_entry.clone(),
            selected_kind: selected_kind.clone(),
            content_stack,
            list_scroll,
            list_box,
            error_status,
            summary_label,
            notebook,
            speech,
            overlay,
            style_manager,
        };

        // Build kind filter pill group.
        let filter_options: [(Option<LearningItemKind>, &str); 7] = [
            (None, "全部"),
            (Some(LearningItemKind::Word), "单词"),
            (Some(LearningItemKind::PhrasalVerb), "短语动词"),
            (Some(LearningItemKind::Idiom), "习语"),
            (Some(LearningItemKind::Collocation), "搭配"),
            (Some(LearningItemKind::Expression), "表达"),
            (Some(LearningItemKind::SentencePattern), "句型"),
        ];
        let mut group_head: Option<gtk::ToggleButton> = None;
        for (kind, label) in filter_options {
            let chip = gtk::ToggleButton::with_label(label);
            chip.add_css_class("filter-chip");
            if let Some(head) = &group_head {
                chip.set_group(Some(head));
            } else {
                chip.set_active(true);
                group_head = Some(chip.clone());
            }
            let view_for_chip = view.clone();
            let selected_kind = selected_kind.clone();
            chip.connect_toggled(move |btn| {
                if btn.is_active() {
                    selected_kind.set(kind);
                    view_for_chip.refresh();
                }
            });
            filter_row.append(&chip);
        }

        // Live search with lightweight debounce to avoid rebuilding widgets on every keystroke.
        let search_generation = Rc::new(Cell::new(0_u64));
        let view_for_search = view.clone();
        search_entry.connect_search_changed(move |_| {
            let generation = search_generation.get().wrapping_add(1);
            search_generation.set(generation);
            let search_generation = search_generation.clone();
            let view = view_for_search.clone();
            glib::timeout_add_local_once(Duration::from_millis(100), move || {
                if search_generation.get() == generation {
                    view.refresh();
                }
            });
        });

        view
    }

    pub fn focus_search(&self) {
        self.search_entry.grab_focus();
    }

    #[cfg(test)]
    pub fn expand_first_context(&self) {
        if let Some(row) = self.list_box.row_at_index(0)
            && let Some(row_box) = row.child().and_downcast::<gtk::Box>()
            && let Some(drawer) = row_box.last_child().and_downcast::<gtk::Box>()
            && let Some(toggle) = drawer.first_child().and_downcast::<gtk::Button>()
        {
            toggle.emit_clicked();
        }
    }

    pub fn refresh(&self) {
        let total = self.notebook.count();
        let filter = NotebookFilter {
            kind: self.selected_kind.get(),
            query: self.search_entry.text().to_string(),
        };
        let items = match self.notebook.list(&filter) {
            Ok(items) => items,
            Err(error) => {
                self.summary_label.set_text("不可用");
                self.error_status.set_description(Some(&error));
                self.content_stack.set_visible_child_name("error");
                return;
            }
        };

        let is_filtered = filter.kind.is_some() || !filter.query.trim().is_empty();
        if is_filtered {
            self.summary_label
                .set_text(&format!("{} / {} 条", items.len(), total));
        } else {
            self.summary_label.set_text(&format!("{total} 条"));
        }

        if total == 0 {
            clear_notes(&self.list_box);
            self.content_stack.set_visible_child_name("empty");
            return;
        }
        if items.is_empty() {
            clear_notes(&self.list_box);
            self.content_stack.set_visible_child_name("no-match");
            return;
        }

        self.render_items(&items);
        self.list_scroll.vadjustment().set_value(0.0);
        self.content_stack.set_visible_child_name("list");
    }

    fn render_items(&self, items: &[SavedLearningItem]) {
        clear_notes(&self.list_box);
        let is_dark = self.style_manager.is_dark();

        for item in items {
            let row_box = note_row_box();

            // Header line: canonical + optional surface badge + kind pill + speech + delete.
            let top = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(8)
                .valign(gtk::Align::Center)
                .build();

            let title_group = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(8)
                .hexpand(true)
                .valign(gtk::Align::Center)
                .build();

            let canonical = selectable_label(Some(&item.canonical));
            canonical.add_css_class("note-term");
            canonical.set_valign(gtk::Align::Center);
            title_group.append(&canonical);

            if !item.surface.eq_ignore_ascii_case(&item.canonical) {
                let surface = selectable_label(Some(&item.surface));
                surface.add_css_class("lemma-tag");
                surface.set_valign(gtk::Align::Center);
                title_group.append(&surface);
            }

            top.append(&title_group);

            let trailing = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(6)
                .valign(gtk::Align::Center)
                .build();
            trailing.append(&learning_kind_pill(item.kind));

            if item.kind != LearningItemKind::SentencePattern {
                trailing.append(&speech_icon_button(
                    &item.canonical,
                    &self.speech,
                    &self.overlay,
                ));
            }

            let delete_btn = gtk::Button::from_icon_name("edit-delete-symbolic");
            delete_btn.add_css_class("flat");
            delete_btn.add_css_class("delete-icon-btn");
            delete_btn.set_valign(gtk::Align::Center);
            delete_btn.set_tooltip_text(Some("从单词本删除"));
            let view_for_delete = self.clone();
            let item_id = item.id;
            let item_label = item.canonical.clone();
            delete_btn.connect_clicked(move |_| {
                view_for_delete.delete_with_undo(item_id, &item_label);
            });
            trailing.append(&delete_btn);

            top.append(&trailing);
            row_box.append(&top);

            // Match the notebook headword and playback, even for older saves
            // whose US IPA was captured from a different inflected form.
            if item.kind == LearningItemKind::Word
                && let Some(row) = ipa_inline(&item.canonical, None, item.ipa.as_deref())
            {
                row_box.append(&row);
            }

            let meaning = selectable_label(Some(&item.meaning));
            meaning.add_css_class("note-meaning");
            row_box.append(&meaning);

            if let Some(note) = item.note.as_deref() {
                let note_label = selectable_label(Some(note));
                note_label.add_css_class("caption");
                note_label.add_css_class("dim-label");
                row_box.append(&note_label);
            }

            if !item.contexts.is_empty() {
                row_box.append(&build_contexts_drawer(
                    item,
                    is_dark,
                    &self.speech,
                    &self.overlay,
                ));
            }

            self.list_box.append(&note_row(&row_box));
        }
    }

    fn delete_with_undo(&self, id: LearningItemId, display_name: &str) {
        match self.notebook.delete_item(id) {
            Ok(Some(snapshot)) => {
                self.refresh();
                let toast = adw::Toast::builder()
                    .title(format!("已删除「{display_name}」"))
                    .button_label("撤销")
                    .timeout(4)
                    .build();
                let view_for_undo = self.clone();
                let restored_name = display_name.to_owned();
                toast.connect_button_clicked(move |_| {
                    match view_for_undo.notebook.restore_item(&snapshot) {
                        Ok(_) => {
                            view_for_undo.refresh();
                            show_toast(
                                &view_for_undo.overlay,
                                &format!("已恢复「{restored_name}」"),
                            );
                        }
                        Err(error) => {
                            show_toast(&view_for_undo.overlay, &format!("恢复失败：{error}"));
                        }
                    }
                });
                self.overlay.add_toast(toast);
            }
            Ok(None) => self.refresh(),
            Err(error) => show_toast(&self.overlay, &format!("删除失败：{error}")),
        }
    }
}

fn build_contexts_drawer(
    item: &SavedLearningItem,
    is_dark: bool,
    speech: &Rc<SpeechPlayer>,
    overlay: &adw::ToastOverlay,
) -> gtk::Box {
    let wrapper = gtk::Box::new(gtk::Orientation::Vertical, 6);
    wrapper.set_margin_top(2);

    let toggle_content = adw::ButtonContent::builder()
        .label(format!("阅读语境 ({})", item.contexts.len()))
        .icon_name("pan-down-symbolic")
        .build();
    let toggle = gtk::Button::new();
    toggle.set_child(Some(&toggle_content));
    toggle.add_css_class("flat");
    toggle.add_css_class("context-toggle");
    toggle.set_halign(gtk::Align::Start);

    let revealer = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::SlideDown)
        .transition_duration(160)
        .reveal_child(false)
        .build();

    let contexts_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    for ctx in &item.contexts {
        contexts_box.append(&build_context_quote(item, ctx, is_dark, speech, overlay));
    }
    revealer.set_child(Some(&contexts_box));

    let expanded = Rc::new(Cell::new(false));
    toggle.connect_clicked(glib::clone!(
        #[weak]
        revealer,
        #[weak]
        toggle_content,
        move |_| {
            let next = !expanded.get();
            expanded.set(next);
            revealer.set_reveal_child(next);
            toggle_content.set_icon_name(if next {
                "pan-up-symbolic"
            } else {
                "pan-down-symbolic"
            });
        }
    ));

    wrapper.append(&toggle);
    wrapper.append(&revealer);
    wrapper
}

fn build_context_quote(
    item: &SavedLearningItem,
    ctx: &SavedContext,
    is_dark: bool,
    speech: &Rc<SpeechPlayer>,
    overlay: &adw::ToastOverlay,
) -> gtk::Box {
    let quote = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .build();
    quote.add_css_class("context-quote");

    let source_label = selectable_label(None);
    source_label.add_css_class("source-text");
    let highlighted = highlight_context_source(item, ctx, is_dark);
    source_label.set_markup(&highlighted);
    quote.append(&source_label);

    if let Some(translation) = ctx.source_translation.as_deref() {
        let trans = selectable_label(Some(translation));
        trans.add_css_class("caption");
        trans.add_css_class("dim-label");
        quote.append(&trans);
    }

    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    if let Some(time_text) = format_timestamp(ctx.created_at) {
        let meta = gtk::Label::new(Some(&format!("保存于 {time_text}")));
        meta.set_xalign(0.0);
        meta.add_css_class("caption");
        meta.add_css_class("dim-label");
        meta.set_hexpand(true);
        footer.append(&meta);
    }
    let read = source_speech_button(&source_label, speech, overlay);
    read.connect_unmap(|button| button.set_active(false));
    footer.append(&read);
    quote.append(&footer);

    quote
}

fn highlight_context_source(item: &SavedLearningItem, ctx: &SavedContext, is_dark: bool) -> String {
    if item.kind == LearningItemKind::Word {
        let vocab = [VocabularyNote {
            surface: ctx.surface.clone(),
            lemma: Some(item.canonical.clone()),
            contextual_meaning: String::new(),
            reason: None,
        }];
        render_highlighted_passage(&ctx.source_text, &vocab, &[], is_dark).markup
    } else {
        let expr = [ExpressionNote {
            surface: ctx.surface.clone(),
            kind: ExpressionKind::FixedExpression,
            meaning: String::new(),
            explanation: None,
        }];
        render_highlighted_passage(&ctx.source_text, &[], &expr, is_dark).markup
    }
}

fn format_timestamp(unix_secs: i64) -> Option<String> {
    if unix_secs <= 0 {
        return None;
    }
    glib::DateTime::from_unix_local(unix_secs)
        .ok()
        .and_then(|dt| dt.format("%Y-%m-%d %H:%M").ok())
        .map(|s| s.to_string())
}

pub fn learning_kind_pill(kind: LearningItemKind) -> gtk::Label {
    let (text, extra_class) = match kind {
        LearningItemKind::Word => ("单词", None),
        LearningItemKind::PhrasalVerb => ("短语动词", None),
        LearningItemKind::Idiom => ("习语", Some("pill-warm")),
        LearningItemKind::Collocation => ("搭配", None),
        LearningItemKind::Expression => ("表达", Some("pill-tech")),
        LearningItemKind::SentencePattern => ("句型", Some("pill-tech")),
    };
    let pill = gtk::Label::new(Some(text));
    pill.add_css_class("pill");
    if let Some(class) = extra_class {
        pill.add_css_class(class);
    }
    pill.set_valign(gtk::Align::Center);
    pill
}
