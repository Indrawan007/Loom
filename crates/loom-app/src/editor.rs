use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use loom_core::{
    apply_format_command, compute_live_preview_spans, detect_open_wikilink_query,
    evaluate_smart_typography, wikilink_at_char_offset, FormatCommand, LivePreviewKind,
    LivePreviewSpan, VaultIndex, WikiLinkCandidate,
};
use relm4::gtk;
use relm4::gtk::gdk;
use relm4::gtk::glib;
use relm4::gtk::pango;
use relm4::gtk::prelude::*;
use sourceview5::prelude::*;

use crate::i18n::humanize_group_name;

const NORMAL_TOP_MARGIN: i32 = 24;
const NORMAL_BOTTOM_MARGIN: i32 = 64;
const TYPEWRITER_VERTICAL_MARGIN: i32 = 260;

/// Scroll beranimasi menggerakkan viewport beberapa frame. Dengan Typewriter
/// Scrolling aktif, `connect_changed` **dan** `connect_cursor_position_notify`
/// memicu `schedule_typewriter_scroll` untuk setiap ketikan, dan animasi yang
/// saling tumpang tindih itu adalah salah satu sumber peringatan
/// `gdk_frame_timings_discarded()` / `Duplicate call to
/// gdk_frame_timings_presented()` dari GDK (buku besar frame compositor jadi
/// tidak konsisten, tanpa efek apa pun pada dokumen). Penempatan baris di tengah
/// layar tidak bergantung pada animasi, jadi kita tidak memakainya.
const TYPEWRITER_SCROLL_ANIMATED: bool = false;

#[derive(Debug, Clone)]
pub enum WikiLinkNavAction {
    OpenPrimary(PathBuf),
    OpenInSplitView(PathBuf),
    CreateAndOpen {
        target: String,
        open_in_split: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditorPrefs {
    pub live_preview: bool,
    pub focus_mode: bool,
    pub typewriter_scrolling: bool,
    pub smart_typography: bool,
    pub is_dark: bool,
    pub is_sepia: bool,
    pub line_spacing_px: u32,
}

impl Default for EditorPrefs {
    fn default() -> Self {
        Self {
            live_preview: true,
            focus_mode: false,
            typewriter_scrolling: false,
            smart_typography: true,
            is_dark: relm4::adw::StyleManager::default().is_dark(),
            is_sepia: false,
            line_spacing_px: 6,
        }
    }
}

#[derive(Clone)]
struct LivePreviewTags {
    /// Collapses inline Markdown delimiters (`**`, `*`, `# `, `~~`, `` ` ``, `[[Target|`, `]]`)
    /// via near-zero Pango font scale + transparent RGBA instead of `GtkTextTag::invisible(true)`.
    ///
    /// NOTE: Never set `.invisible(true)` on `GtkTextTag` in GTK4: `gtk_text_layout_get_iter_at_position`
    /// (`gtktextlayout.c`) passes total line bytes (`_gtk_text_line_byte_count`) into
    /// `gtk_text_iter_set_visible_line_index` (`gtktextiter.c`) whenever pointer Y lands in
    /// `pixels_below_lines` or below the last line, causing multi-line byte offset overflow and
    /// `Gtk-ERROR: Byte index N is off the end of the line` (`SIGABRT`).
    /// Keeping `invisible == false` preserves 1:1 byte indices between `GtkTextLine` and `PangoLayout`.
    syntax_hidden: gtk::TextTag,
    /// Collapses the raw YAML Frontmatter block (`---\n...\n---\n`) at the top of the buffer
    /// when the cursor is outside frontmatter lines.
    frontmatter_hidden: gtk::TextTag,
    h1: gtk::TextTag,
    h2: gtk::TextTag,
    h3: gtk::TextTag,
    bold: gtk::TextTag,
    italic: gtk::TextTag,
    underline: gtk::TextTag,
    strike: gtk::TextTag,
    code: gtk::TextTag,
    quote: gtk::TextTag,
    wikilink: gtk::TextTag,
    hashtag: gtk::TextTag,
}

impl LivePreviewTags {
    fn register(table: &gtk::TextTagTable, dim_tag: &gtk::TextTag, is_dark: bool) -> Self {
        let transparent = gdk::RGBA::new(0.0, 0.0, 0.0, 0.0);

        let syntax_hidden = gtk::TextTag::builder()
            .name("loom-lp-hidden")
            .scale(0.001)
            .foreground_rgba(&transparent)
            .background_rgba(&transparent)
            .underline(pango::Underline::None)
            .strikethrough(false)
            .build();

        let frontmatter_hidden = gtk::TextTag::builder()
            .name("loom-lp-frontmatter-hidden")
            .scale(0.001)
            .line_height(0.01)
            .pixels_above_lines(0)
            .pixels_below_lines(0)
            .pixels_inside_wrap(0)
            .foreground_rgba(&transparent)
            .background_rgba(&transparent)
            .underline(pango::Underline::None)
            .strikethrough(false)
            .build();

        let h1 = gtk::TextTag::builder()
            .name("loom-lp-h1")
            .weight(700)
            .scale(1.36)
            .pixels_above_lines(8)
            .pixels_below_lines(14)
            .build();
        let h2 = gtk::TextTag::builder()
            .name("loom-lp-h2")
            .weight(700)
            .scale(1.20)
            .pixels_above_lines(6)
            .pixels_below_lines(10)
            .build();
        let h3 = gtk::TextTag::builder()
            .name("loom-lp-h3")
            .weight(600)
            .scale(1.08)
            .build();
        let bold = gtk::TextTag::builder()
            .name("loom-lp-bold")
            .weight(700)
            .build();
        let italic = gtk::TextTag::builder()
            .name("loom-lp-italic")
            .style(pango::Style::Italic)
            .build();
        let underline = gtk::TextTag::builder()
            .name("loom-lp-underline")
            .underline(pango::Underline::Single)
            .build();
        let strike = gtk::TextTag::builder()
            .name("loom-lp-strike")
            .strikethrough(true)
            .build();
        let code = gtk::TextTag::builder()
            .name("loom-lp-code")
            .family("monospace")
            .build();
        let quote = gtk::TextTag::builder()
            .name("loom-lp-quote")
            .style(pango::Style::Italic)
            .build();

        let (wl_rgba, tag_rgba) = link_and_tag_colors(is_dark);
        let wikilink = gtk::TextTag::builder()
            .name("loom-lp-wikilink")
            .weight(500)
            .underline(pango::Underline::Single)
            .foreground_rgba(&wl_rgba)
            .build();
        let hashtag = gtk::TextTag::builder()
            .name("loom-lp-hashtag")
            .weight(500)
            .foreground_rgba(&tag_rgba)
            .build();

        // Add semantic formatting tags first, then keep `dim_tag`, `syntax_hidden`, and
        // `frontmatter_hidden` at the top of the tag table so lazy GtkSourceView syntax tags
        // never override hidden-delimiter transparency or zero-scale collapsing.
        for tag in [
            &h1,
            &h2,
            &h3,
            &bold,
            &italic,
            &underline,
            &strike,
            &code,
            &quote,
            &wikilink,
            &hashtag,
            &syntax_hidden,
            &frontmatter_hidden,
        ] {
            table.add(tag);
        }

        let n = table.size();
        if n >= 3 {
            dim_tag.set_priority(n - 3);
            syntax_hidden.set_priority(n - 2);
            frontmatter_hidden.set_priority(n - 1);
        }

        {
            let dim_t = dim_tag.clone();
            let syn_t = syntax_hidden.clone();
            let fm_t = frontmatter_hidden.clone();
            table.connect_tag_added(move |tbl, added| {
                if added == &dim_t || added == &syn_t || added == &fm_t {
                    return;
                }
                let size = tbl.size();
                if size >= 3 {
                    dim_t.set_priority(size - 3);
                    syn_t.set_priority(size - 2);
                    fm_t.set_priority(size - 1);
                }
            });
        }

        Self {
            syntax_hidden,
            frontmatter_hidden,
            h1,
            h2,
            h3,
            bold,
            italic,
            underline,
            strike,
            code,
            quote,
            wikilink,
            hashtag,
        }
    }

    fn clear_all(&self, buf: &gtk::TextBuffer) {
        let start = buf.start_iter();
        let end = buf.end_iter();
        for tag in [
            &self.syntax_hidden,
            &self.frontmatter_hidden,
            &self.h1,
            &self.h2,
            &self.h3,
            &self.bold,
            &self.italic,
            &self.underline,
            &self.strike,
            &self.code,
            &self.quote,
            &self.wikilink,
            &self.hashtag,
        ] {
            buf.remove_tag(tag, &start, &end);
        }
    }

    fn update_theme_colors(&self, is_dark: bool) {
        let (wl_rgba, tag_rgba) = link_and_tag_colors(is_dark);
        self.wikilink.set_foreground_rgba(Some(&wl_rgba));
        self.hashtag.set_foreground_rgba(Some(&tag_rgba));
    }
}

fn link_and_tag_colors(is_dark: bool) -> (gdk::RGBA, gdk::RGBA) {
    if is_dark {
        (
            gdk::RGBA::new(0.56, 0.76, 0.94, 0.95),
            gdk::RGBA::new(0.58, 0.80, 0.70, 0.90),
        )
    } else {
        (
            gdk::RGBA::new(0.18, 0.42, 0.68, 0.92),
            gdk::RGBA::new(0.20, 0.48, 0.40, 0.88),
        )
    }
}

#[derive(Default)]
struct AutocompleteState {
    is_open: bool,
    open_char_offset: usize,
    cursor_char_offset: usize,
    candidates: Vec<WikiLinkCandidate>,
    selected_idx: usize,
}

/// Encapsulates `GtkSourceView 5` configured for Markdown fiction writing:
/// - Hybrid Live-Preview (`pulldown-cmark` spans with active-line syntax reveal)
/// - `[[WikiLinks]]` Autocomplete Popover + `Ctrl+Click` open/create navigation
/// - Focus Mode paragraph dimming, Typewriter Scrolling, and Smart Typography
pub struct MarkdownEditor {
    pub view: sourceview5::View,
    pub buffer: sourceview5::Buffer,
    dim_tag: gtk::TextTag,
    lp_tags: LivePreviewTags,
    cached_spans: Rc<RefCell<Vec<LivePreviewSpan>>>,
    vault_index: Rc<RefCell<Option<VaultIndex>>>,
    autocomplete_popover: gtk::Popover,
    prefs: Rc<Cell<EditorPrefs>>,
    compact_scrivenings: bool,
    changed_signal: glib::SignalHandlerId,
}

impl Drop for MarkdownEditor {
    fn drop(&mut self) {
        forget_typewriter_offset(&self.view);
        self.autocomplete_popover.popdown();
        self.autocomplete_popover.unparent();
    }
}

impl std::fmt::Debug for MarkdownEditor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MarkdownEditor").finish_non_exhaustive()
    }
}

impl MarkdownEditor {
    pub fn new<F, N>(on_user_edit: F, on_navigate: N) -> Self
    where
        F: Fn(String) + 'static,
        N: Fn(WikiLinkNavAction) + 'static,
    {
        Self::build(false, on_user_edit, on_navigate)
    }

    /// Creates a compact borderless scene editor instance for Continuous Mode (*Scrivenings*).
    pub fn new_for_scrivenings<F, N>(on_user_edit: F, on_navigate: N) -> Self
    where
        F: Fn(String) + 'static,
        N: Fn(WikiLinkNavAction) + 'static,
    {
        Self::build(true, on_user_edit, on_navigate)
    }

    fn build<F, N>(compact_scrivenings: bool, on_user_edit: F, on_navigate: N) -> Self
    where
        F: Fn(String) + 'static,
        N: Fn(WikiLinkNavAction) + 'static,
    {
        let language_manager = sourceview5::LanguageManager::default();
        let markdown_lang = language_manager.language("markdown");

        let buffer = sourceview5::Buffer::new(None);
        buffer.set_language(markdown_lang.as_ref());
        buffer.set_highlight_syntax(true);
        buffer.set_highlight_matching_brackets(false);

        let initial_prefs = EditorPrefs::default();
        let prefs = Rc::new(Cell::new(initial_prefs));

        let dim_rgba = dim_color_for(initial_prefs.is_dark, initial_prefs.is_sepia);
        let dim_tag = gtk::TextTag::builder()
            .name("loom-focus-dim")
            .foreground_rgba(&dim_rgba)
            .build();
        buffer.tag_table().add(&dim_tag);

        let lp_tags = LivePreviewTags::register(&buffer.tag_table(), &dim_tag, initial_prefs.is_dark);
        let cached_spans: Rc<RefCell<Vec<LivePreviewSpan>>> = Rc::new(RefCell::new(Vec::new()));
        let vault_index: Rc<RefCell<Option<VaultIndex>>> = Rc::new(RefCell::new(None));
        let ac_state: Rc<RefCell<AutocompleteState>> =
            Rc::new(RefCell::new(AutocompleteState::default()));

        let last_inserted_punct: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let mutating_internal = Rc::new(Cell::new(false));
        let on_navigate: Rc<dyn Fn(WikiLinkNavAction)> = Rc::new(on_navigate);

        {
            let last_inserted_punct = last_inserted_punct.clone();
            let mutating_internal = mutating_internal.clone();
            buffer.connect_insert_text(move |_buf, _iter, inserted| {
                if mutating_internal.get() {
                    return;
                }
                if matches!(inserted, "-" | "." | "\"" | "'") {
                    *last_inserted_punct.borrow_mut() = Some(inserted.to_string());
                } else {
                    *last_inserted_punct.borrow_mut() = None;
                }
            });
        }

        let view = sourceview5::View::with_buffer(&buffer);
        view.set_wrap_mode(gtk::WrapMode::WordChar);
        view.set_show_line_numbers(false);
        view.set_highlight_current_line(false);
        view.set_smart_backspace(true);
        if compact_scrivenings {
            view.set_top_margin(18);
            view.set_bottom_margin(24);
        } else {
            view.set_top_margin(NORMAL_TOP_MARGIN);
            view.set_bottom_margin(NORMAL_BOTTOM_MARGIN);
        }
        view.set_left_margin(40);
        view.set_right_margin(40);
        view.set_pixels_above_lines(4);
        view.set_pixels_below_lines(4);
        view.set_pixels_inside_wrap(3);
        view.set_hexpand(true);
        view.set_vexpand(!compact_scrivenings);
        view.add_css_class("loom-editor-view");

        // 1. Non-focus-stealing `[[WikiLinks]]` Autocomplete Popover (only while typing `[[`)
        let autocomplete_popover = gtk::Popover::new();
        autocomplete_popover.set_autohide(false);
        autocomplete_popover.set_has_arrow(false);
        autocomplete_popover.set_position(gtk::PositionType::Bottom);
        autocomplete_popover.set_parent(&view);
        let ac_list_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
        ac_list_box.set_margin_top(6);
        ac_list_box.set_margin_bottom(6);
        ac_list_box.set_margin_start(6);
        ac_list_box.set_margin_end(6);
        ac_list_box.set_width_request(260);
        autocomplete_popover.set_child(Some(&ac_list_box));

        let hovering_wikilink = Rc::new(Cell::new(false));
        let pointer_cursor_active = Rc::new(Cell::new(false));

        // 2. Keyboard navigation inside `[[WikiLinks]]` Autocomplete Popover + Ctrl cursor feedback
        {
            let key_ctrl = gtk::EventControllerKey::new();
            key_ctrl.set_propagation_phase(gtk::PropagationPhase::Capture);
            let ac_state_k = ac_state.clone();
            let ac_pop_k = autocomplete_popover.clone();
            let ac_box_k = ac_list_box.clone();
            let buf_k = buffer.clone();
            let view_weak_press = view.downgrade();
            let hovering_wl_press = hovering_wikilink.clone();
            let ptr_active_press = pointer_cursor_active.clone();

            key_ctrl.connect_key_pressed(move |_, key, _, state| {
                if matches!(key, gdk::Key::Control_L | gdk::Key::Control_R)
                    && hovering_wl_press.get()
                    && !ptr_active_press.get()
                {
                    if let Some(v) = view_weak_press.upgrade() {
                        v.set_cursor_from_name(Some("pointer"));
                        ptr_active_press.set(true);
                    }
                }

                // Markdown Formatting Shortcuts (`Ctrl+B`, `Ctrl+I`, `Ctrl+U`, `Ctrl+Shift+X`, etc.)
                if let Some(cmd) = match_format_shortcut(key, state) {
                    ac_state_k.borrow_mut().is_open = false;
                    ac_pop_k.popdown();
                    apply_format_to_buffer(buf_k.upcast_ref::<gtk::TextBuffer>(), cmd);
                    return glib::Propagation::Stop;
                }

                let mut should_rebuild_rows = false;
                let mut chosen: Option<(usize, usize, String)> = None;

                {
                    let mut st = ac_state_k.borrow_mut();
                    if !st.is_open || st.candidates.is_empty() {
                        return glib::Propagation::Proceed;
                    }

                    match key {
                        gdk::Key::Down => {
                            st.selected_idx = (st.selected_idx + 1) % st.candidates.len();
                            should_rebuild_rows = true;
                        }
                        gdk::Key::Up => {
                            if st.selected_idx == 0 {
                                st.selected_idx = st.candidates.len() - 1;
                            } else {
                                st.selected_idx -= 1;
                            }
                            should_rebuild_rows = true;
                        }
                        gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::Tab => {
                            if let Some(cand) = st.candidates.get(st.selected_idx) {
                                chosen = Some((
                                    st.open_char_offset,
                                    st.cursor_char_offset,
                                    cand.title.clone(),
                                ));
                            }
                            st.is_open = false;
                        }
                        gdk::Key::Escape => {
                            st.is_open = false;
                            ac_pop_k.popdown();
                            return glib::Propagation::Stop;
                        }
                        _ => return glib::Propagation::Proceed,
                    }
                }

                if let Some((open_ch, cur_ch, title)) = chosen {
                    ac_pop_k.popdown();
                    complete_wikilink_in_buffer(
                        buf_k.upcast_ref::<gtk::TextBuffer>(),
                        open_ch,
                        cur_ch,
                        &title,
                    );
                    return glib::Propagation::Stop;
                }

                if should_rebuild_rows {
                    rebuild_autocomplete_rows(
                        &ac_box_k,
                        &ac_state_k,
                        &ac_pop_k,
                        buf_k.upcast_ref::<gtk::TextBuffer>(),
                    );
                    return glib::Propagation::Stop;
                }

                glib::Propagation::Proceed
            });

            let view_weak_rel = view.downgrade();
            let ptr_active_rel = pointer_cursor_active.clone();
            key_ctrl.connect_key_released(move |_, key, _, _| {
                if matches!(key, gdk::Key::Control_L | gdk::Key::Control_R) && ptr_active_rel.get()
                {
                    if let Some(v) = view_weak_rel.upgrade() {
                        v.set_cursor_from_name(Some("text"));
                        ptr_active_rel.set(false);
                    }
                }
            });

            view.add_controller(key_ctrl);
        }

        // 3. Ctrl + Click (open or create note) & Ctrl + Shift + Click (open or create in Split View)
        {
            let click_ctrl = gtk::GestureClick::new();
            let view_weak = view.downgrade();
            let buf_c = buffer.clone();
            let idx_c = vault_index.clone();
            let nav_c = on_navigate.clone();

            click_ctrl.connect_pressed(move |gesture, _n_press, wx, wy| {
                let mods = gesture.current_event_state();
                if !mods.contains(gdk::ModifierType::CONTROL_MASK) {
                    return;
                }
                let Some(v) = view_weak.upgrade() else {
                    return;
                };
                let (bx, by) =
                    v.window_to_buffer_coords(gtk::TextWindowType::Widget, wx as i32, wy as i32);
                let Some(iter) = v.iter_at_location(bx, by) else {
                    return;
                };
                let char_off = iter.offset().max(0) as usize;
                let full = buf_c.text(&buf_c.start_iter(), &buf_c.end_iter(), false);
                if let Some(wl) = wikilink_at_char_offset(&full, char_off) {
                    let clean_target = wl.target.trim().to_string();
                    if clean_target.is_empty() {
                        return;
                    }
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                    let open_in_split = mods.contains(gdk::ModifierType::SHIFT_MASK);

                    let resolved_path = idx_c
                        .borrow()
                        .as_ref()
                        .and_then(|idx| idx.resolve_hover_preview(&clean_target).ok().flatten())
                        .map(|card| card.path);

                    if let Some(path) = resolved_path {
                        if open_in_split {
                            nav_c(WikiLinkNavAction::OpenInSplitView(path));
                        } else {
                            nav_c(WikiLinkNavAction::OpenPrimary(path));
                        }
                    } else {
                        nav_c(WikiLinkNavAction::CreateAndOpen {
                            target: clean_target,
                            open_in_split,
                        });
                    }
                }
            });
            view.add_controller(click_ctrl);
        }

        // 4. Subtle non-intrusive pointer cursor when holding Ctrl over `[[WikiLinks]]` (no hover dialogs!)
        {
            let motion = gtk::EventControllerMotion::new();
            let view_weak = view.downgrade();
            let buf_m = buffer.clone();
            let hovering_wl = hovering_wikilink.clone();
            let ptr_active = pointer_cursor_active.clone();

            motion.connect_motion(move |ctrl, wx, wy| {
                let Some(v) = view_weak.upgrade() else {
                    return;
                };
                let (bx, by) =
                    v.window_to_buffer_coords(gtk::TextWindowType::Widget, wx as i32, wy as i32);
                let over_link = if let Some(iter) = v.iter_at_location(bx, by) {
                    let char_off = iter.offset().max(0) as usize;
                    let full = buf_m.text(&buf_m.start_iter(), &buf_m.end_iter(), false);
                    wikilink_at_char_offset(&full, char_off).is_some()
                } else {
                    false
                };

                hovering_wl.set(over_link);
                let ctrl_held = ctrl
                    .current_event_state()
                    .contains(gdk::ModifierType::CONTROL_MASK);
                let want_pointer = over_link && ctrl_held;

                if want_pointer != ptr_active.get() {
                    v.set_cursor_from_name(Some(if want_pointer { "pointer" } else { "text" }));
                    ptr_active.set(want_pointer);
                }
            });

            let view_weak_leave = view.downgrade();
            let hovering_wl_leave = hovering_wikilink;
            let ptr_active_leave = pointer_cursor_active;
            motion.connect_leave(move |_| {
                hovering_wl_leave.set(false);
                if ptr_active_leave.get() {
                    if let Some(v) = view_weak_leave.upgrade() {
                        v.set_cursor_from_name(Some("text"));
                        ptr_active_leave.set(false);
                    }
                }
            });

            view.add_controller(motion);
        }

        let changed_signal = {
            let prefs = prefs.clone();
            let last_inserted_punct = last_inserted_punct.clone();
            let mutating_internal = mutating_internal.clone();
            let dim_tag = dim_tag.clone();
            let lp_tags = lp_tags.clone();
            let cached_spans = cached_spans.clone();
            let vault_index = vault_index.clone();
            let ac_state = ac_state.clone();
            let ac_pop = autocomplete_popover.clone();
            let ac_box = ac_list_box.clone();
            let view_weak = view.downgrade();

            buffer.connect_changed(move |buf| {
                if mutating_internal.get() {
                    return;
                }

                let current_prefs = prefs.get();
                if current_prefs.smart_typography {
                    if let Some(punct) = last_inserted_punct.borrow_mut().take() {
                        let full = buf.text(&buf.start_iter(), &buf.end_iter(), false);
                        let cursor_iter = buf.iter_at_mark(&buf.get_insert());
                        let prefix = buf.text(&buf.start_iter(), &cursor_iter, false);

                        if let Some(rep) =
                            evaluate_smart_typography(&full, prefix.len(), &punct)
                        {
                            mutating_internal.set(true);
                            let mut end_it = buf.iter_at_mark(&buf.get_insert());
                            let mut start_it = end_it;
                            start_it.backward_chars(rep.delete_chars_before_cursor as i32);

                            buf.begin_user_action();
                            buf.delete(&mut start_it, &mut end_it);
                            buf.insert(&mut start_it, rep.replacement);
                            buf.end_user_action();
                            mutating_internal.set(false);
                        }
                    }
                } else {
                    *last_inserted_punct.borrow_mut() = None;
                }

                let final_text = buf.text(&buf.start_iter(), &buf.end_iter(), false);
                let text_buf = buf.upcast_ref::<gtk::TextBuffer>();

                // Recompute Hybrid Live-Preview spans from `pulldown-cmark`
                if current_prefs.live_preview {
                    let spans = compute_live_preview_spans(&final_text);
                    apply_live_preview_tags(text_buf, &lp_tags, &spans);
                    *cached_spans.borrow_mut() = spans;
                }

                if current_prefs.focus_mode {
                    apply_focus_mode_tags(text_buf, &dim_tag);
                }

                // Trigger `[[WikiLinks]]` Autocomplete when typing `[[...`
                if let Some(v) = view_weak.upgrade() {
                    update_wikilink_autocomplete(
                        &v,
                        text_buf,
                        &final_text,
                        &vault_index,
                        &ac_state,
                        &ac_pop,
                        &ac_box,
                    );

                    if current_prefs.typewriter_scrolling && !compact_scrivenings {
                        schedule_typewriter_scroll(&v, text_buf);
                    }
                }

                on_user_edit(final_text.to_string());
            })
        };

        // Re-evaluate active-line syntax reveal, Focus Mode, & Typewriter Scrolling on cursor move
        {
            let prefs = prefs.clone();
            let mutating_internal = mutating_internal.clone();
            let dim_tag = dim_tag.clone();
            let lp_tags = lp_tags.clone();
            let cached_spans = cached_spans.clone();
            let ac_state = ac_state.clone();
            let ac_pop = autocomplete_popover.clone();
            let view_weak = view.downgrade();

            buffer.connect_cursor_position_notify(move |buf| {
                if mutating_internal.get() {
                    return;
                }
                let text_buf = buf.upcast_ref::<gtk::TextBuffer>();
                let current_prefs = prefs.get();

                if current_prefs.live_preview {
                    let spans = cached_spans.borrow();
                    refresh_syntax_visibility_for_cursor_line(text_buf, &lp_tags, &spans);
                }

                if current_prefs.focus_mode {
                    apply_focus_mode_tags(text_buf, &dim_tag);
                }

                // Close autocomplete if cursor stepped outside the `[open..cursor]` span
                {
                    let cur_off = buf.iter_at_mark(&buf.get_insert()).offset().max(0) as usize;
                    let mut st = ac_state.borrow_mut();
                    if st.is_open && cur_off < st.open_char_offset + 2 {
                        st.is_open = false;
                        ac_pop.popdown();
                    }
                }

                if current_prefs.typewriter_scrolling && !compact_scrivenings {
                    if let Some(v) = view_weak.upgrade() {
                        schedule_typewriter_scroll(&v, text_buf);
                    }
                }
            });
        }

        let editor = Self {
            view,
            buffer,
            dim_tag,
            lp_tags,
            cached_spans,
            vault_index,
            autocomplete_popover,
            prefs,
            compact_scrivenings,
            changed_signal,
        };
        editor.apply_prefs(initial_prefs);
        editor
    }

    /// Attaches the active Vault's SQLite `VaultIndex` for `[[WikiLink]]` Autocomplete & `Ctrl+Click`.
    pub fn set_vault_index(&self, index: Option<VaultIndex>) {
        *self.vault_index.borrow_mut() = index;
    }

    /// Loads document text from disk without triggering user-edit dirty flags or polluting Undo history.
    pub fn load_text(&self, content: &str) {
        self.autocomplete_popover.popdown();

        self.buffer.block_signal(&self.changed_signal);
        self.buffer.begin_irreversible_action();
        self.buffer.set_text(content);
        self.buffer.end_irreversible_action();

        // Place cursor right after YAML frontmatter if present so Live-Preview hides raw YAML cleanly!
        let (_, body) = loom_core::split_frontmatter(content);
        let body_start_chars = content[..content.len().saturating_sub(body.len())]
            .chars()
            .count() as i32;
        let initial_iter = self.buffer.iter_at_offset(body_start_chars);
        self.buffer.place_cursor(&initial_iter);

        let text_buf = self.buffer.upcast_ref::<gtk::TextBuffer>();
        let current_prefs = self.prefs.get();
        if current_prefs.live_preview {
            let spans = compute_live_preview_spans(content);
            apply_live_preview_tags(text_buf, &self.lp_tags, &spans);
            *self.cached_spans.borrow_mut() = spans;
        } else {
            self.lp_tags.clear_all(text_buf);
            self.cached_spans.borrow_mut().clear();
        }

        if current_prefs.focus_mode {
            apply_focus_mode_tags(text_buf, &self.dim_tag);
        }
        self.buffer.unblock_signal(&self.changed_signal);
    }

    /// Replaces buffer text while preserving approximate cursor line (used when Inspector/Properties UI mutates YAML).
    pub fn sync_text_preserving_cursor(&self, content: &str) {
        let old_cursor = self.buffer.iter_at_mark(&self.buffer.get_insert());
        let old_line = old_cursor.line();
        let old_line_offset = old_cursor.line_offset();

        self.buffer.block_signal(&self.changed_signal);
        self.buffer.set_text(content);

        if let Some(mut restored) = self.buffer.iter_at_line(old_line) {
            let chars_in_line = restored.chars_in_line().saturating_sub(1).max(0);
            restored.set_line_offset(old_line_offset.min(chars_in_line));
            self.buffer.place_cursor(&restored);
        }

        let text_buf = self.buffer.upcast_ref::<gtk::TextBuffer>();
        let current_prefs = self.prefs.get();
        if current_prefs.live_preview {
            let spans = compute_live_preview_spans(content);
            apply_live_preview_tags(text_buf, &self.lp_tags, &spans);
            *self.cached_spans.borrow_mut() = spans;
        }
        if current_prefs.focus_mode {
            apply_focus_mode_tags(text_buf, &self.dim_tag);
        }
        self.buffer.unblock_signal(&self.changed_signal);
    }

    /// Reads the full UTF-8 content currently inside the editor buffer.
    pub fn current_text(&self) -> String {
        let start = self.buffer.start_iter();
        let end = self.buffer.end_iter();
        self.buffer.text(&start, &end, false).to_string()
    }

    pub fn grab_editor_focus(&self) {
        self.view.grab_focus();
    }

    /// Updates Hybrid Live-Preview, Focus Mode, Typewriter Scrolling, Smart Typography, and Color Scheme.
    pub fn apply_prefs(&self, new_prefs: EditorPrefs) {
        self.prefs.set(new_prefs);

        // 1. Color scheme for GtkSourceView syntax highlighting
        let manager = sourceview5::StyleSchemeManager::default();
        let candidates: &[&str] = if new_prefs.is_dark {
            &["Adwaita-dark", "oblivion", "solarized-dark"]
        } else if new_prefs.is_sepia {
            &["solarized-light", "Adwaita", "classic"]
        } else {
            &["Adwaita", "classic", "solarized-light"]
        };

        for scheme_id in candidates {
            if let Some(scheme) = manager.scheme(scheme_id) {
                self.buffer.set_style_scheme(Some(&scheme));
                break;
            }
        }

        // 2. Hybrid Live-Preview vs Pure Source Mode
        self.lp_tags.update_theme_colors(new_prefs.is_dark);
        let text_buf = self.buffer.upcast_ref::<gtk::TextBuffer>();
        if new_prefs.live_preview {
            let raw = self.current_text();
            let spans = compute_live_preview_spans(&raw);
            apply_live_preview_tags(text_buf, &self.lp_tags, &spans);
            *self.cached_spans.borrow_mut() = spans;
        } else {
            self.lp_tags.clear_all(text_buf);
            self.cached_spans.borrow_mut().clear();
        }

        // 3. Focus Mode dimming tag color & apply/clear
        let rgba = dim_color_for(new_prefs.is_dark, new_prefs.is_sepia);
        self.dim_tag.set_foreground_rgba(Some(&rgba));
        if new_prefs.focus_mode {
            apply_focus_mode_tags(text_buf, &self.dim_tag);
        } else {
            text_buf.remove_tag(&self.dim_tag, &text_buf.start_iter(), &text_buf.end_iter());
        }

        // 4. Paragraph & wrapped-line vertical rhythm
        let wrap_px = (new_prefs.line_spacing_px as i32).clamp(0, 24);
        self.view.set_pixels_inside_wrap(wrap_px);
        self.view.set_pixels_below_lines((wrap_px * 2).max(6));

        // 5. Typewriter vertical margins & centering
        if !self.compact_scrivenings {
            if new_prefs.typewriter_scrolling {
                self.view.set_top_margin(TYPEWRITER_VERTICAL_MARGIN);
                self.view.set_bottom_margin(TYPEWRITER_VERTICAL_MARGIN);
                schedule_typewriter_scroll(&self.view, text_buf);
            } else {
                self.view.set_top_margin(NORMAL_TOP_MARGIN);
                self.view.set_bottom_margin(NORMAL_BOTTOM_MARGIN);
                // Agar menyalakan Typewriter lagi langsung memusatkan baris aktif,
                // bukan dianggap "sudah pernah dipusatkan".
                forget_typewriter_offset(&self.view);
            }
        }
    }
}

fn apply_live_preview_tags(
    buf: &gtk::TextBuffer,
    tags: &LivePreviewTags,
    spans: &[LivePreviewSpan],
) {
    tags.clear_all(buf);
    let cursor_line = buf.iter_at_mark(&buf.get_insert()).line().max(0) as usize;

    for span in spans {
        let s_it = buf.iter_at_offset(span.start_char as i32);
        let e_it = buf.iter_at_offset(span.end_char as i32);

        match span.kind {
            LivePreviewKind::FrontmatterBlock => {
                let cursor_on_span = cursor_line >= span.start_line && cursor_line <= span.end_line;
                if !cursor_on_span {
                    buf.apply_tag(&tags.frontmatter_hidden, &s_it, &e_it);
                }
            }
            LivePreviewKind::SyntaxMarker => {
                // Reveal raw Markdown syntax markers when the cursor sits inside that span's line(s)!
                let cursor_on_span = cursor_line >= span.start_line && cursor_line <= span.end_line;
                if !cursor_on_span {
                    buf.apply_tag(&tags.syntax_hidden, &s_it, &e_it);
                }
            }
            LivePreviewKind::Heading1 => buf.apply_tag(&tags.h1, &s_it, &e_it),
            LivePreviewKind::Heading2 => buf.apply_tag(&tags.h2, &s_it, &e_it),
            LivePreviewKind::Heading3 => buf.apply_tag(&tags.h3, &s_it, &e_it),
            LivePreviewKind::Strong => buf.apply_tag(&tags.bold, &s_it, &e_it),
            LivePreviewKind::Emphasis => buf.apply_tag(&tags.italic, &s_it, &e_it),
            LivePreviewKind::Underline => buf.apply_tag(&tags.underline, &s_it, &e_it),
            LivePreviewKind::Strikethrough => buf.apply_tag(&tags.strike, &s_it, &e_it),
            LivePreviewKind::InlineCode => buf.apply_tag(&tags.code, &s_it, &e_it),
            LivePreviewKind::BlockQuote => buf.apply_tag(&tags.quote, &s_it, &e_it),
            LivePreviewKind::WikiLinkText => buf.apply_tag(&tags.wikilink, &s_it, &e_it),
            LivePreviewKind::Hashtag => buf.apply_tag(&tags.hashtag, &s_it, &e_it),
        }
    }
}

fn refresh_syntax_visibility_for_cursor_line(
    buf: &gtk::TextBuffer,
    tags: &LivePreviewTags,
    spans: &[LivePreviewSpan],
) {
    let start = buf.start_iter();
    let end = buf.end_iter();
    buf.remove_tag(&tags.syntax_hidden, &start, &end);
    buf.remove_tag(&tags.frontmatter_hidden, &start, &end);
    let cursor_line = buf.iter_at_mark(&buf.get_insert()).line().max(0) as usize;

    for span in spans {
        match span.kind {
            LivePreviewKind::FrontmatterBlock => {
                let cursor_on_span = cursor_line >= span.start_line && cursor_line <= span.end_line;
                if !cursor_on_span {
                    let s_it = buf.iter_at_offset(span.start_char as i32);
                    let e_it = buf.iter_at_offset(span.end_char as i32);
                    buf.apply_tag(&tags.frontmatter_hidden, &s_it, &e_it);
                }
            }
            LivePreviewKind::SyntaxMarker => {
                let cursor_on_span = cursor_line >= span.start_line && cursor_line <= span.end_line;
                if !cursor_on_span {
                    let s_it = buf.iter_at_offset(span.start_char as i32);
                    let e_it = buf.iter_at_offset(span.end_char as i32);
                    buf.apply_tag(&tags.syntax_hidden, &s_it, &e_it);
                }
            }
            _ => {}
        }
    }
}

fn update_wikilink_autocomplete(
    view: &sourceview5::View,
    buf: &gtk::TextBuffer,
    full_text: &str,
    vault_index: &Rc<RefCell<Option<VaultIndex>>>,
    ac_state: &Rc<RefCell<AutocompleteState>>,
    ac_pop: &gtk::Popover,
    ac_box: &gtk::Box,
) {
    let cursor_iter = buf.iter_at_mark(&buf.get_insert());
    let prefix = buf.text(&buf.start_iter(), &cursor_iter, false);

    let Some(open_q) = detect_open_wikilink_query(full_text, prefix.len()) else {
        ac_state.borrow_mut().is_open = false;
        ac_pop.popdown();
        return;
    };

    let candidates = vault_index
        .borrow()
        .as_ref()
        .and_then(|idx| idx.autocomplete_candidates(&open_q.query, 8).ok())
        .unwrap_or_default();

    if candidates.is_empty() {
        ac_state.borrow_mut().is_open = false;
        ac_pop.popdown();
        return;
    }

    {
        let mut st = ac_state.borrow_mut();
        st.is_open = true;
        st.open_char_offset = open_q.open_char_offset;
        st.cursor_char_offset = open_q.cursor_char_offset;
        st.candidates = candidates;
        st.selected_idx = 0;
    }

    rebuild_autocomplete_rows(ac_box, ac_state, ac_pop, buf);

    let loc = view.iter_location(&cursor_iter);
    let (px, py) = view.buffer_to_window_coords(
        gtk::TextWindowType::Widget,
        loc.x(),
        loc.y() + loc.height(),
    );
    let rect = gdk::Rectangle::new(px, py, 16, 4);
    ac_pop.set_pointing_to(Some(&rect));
    ac_pop.popup();
}

fn rebuild_autocomplete_rows(
    ac_box: &gtk::Box,
    ac_state: &Rc<RefCell<AutocompleteState>>,
    ac_pop: &gtk::Popover,
    buf: &gtk::TextBuffer,
) {
    while let Some(child) = ac_box.first_child() {
        ac_box.remove(&child);
    }

    let st_snapshot = {
        let st = ac_state.borrow();
        (
            st.open_char_offset,
            st.cursor_char_offset,
            st.selected_idx,
            st.candidates.clone(),
        )
    };

    for (idx, cand) in st_snapshot.3.iter().enumerate() {
        let btn = gtk::Button::new();
        btn.add_css_class("flat");
        if idx == st_snapshot.2 {
            btn.add_css_class("binder-row-active");
        }

        let row = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let icon_name = if cand.is_worldbuilding {
            "user-bookmarks-symbolic"
        } else {
            "document-text-symbolic"
        };
        let icon_img = gtk::Image::from_icon_name(icon_name);
        icon_img.set_pixel_size(13);
        icon_img.set_opacity(0.62);
        let title_lbl = gtk::Label::new(Some(&cand.title));
        title_lbl.set_hexpand(true);
        title_lbl.set_halign(gtk::Align::Start);
        title_lbl.set_ellipsize(pango::EllipsizeMode::End);

        let grp_lbl = gtk::Label::new(Some(&humanize_group_name(&cand.group)));
        grp_lbl.add_css_class("word-pill");
        top.append(&icon_img);
        top.append(&title_lbl);
        top.append(&grp_lbl);
        row.append(&top);

        if let Some(syn) = &cand.synopsis {
            let syn_lbl = gtk::Label::new(Some(syn));
            syn_lbl.set_halign(gtk::Align::Start);
            syn_lbl.set_ellipsize(pango::EllipsizeMode::End);
            syn_lbl.add_css_class("inspector-stat-label");
            row.append(&syn_lbl);
        }

        btn.set_child(Some(&row));

        let title_chosen = cand.title.clone();
        let open_ch = st_snapshot.0;
        let cur_ch = st_snapshot.1;
        let pop_weak = ac_pop.downgrade();
        let state_cl = ac_state.clone();
        let buf_cl = buf.clone();

        btn.connect_clicked(move |_| {
            state_cl.borrow_mut().is_open = false;
            if let Some(p) = pop_weak.upgrade() {
                p.popdown();
            }
            complete_wikilink_in_buffer(&buf_cl, open_ch, cur_ch, &title_chosen);
        });

        ac_box.append(&btn);
    }
}

fn complete_wikilink_in_buffer(
    buf: &gtk::TextBuffer,
    open_char_offset: usize,
    cursor_char_offset: usize,
    chosen_title: &str,
) {
    let mut start_it = buf.iter_at_offset(open_char_offset as i32);
    let mut end_it = buf.iter_at_offset(cursor_char_offset as i32);
    let inserted = format!("[[{chosen_title}]]");

    buf.begin_user_action();
    buf.delete(&mut start_it, &mut end_it);
    buf.insert(&mut start_it, &inserted);
    buf.end_user_action();
}

fn match_format_shortcut(key: gdk::Key, state: gdk::ModifierType) -> Option<FormatCommand> {
    let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
    let alt = state.contains(gdk::ModifierType::ALT_MASK);
    let super_mod = state.contains(gdk::ModifierType::SUPER_MASK);
    let shift = state.contains(gdk::ModifierType::SHIFT_MASK);

    if !ctrl || alt || super_mod {
        return None;
    }

    match (key, shift) {
        (gdk::Key::b | gdk::Key::B, false) => Some(FormatCommand::Bold),
        (gdk::Key::i | gdk::Key::I, false) => Some(FormatCommand::Italic),
        (gdk::Key::u | gdk::Key::U, false) => Some(FormatCommand::Underline),
        (gdk::Key::x | gdk::Key::X, true) => Some(FormatCommand::Strikethrough),
        (gdk::Key::e | gdk::Key::E | gdk::Key::grave, false) => Some(FormatCommand::InlineCode),
        (gdk::Key::l | gdk::Key::L, false) => Some(FormatCommand::WikiLink),
        (gdk::Key::_1 | gdk::Key::KP_1, false) => Some(FormatCommand::Heading(1)),
        (gdk::Key::_2 | gdk::Key::KP_2, false) => Some(FormatCommand::Heading(2)),
        (gdk::Key::_3 | gdk::Key::KP_3, false) => Some(FormatCommand::Heading(3)),
        (gdk::Key::_0 | gdk::Key::KP_0, false) => Some(FormatCommand::Heading(0)),
        (gdk::Key::q | gdk::Key::Q | gdk::Key::period, true) | (gdk::Key::greater, _) => {
            Some(FormatCommand::BlockQuote)
        }
        (gdk::Key::_8, true) | (gdk::Key::asterisk, _) => Some(FormatCommand::BulletList),
        (gdk::Key::_7, true) | (gdk::Key::ampersand, _) => Some(FormatCommand::NumberedList),
        (gdk::Key::minus, true) | (gdk::Key::underscore, _) => Some(FormatCommand::SceneBreak),
        _ => None,
    }
}

fn apply_format_to_buffer(buf: &gtk::TextBuffer, cmd: FormatCommand) {
    let full = buf.text(&buf.start_iter(), &buf.end_iter(), false);
    let (sel_start, sel_end) = match buf.selection_bounds() {
        Some((s, e)) => (s.offset().max(0) as usize, e.offset().max(0) as usize),
        None => {
            let off = buf.iter_at_mark(&buf.get_insert()).offset().max(0) as usize;
            (off, off)
        }
    };

    if let Some(edit) = apply_format_command(&full, sel_start, sel_end, cmd) {
        let mut s_it = buf.iter_at_offset(edit.replace_start_char as i32);
        let mut e_it = buf.iter_at_offset(edit.replace_end_char as i32);

        buf.begin_user_action();
        buf.delete(&mut s_it, &mut e_it);
        buf.insert(&mut s_it, &edit.replacement);
        let new_s = buf.iter_at_offset(edit.new_sel_start_char as i32);
        let new_e = buf.iter_at_offset(edit.new_sel_end_char as i32);
        buf.select_range(&new_s, &new_e);
        buf.end_user_action();
    }
}

fn dim_color_for(is_dark: bool, is_sepia: bool) -> gdk::RGBA {
    if is_dark {
        gdk::RGBA::new(0.68, 0.68, 0.72, 0.36)
    } else if is_sepia {
        gdk::RGBA::new(0.38, 0.31, 0.23, 0.38)
    } else {
        gdk::RGBA::new(0.40, 0.40, 0.43, 0.38)
    }
}

fn apply_focus_mode_tags(buf: &gtk::TextBuffer, dim_tag: &gtk::TextTag) {
    let start = buf.start_iter();
    let end = buf.end_iter();
    buf.remove_tag(dim_tag, &start, &end);

    let full = buf.text(&start, &end, false);
    if full.is_empty() {
        return;
    }

    let lines: Vec<&str> = full.split('\n').collect();
    let cursor = buf.iter_at_mark(&buf.get_insert());
    let cur_line = (cursor.line().max(0) as usize).min(lines.len().saturating_sub(1));

    let mut para_start = cur_line;
    while para_start > 0 && !lines[para_start - 1].trim().is_empty() {
        para_start -= 1;
    }

    let mut para_end = cur_line;
    while para_end + 1 < lines.len() && !lines[para_end + 1].trim().is_empty() {
        para_end += 1;
    }

    if para_start > 0 {
        if let Some(before_end) = buf.iter_at_line(para_start as i32) {
            buf.apply_tag(dim_tag, &start, &before_end);
        }
    }

    if para_end + 1 < lines.len() {
        if let Some(after_start) = buf.iter_at_line((para_end + 1) as i32) {
            buf.apply_tag(dim_tag, &after_start, &end);
        }
    }
}

// Baris terakhir yang sudah dipusatkan tiap view, dipakai untuk membuang
// permintaan gulir yang berlebihan. (Komentar biasa: doc comment tidak
// berlaku untuk invokasi macro `thread_local!`.)
thread_local! {
    static LAST_TYPEWRITER_OFFSET: RefCell<HashMap<usize, i32>> = RefCell::new(HashMap::new());
}

fn schedule_typewriter_scroll(view: &sourceview5::View, buf: &gtk::TextBuffer) {
    // `connect_changed` dan `connect_cursor_position_notify` sama-sama memanggil
    // fungsi ini untuk satu ketikan. Memusatkan ulang baris yang sama hanya
    // memicu animasi/gulir berulang tanpa hasil visual baru, jadi dibuang di sini
    // (sebelum idle callback dibuat).
    let offset = buffer_cursor_offset(buf);
    let view_id = view.as_ptr() as usize;
    if LAST_TYPEWRITER_OFFSET.with(|m| m.borrow().get(&view_id).copied()) == Some(offset) {
        return;
    }
    LAST_TYPEWRITER_OFFSET.with(|m| {
        m.borrow_mut().insert(view_id, offset);
    });

    let view_weak = view.downgrade();
    let mark = buf.get_insert();
    glib::idle_add_local_once(move || {
        if let Some(v) = view_weak.upgrade() {
            v.scroll_to_mark(&mark, 0.0, TYPEWRITER_SCROLL_ANIMATED, 0.0, 0.0);
        }
    });
}

/// Offset karakter (bukan byte) dari titik sisip.
fn buffer_cursor_offset(buf: &gtk::TextBuffer) -> i32 {
    buf.iter_at_mark(&buf.get_insert()).offset()
}

/// Lupakan offset terakhir untuk view ini (dipanggil saat Typewriter dimatikan
/// atau editor dibuang), supaya permintaan gulir berikutnya tidak terbuang.
fn forget_typewriter_offset(view: &sourceview5::View) {
    let view_id = view.as_ptr() as usize;
    LAST_TYPEWRITER_OFFSET.with(|m| {
        m.borrow_mut().remove(&view_id);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Logika dedupe yang dipakai `schedule_typewriter_scroll`, diuji tanpa GTK
    /// supaya perilakunya terkunci walau jendela tidak tersedia.
    fn should_scroll(view_id: usize, offset: i32) -> bool {
        let last = LAST_TYPEWRITER_OFFSET.with(|m| m.borrow().get(&view_id).copied());
        if last == Some(offset) {
            return false;
        }
        LAST_TYPEWRITER_OFFSET.with(|m| {
            m.borrow_mut().insert(view_id, offset);
        });
        true
    }

    #[test]
    fn typewriter_dedupe_skips_repeated_cursor_offset() {
        let view_id = 4242;
        forget_typewriter_offset_for_test(view_id);

        assert!(should_scroll(view_id, 100), "permintaan pertama harus jalan");
        assert!(
            !should_scroll(view_id, 100),
            "offset sama tidak boleh memicu gulir kedua (penyebab warning frame)"
        );
        assert!(should_scroll(view_id, 101), "baris baru harus tetap dipusatkan");
        assert!(should_scroll(view_id, 100), "kembali ke baris lama harus jalan");

        forget_typewriter_offset_for_test(view_id);
        assert!(should_scroll(view_id, 100), "setelah lupa, harus jalan lagi");
        forget_typewriter_offset_for_test(view_id);
    }

    #[test]
    fn typewriter_dedupe_is_per_view() {
        forget_typewriter_offset_for_test(5001);
        forget_typewriter_offset_for_test(5002);

        assert!(should_scroll(5001, 10));
        assert!(should_scroll(5002, 10), "view lain punya state sendiri");

        forget_typewriter_offset_for_test(5001);
        forget_typewriter_offset_for_test(5002);
    }

    fn forget_typewriter_offset_for_test(view_id: usize) {
        LAST_TYPEWRITER_OFFSET.with(|m| {
            m.borrow_mut().remove(&view_id);
        });
    }

    #[test]
    fn sample_vault_live_preview_layout_and_hit_testing_never_aborts() {
        if gtk::init().is_err() {
            // Headless environment without X11/Wayland display server; CI runs under `xvfb-run -a`.
            return;
        }

        let editor = MarkdownEditor::new(|_| {}, |_| {});
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_child(Some(&editor.view));

        let win = gtk::Window::builder()
            .default_width(960)
            .default_height(720)
            .child(&scroller)
            .build();
        win.present();

        let vault_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/sample-vault");
        let vault = loom_core::Vault::open(&vault_root).expect("open sample vault");
        editor.set_vault_index(Some(vault.index.clone()));

        let ctx = glib::MainContext::default();

        for entry in &vault.entries {
            let content = loom_core::read_text_file(&entry.path).expect("read markdown entry");
            editor.load_text(&content);

            // Let GtkSourceView syntax highlighting and GtkTextLayout / PangoLayout settle.
            for _ in 0..40 {
                if !ctx.iteration(false) {
                    break;
                }
            }

            // Sweep hit-testing across every Y coordinate (including `pixels_below_lines` gaps and
            // below the last paragraph, which previously triggered GTK's invisible-byte-index bug).
            for by in (-20..1400).step_by(3) {
                for bx in [0, 48, 220, 520] {
                    let _ = editor.view.iter_at_location(bx, by);
                }
            }

            // Sweep cursor across every line in the buffer to test active-line syntax/YAML reveal.
            let line_count = editor.buffer.line_count();
            for line in 0..line_count {
                if let Some(it) = editor.buffer.iter_at_line(line) {
                    editor.buffer.place_cursor(&it);
                    let _ = editor.view.iter_location(&it);
                }
            }

            while ctx.iteration(false) {}
        }

        // Exercise live GTK4 buffer formatting commands (Bold, Italic, Underline, Strikethrough)
        editor.load_text("Lonceng berbunyi pelan.\nBaris kedua.");
        let tb = editor.buffer.upcast_ref::<gtk::TextBuffer>();
        let s = tb.iter_at_offset(8);
        let e = tb.iter_at_offset(16);
        tb.select_range(&s, &e);
        apply_format_to_buffer(tb, FormatCommand::Bold);
        assert_eq!(editor.current_text(), "Lonceng **berbunyi** pelan.\nBaris kedua.");

        apply_format_to_buffer(tb, FormatCommand::Italic);
        assert_eq!(editor.current_text(), "Lonceng ***berbunyi*** pelan.\nBaris kedua.");

        apply_format_to_buffer(tb, FormatCommand::Bold);
        apply_format_to_buffer(tb, FormatCommand::Italic);
        apply_format_to_buffer(tb, FormatCommand::Underline);
        assert_eq!(
            editor.current_text(),
            "Lonceng <u>berbunyi</u> pelan.\nBaris kedua."
        );

        // Move cursor to line 1 so Hybrid Live-Preview collapses `<u>` & `</u>` and verify layout!
        if let Some(line1) = editor.buffer.iter_at_line(1) {
            editor.buffer.place_cursor(&line1);
        }
        for _ in 0..20 {
            if !ctx.iteration(false) {
                break;
            }
        }
        for by in (0..220).step_by(5) {
            let _ = editor.view.iter_at_location(48, by);
        }

        win.close();
    }
}

