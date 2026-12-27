//! Settings › Composing › Templates › Edit: one template (`templates.rs`), with its account,
//! From, recipients, subject and text (`template_fields`).

use super::*;
use crate::template_fields::{Fields, NO_TEXT, VARIABLES, fields};
use gpui::Role;
use nimbra_core::settings::{Template, TemplateError};

/// The text editor's height.
const EDITOR_HEIGHT: f32 = 220.;

/// The page's state. Its fields save as they are typed.
pub(super) struct Page {
    /// The template shown, or None for Composing's own page.
    pub(super) editing: Option<String>,
    /// How far down Composing was, to go back to.
    pub(super) from_offset: gpui::Point<gpui::Pixels>,
    /// Why the last change was not kept.
    error: Option<SharedString>,
    pub(super) name: Entity<TextInput>,
    pub(super) to: Entity<TextInput>,
    cc: Entity<TextInput>,
    bcc: Entity<TextInput>,
    pub(super) subject: Entity<TextInput>,
    editor: Option<std::rc::Rc<crate::editor::EditorView>>,
    ready: bool,
    failed: bool,
    painted: bool,
    shown: bool,
    keys: bool,
    dark: Option<bool>,
    pub(super) focus: FocusHandle,
    /// The template the editor holds, and the session it was loaded as.
    pub(super) loaded: Option<String>,
    pub(super) session: u64,
    /// Where the account fields and the variables button are, for their lists.
    pub(super) account_anchor: ChoiceAnchor,
    pub(super) from_anchor: ChoiceAnchor,
    variables_anchor: ChoiceAnchor,
    /// Tab (false) or Shift-Tab (true) pressed in the editor, to be acted on as it is drawn.
    tab: Option<bool>,
    /// The formatting at the caret, and the editor's left edge (for the toolbar's menus).
    pub(super) format: [bool; 8],
    pub(super) editor_left: std::rc::Rc<std::cell::Cell<f32>>,
}

impl Page {
    pub(super) fn new(cx: &mut Context<SettingsWindow>) -> (Self, Vec<gpui::Subscription>) {
        let t = Theme::of(false);
        let mut subscriptions = Vec::new();
        let mut field = |cx: &mut Context<SettingsWindow>| {
            let input = cx.new(|cx| {
                let mut input = TextInput::translated(cx, SharedString::default, t.faint, t.violet);
                input.tab_moves_focus();
                input
            });
            subscriptions.push(cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Changed) {
                    this.template_fields_changed(cx);
                }
            }));
            input
        };
        let page = Self {
            editing: None,
            from_offset: Default::default(),
            error: None,
            name: field(cx),
            to: field(cx),
            cc: field(cx),
            bcc: field(cx),
            subject: {
                let subject = field(cx);
                subject.update(cx, |input, _| {
                    input.mark(crate::template_fields::marked_in_a_template)
                });
                subject
            },
            editor: None,
            ready: false,
            failed: false,
            painted: false,
            shown: false,
            keys: false,
            dark: None,
            focus: cx.focus_handle().tab_stop(true),
            loaded: None,
            session: 0,
            account_anchor: Default::default(),
            from_anchor: Default::default(),
            variables_anchor: Default::default(),
            tab: None,
            format: [false; 8],
            editor_left: Default::default(),
        };
        (page, subscriptions)
    }
}

fn variable_name(key: &str) -> SharedString {
    match key {
        "my_first_name" => t!("settings-templates-var-my-first-name"),
        "my_last_name" => t!("settings-templates-var-my-last-name"),
        "my_name" => t!("settings-templates-var-my-name"),
        "my_email" => t!("settings-templates-var-my-email"),
        "first_name" => t!("settings-templates-var-first-name"),
        "last_name" => t!("settings-templates-var-last-name"),
        "name" => t!("settings-templates-var-name"),
        "email" => t!("settings-templates-var-email"),
        "date" => t!("settings-templates-var-date"),
        "cursor" => t!("settings-templates-var-cursor"),
        _ => t!("settings-templates-var-custom"),
    }
}

impl SettingsWindow {
    fn template_button(
        &mut self,
        t: &Theme,
        id: impl Into<SharedString>,
        label: SharedString,
        cx: &mut Context<Self>,
        press: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let id: SharedString = id.into();
        button(t, ButtonKind::Secondary, &label, None)
            .id(id.clone())
            .a11y_button(label)
            .stop(self.stops.get(id, cx), t)
            .press_soft()
            .on_click(cx.listener(move |this, _, _, cx| {
                press(this, cx);
                cx.notify();
            }))
            .into_any_element()
    }

    fn template_field(
        &self,
        t: &Theme,
        label: SharedString,
        input: &Entity<TextInput>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        input.update(cx, |input, _| input.set_label(label.clone()));
        div()
            .flex()
            .flex_col()
            .gap(dp(6.))
            .px(dp(16.))
            .py(dp(10.))
            .child(
                div()
                    .pl(dp(4.))
                    .child(overline(crate::i18n::upper(&label), t.text3)),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .h(dp(40.))
                    .px(dp(12.))
                    .rounded(dp(10.))
                    .bg(t.hover)
                    .border_1()
                    .border_color(t.border)
                    .text_size(dp(14.))
                    .child(div().w_full().child(input.clone()))
                    .child(
                        self.stops
                            .reveal_for(&input.read(cx).focus_handle(cx), 10., t),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn template_form(
        &mut self,
        t: &Theme,
        shown: Template,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let fields = fields(&shown.id);
        let account = self.template_account(t, AccountPick::TemplateAccount, &fields, cx);
        let from = self.template_account(t, AccountPick::TemplateFrom, &fields, cx);
        let page = &self.templates;
        let [name, to, cc, bcc, subject] = [
            (t!("settings-templates-name"), page.name.clone()),
            (t!("settings-templates-to"), page.to.clone()),
            (t!("settings-templates-cc"), page.cc.clone()),
            (t!("settings-templates-bcc"), page.bcc.clone()),
            (t!("settings-templates-subject"), page.subject.clone()),
        ]
        .map(|(label, input)| self.template_field(t, label, &input, cx));
        let editor = self.templates.editor.clone();
        let drawn = editor.clone();
        let focus = self.templates.focus.clone();
        let left = self.templates.editor_left.clone();
        let body = div()
            .id("template-editor")
            .role(Role::Group)
            .aria_label(t!("settings-templates-body"))
            .key_context("Editor")
            .track_focus(&self.templates.focus)
            .relative()
            .child(self.stops.reveal_for(&self.templates.focus, 10., t))
            .h(dp(EDITOR_HEIGHT))
            .child(
                gpui::canvas(
                    move |bounds, window, _| {
                        let editor = editor.as_ref()?;
                        editor.set_scale(window.scale_factor());
                        // Inside the frame's rounded corners, as the signature's is.
                        let inset = SIG_EDITOR_INSET;
                        left.set(f32::from(bounds.origin.x) + inset);
                        editor.set_bounds(
                            f32::from(bounds.origin.x) + inset,
                            f32::from(bounds.origin.y) + inset,
                            f32::from(bounds.size.width) - 2. * inset,
                            f32::from(bounds.size.height) - 2. * inset,
                        );
                        editor.prepaint(window)
                    },
                    move |_, hitbox, window, cx| {
                        if let Some(editor) = &drawn {
                            editor.paint(hitbox, &focus, window, cx);
                        }
                    },
                )
                .size_full(),
            );
        let body = div()
            .flex()
            .flex_col()
            .gap(dp(8.))
            .px(dp(16.))
            .py(dp(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pl(dp(4.))
                    .child(overline(
                        crate::i18n::upper(&t!("settings-templates-body")),
                        t.text3,
                    ))
                    .child(self.template_variables_button(t, cx)),
            )
            .child(
                div()
                    .rounded(dp(10.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.raised)
                    .overflow_hidden()
                    .child(self.format_toolbar(t, Toolbar::Template, cx))
                    .child(body),
            )
            .into_any_element();
        let refused = self.templates.error.clone().map(|error| {
            div()
                .id("template-error")
                .role(Role::Status)
                .aria_live(gpui::Live::Polite)
                .aria_label(error.clone())
                .px(dp(4.))
                .child(meta(error, t.rose))
                .into_any_element()
        });
        let mut groups = vec![group(
            t,
            None,
            vec![name, account, from, to, cc, bcc, subject, body],
        )];
        groups.extend(refused);
        groups
    }

    pub(super) fn shown_template(&self, cx: &App) -> Option<Template> {
        let id = self.templates.editing.as_deref()?;
        self.owner.read(cx).settings.template(id).cloned()
    }

    /// The fields of the template shown.
    pub(super) fn shown_fields(&self) -> Option<Fields> {
        self.templates.editing.as_deref().map(fields)
    }

    /// Under the list of templates: a new one, opened to be written.
    pub(super) fn new_template_button(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let new = self.template_button(
            t,
            "new-template",
            t!("settings-templates-new"),
            cx,
            |this, cx| {
                let untitled = t!("compose-templates-untitled").to_string();
                let mut result = Err(TemplateError::Full);
                this.set(cx, |n| {
                    let taken = |name: &String| n.settings.template_named(name).is_some();
                    let mut names = std::iter::once(untitled.clone())
                        .chain((2..).map(|i| format!("{untitled} {i}")));
                    let name = names.find(|name| !taken(name)).unwrap_or_default();
                    result = n.settings.save_template(&name, &untitled, "", NO_TEXT);
                });
                match result {
                    Ok(id) => this.edit_template(&id, cx),
                    Err(error) => {
                        this.templates.error = Some(crate::app::templates::why_not(error));
                    }
                }
            },
        );
        let refused = self.templates.error.clone();
        div()
            .flex()
            .items_center()
            .gap(dp(12.))
            .child(new)
            .children(refused.map(|error| {
                div()
                    .id("template-error")
                    .role(Role::Status)
                    .aria_live(gpui::Live::Polite)
                    .aria_label(error.clone())
                    .child(meta(error, t.rose))
            }))
            .into_any_element()
    }

    /// A row's Edit.
    pub(super) fn edit_template_button(
        &mut self,
        t: &Theme,
        i: usize,
        id: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = id.to_string();
        self.template_button(
            t,
            format!("template-edit-{i}"),
            t!("settings-templates-edit"),
            cx,
            move |this, cx| this.edit_template(&id, cx),
        )
    }

    pub(in crate::app) fn edit_template(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(shown) = self.owner.read(cx).settings.template(id).cloned() else {
            return;
        };
        self.template_renaming = None;
        self.template_deleted = None;
        self.templates.error = None;
        self.templates.loaded = None;
        self.templates.editing = Some(shown.id);
        self.templates.from_offset = self.stops.scroll.offset();
        self.stops.scroll.set_offset(Default::default());
        let fields = fields(id);
        // `set` says nothing changed, so this saves nothing back.
        for (input, text) in [
            (&self.templates.name, shown.name),
            (&self.templates.to, fields.to.join(", ")),
            (&self.templates.cc, fields.cc.join(", ")),
            (&self.templates.bcc, fields.bcc.join(", ")),
            (&self.templates.subject, shown.subject),
        ] {
            input.update(cx, |input, cx| input.set(text, usize::MAX, cx));
        }
        cx.notify();
    }

    /// Keeps what the fields say, as it is typed.
    fn template_fields_changed(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = self.shown_template(cx) else {
            return;
        };
        let page = &self.templates;
        let [name, to, cc, bcc, subject] =
            [&page.name, &page.to, &page.cc, &page.bcc, &page.subject]
                .map(|input| input.read(cx).text());
        // A list half typed keeps what it had.
        let listed = |text: &str, was: Vec<String>| {
            if text.trim().is_empty() {
                Vec::new()
            } else {
                nimbra_core::mail::addresses(text).unwrap_or(was)
            }
        };
        let was = fields(&shown.id);
        let now = Fields {
            to: listed(&to, was.to),
            cc: listed(&cc, was.cc),
            bcc: listed(&bcc, was.bcc),
            account: was.account,
            from: was.from,
        };
        crate::template_fields::set(&shown.id, now);
        let mut result = Ok(());
        if name != shown.name || subject != shown.subject {
            self.set(cx, |n| {
                if !name.trim().is_empty() {
                    result = n.settings.rename_template(&shown.id, &name);
                }
            });
            self.keep_template(&subject, &shown.html, cx);
        }
        if let Err(error) = result {
            self.templates.error = Some(crate::app::templates::why_not(error));
        }
        cx.notify();
    }

    /// Keeps the subject and text of the template shown, or says why not.
    fn keep_template(&mut self, subject: &str, html: &str, cx: &mut Context<Self>) {
        let Some(shown) = self.shown_template(cx) else {
            return;
        };
        let mut result = Ok(String::new());
        self.set(cx, |n| {
            // Under the name it has, it takes its own place.
            result = n
                .settings
                .save_template(&shown.name, &shown.name, subject, html);
            if let Err(TemplateError::Empty) = result {
                result = n
                    .settings
                    .save_template(&shown.name, &shown.name, subject, NO_TEXT);
            }
        });
        self.templates.error = result.err().map(crate::app::templates::why_not);
    }

    pub(super) fn pick_for_template(
        &mut self,
        pick: AccountPick,
        picked: String,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.templates.editing.clone() else {
            return;
        };
        let picked = Some(picked).filter(|p| !p.is_empty());
        let mut kept = fields(&id);
        match pick {
            AccountPick::TemplateFrom => kept.from = picked,
            _ => kept.account = picked,
        }
        crate::template_fields::set(&id, kept);
        cx.notify();
    }

    /// A template's account or From: the field, with its list, as Signatures has.
    fn template_account(
        &mut self,
        t: &Theme,
        pick: AccountPick,
        shown: &Fields,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (label, picked, none) = match pick {
            AccountPick::TemplateFrom => (
                t!("settings-templates-from"),
                shown.from.clone(),
                t!("settings-templates-from-any"),
            ),
            _ => (
                t!("settings-templates-account"),
                shown.account.clone(),
                t!("settings-templates-all-accounts"),
            ),
        };
        let n = self.owner.read(cx);
        let found = picked.and_then(|picked| {
            n.settings
                .accounts
                .iter()
                .find(|a| a.id == picked || a.email == picked)
        });
        let email = found.map_or_else(|| none.to_string(), |a| a.email.clone());
        let photo = found.and_then(|a| n.photos.get(&a.id).cloned());
        let field = self
            .account_field(t, pick, &email, photo.as_ref(), true, cx)
            .spoken(label.clone(), SharedString::default());
        row(t, &label, "", field)
    }

    pub(super) fn template_exec(&mut self, command: &str) {
        if let Some(editor) = &self.templates.editor {
            editor.exec(command);
        }
        self.pending_focus = Some(self.templates.focus.clone());
    }

    /// One button for the variables, which lists them and puts one at the caret.
    fn template_variables_button(&self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let label = t!("settings-templates-variables");
        let anchor = self.templates.variables_anchor.clone();
        let place = anchor.clone();
        let hover = t.hover;
        div()
            .id("template-variables")
            .role(Role::ComboBox)
            .spoken(label.clone(), SharedString::default())
            .aria_expanded(
                self.sig_picker.is_some() && self.list_from == Some("template-variables"),
            )
            .stop(self.stops.get("template-variables", cx), t)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(dp(4.))
            .h(dp(28.))
            .px(dp(5.))
            .rounded(dp(7.))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .press(t)
            .text_size(dp(12.5))
            .text_color(t.text2)
            .child(label)
            .child(icon("down", 10., t.text3))
            .child(
                gpui::canvas(
                    move |bounds, _, _| {
                        place.set((
                            from_screen(bounds.origin.x),
                            from_screen(bounds.origin.y + bounds.size.height),
                            from_screen(bounds.size.width),
                            from_screen(bounds.size.height),
                        ));
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                let pick: OptionPick = std::rc::Rc::new(|this, i, _| this.insert_variable(i));
                let options = VARIABLES
                    .iter()
                    .copied()
                    .chain(["custom"])
                    .map(|key| (variable_name(key).to_string(), false))
                    .collect();
                this.list_from = Some("template-variables");
                this.open_list(
                    ListPick::Option(pick),
                    Vec::new(),
                    options,
                    anchor.get(),
                    window,
                    cx,
                );
            }))
            .into_any_element()
    }

    fn insert_variable(&mut self, i: usize) {
        let Some(key) = VARIABLES.iter().copied().chain(["custom"]).nth(i) else {
            return;
        };
        if let Some(editor) = &self.templates.editor {
            editor.insert_plain(&format!("{{{key}}}"));
        }
        self.pending_focus = Some(self.templates.focus.clone());
    }

    fn template_editor_wanted(&self) -> Option<String> {
        let shown = self.tab == Tab::Composing
            && self.confirm_delete.is_none()
            && self.confirm_remove.is_none();
        self.templates.editing.clone().filter(|_| shown)
    }

    /// Creates, fills, shows or hides the template's editor to match the page.
    pub(super) fn sync_template_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(back) = self.templates.tab.take() {
            self.tab_from_editor(back, window, cx);
        }
        let Some(wanted) = self.template_editor_wanted() else {
            if std::mem::take(&mut self.templates.shown)
                && let Some(editor) = &self.templates.editor
            {
                editor.set_visible(false);
                editor.blur();
            }
            return;
        };
        if self.templates.editor.is_none() && !self.templates.failed {
            let (events, mut incoming) = futures::channel::mpsc::unbounded();
            match crate::editor::EditorView::new(window, events) {
                Some(view) => {
                    self.templates.editor = Some(std::rc::Rc::new(view));
                    cx.spawn(async move |this, cx| {
                        use futures::StreamExt as _;
                        while let Some(event) = incoming.next().await {
                            if this
                                .update(cx, |this, cx| this.template_editor_event(event, cx))
                                .is_err()
                            {
                                break;
                            }
                        }
                    })
                    .detach();
                }
                None => self.templates.failed = true,
            }
        }
        let dark = self.owner.read(cx).dark;
        let page = &mut self.templates;
        let Some(editor) = page.editor.clone().filter(|_| page.ready) else {
            return;
        };
        // Focus moved to one of the window's own fields: the web view gives up the keys.
        let focused = page.focus.is_focused(window);
        if page.keys && !focused {
            editor.blur();
        }
        if focused && !page.keys {
            editor.focus();
        }
        page.keys = focused;
        if page.dark != Some(dark) {
            editor.theme(editor_theme(&Theme::of(dark)));
            page.dark = Some(dark);
        }
        if page.loaded.as_ref() != Some(&wanted) {
            page.session += 1;
            let template = self.owner.read(cx).settings.template(&wanted);
            // One with no text yet is kept as only where the cursor goes.
            let html = template
                .filter(|t| t.html != NO_TEXT)
                .map(|t| t.html.clone())
                .unwrap_or_default();
            editor.load(page.session, &html, "", false);
            page.loaded = Some(wanted);
        }
        editor.set_opaque(page.painted);
        if !page.shown {
            editor.set_visible(true);
            page.shown = true;
        }
    }

    pub(super) fn template_editor_event(
        &mut self,
        event: crate::editor::EditorEvent,
        cx: &mut Context<Self>,
    ) {
        use crate::editor::EditorEvent;
        let page = &mut self.templates;
        match event {
            EditorEvent::Ready => {
                if let Some(editor) = &page.editor {
                    editor.tab_leaves();
                    editor.mark_variables(None);
                }
                page.ready = true;
                page.loaded = None;
                page.dark = None;
                page.shown = false;
                page.painted = false;
            }
            EditorEvent::Painted => page.painted = true,
            EditorEvent::Content {
                session,
                html,
                edited: true,
                ..
            } if session == page.session => {
                // Not one that came as another template was opened.
                if page.loaded == page.editing
                    && let Some(shown) = self.shown_template(cx)
                {
                    self.keep_template(&shown.subject, &html, cx);
                }
            }
            EditorEvent::PastePlain | EditorEvent::Paste { .. } => {
                let text = cx.read_from_clipboard().and_then(|item| item.text());
                if let (Some(text), Some(editor)) = (text, &page.editor) {
                    editor.insert_plain(&text);
                }
            }
            EditorEvent::Focused => self.pending_focus = Some(page.focus.clone()),
            EditorEvent::Escape => {
                if let Some(editor) = &page.editor {
                    editor.blur();
                }
            }
            EditorEvent::Up => page.tab = Some(true),
            EditorEvent::Down => page.tab = Some(false),
            EditorEvent::Overscroll(dy) => self.scroll_under_editor(dy, cx),
            EditorEvent::Format { session, state } if session == page.session => {
                page.format = state;
            }
            _ => {}
        }
        cx.notify();
    }
}
