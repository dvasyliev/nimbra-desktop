//! Settings › Composing › Templates: the email templates (`templates.rs`), each with its
//! account, From, recipients, subject and text.

use super::*;
use crate::templates::{Template, VARIABLES};

/// The text editor's height.
const EDITOR_HEIGHT: f32 = 220.;

/// The page's state. Its fields save as they are typed.
pub(super) struct Page {
    pub open: bool,
    /// The template shown, or None for the list.
    editing: Option<String>,
    name: Entity<TextInput>,
    to: Entity<TextInput>,
    cc: Entity<TextInput>,
    bcc: Entity<TextInput>,
    subject: Entity<TextInput>,
    editor: Option<std::rc::Rc<crate::editor::EditorView>>,
    ready: bool,
    failed: bool,
    painted: bool,
    shown: bool,
    keys: bool,
    dark: Option<bool>,
    pub(super) focus: FocusHandle,
    /// The template the editor holds, and the session it was loaded as.
    loaded: Option<String>,
    session: u64,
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
            open: false,
            editing: None,
            name: field(cx),
            to: field(cx),
            cc: field(cx),
            bcc: field(cx),
            subject: {
                let subject = field(cx);
                subject.update(cx, |input, _| {
                    input.mark(crate::templates::marked_in_a_template)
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

    /// Back to Composing's own page: false when the list itself is left.
    pub(super) fn back(&mut self) -> bool {
        if self.editing.take().is_some() {
            return true;
        }
        self.open = false;
        false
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

fn all_templates() -> Vec<Template> {
    crate::templates::read(|all| all.all().to_vec()).unwrap_or_default()
}

fn template(id: &str) -> Option<Template> {
    crate::templates::read(|all| all.get(id).cloned()).flatten()
}

fn change_template(id: &str, f: impl FnOnce(&mut Template)) {
    crate::templates::change(|all| {
        let Some(mut template) = all.get(id).cloned() else {
            return false;
        };
        f(&mut template);
        all.put(template)
    });
}

impl SettingsWindow {
    /// Composing's row that opens the page: how many there are, and a chevron.
    pub(super) fn templates_row(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let shown = all_templates().len().to_string();
        let hover = t.hover;
        div()
            .id("templates-page")
            .role(Role::Button)
            .spoken(t!("settings-templates"), t!("settings-templates-what"))
            .aria_value(shown.clone())
            .stop(self.stops.get("templates-page", cx), t)
            .rounded(dp(14.))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(row(
                t,
                &setting!(
                    Composing,
                    "templates-page",
                    "settings-templates",
                    "settings-templates-what",
                    keywords = ["template", "snippet", "canned"]
                )
                .label(),
                &t!("settings-templates-what"),
                div()
                    .flex()
                    .items_center()
                    .gap(dp(6.))
                    .text_color(t.text3)
                    .child(shown)
                    .child(icon("next", 14., t.text3)),
            ))
            .on_click(cx.listener(|this, _, _, cx| {
                this.templates.open = true;
                cx.notify();
            }))
            .into_any_element()
    }

    pub(super) fn templates_page(&mut self, t: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        match self.templates.editing.clone().and_then(|id| template(&id)) {
            Some(shown) => self.template_form(t, shown, cx),
            None => self.template_list(t, cx),
        }
    }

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

    fn template_list(&mut self, t: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        for shown in all_templates() {
            let account = shown
                .account
                .as_ref()
                .and_then(|id| {
                    let accounts = &self.owner.read(cx).settings.accounts;
                    accounts
                        .iter()
                        .find(|a| &a.id == id)
                        .map(|a| a.email.clone())
                })
                .unwrap_or_else(|| t!("settings-templates-all-accounts").to_string());
            let id = shown.id.clone();
            let edit = self.template_button(
                t,
                format!("edit-template-{id}"),
                t!("settings-templates-edit"),
                cx,
                move |this, cx| this.edit_template(id.clone(), cx),
            );
            rows.push(row(t, &shown.name, &account, edit));
        }
        if rows.is_empty() {
            rows.push(note_row(
                t,
                &t!("settings-templates-none"),
                &t!("settings-templates-how"),
            ));
        }
        let mut groups = vec![group(t, None, rows)];
        let new = self.template_button(
            t,
            "new-template",
            t!("settings-templates-new"),
            cx,
            |this, cx| {
                let id = format!("t{}", super::super::composer::now_ms());
                let template = Template {
                    id: id.clone(),
                    name: t!("templates-untitled").to_string(),
                    ..Template::default()
                };
                if crate::templates::change(|all| all.put(template)) {
                    this.edit_template(id, cx);
                }
            },
        );
        groups.push(div().flex().child(new).into_any_element());
        groups
    }

    fn edit_template(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(shown) = template(&id) else {
            return;
        };
        self.templates.loaded = None;
        self.templates.editing = Some(id);
        // `set` says nothing changed, so this saves nothing back.
        for (input, text) in [
            (&self.templates.name, shown.name),
            (&self.templates.to, shown.to.join(", ")),
            (&self.templates.cc, shown.cc.join(", ")),
            (&self.templates.bcc, shown.bcc.join(", ")),
            (&self.templates.subject, shown.subject),
        ] {
            input.update(cx, |input, cx| input.set(text, usize::MAX, cx));
        }
        cx.notify();
    }

    fn template_fields_changed(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.templates.editing.clone() else {
            return;
        };
        let page = &self.templates;
        let [name, to, cc, bcc, subject] =
            [&page.name, &page.to, &page.cc, &page.bcc, &page.subject]
                .map(|input| input.read(cx).text());
        // A list half typed keeps what it had.
        let listed = |text: &str, was: &mut Vec<String>| {
            if text.trim().is_empty() {
                was.clear();
            } else if let Ok(all) = nimbra_core::mail::addresses(text) {
                *was = all;
            }
        };
        change_template(&id, |t| {
            if !name.trim().is_empty() {
                t.name = name;
            }
            listed(&to, &mut t.to);
            listed(&cc, &mut t.cc);
            listed(&bcc, &mut t.bcc);
            t.subject = subject;
        });
        cx.notify();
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

    fn template_form(
        &mut self,
        t: &Theme,
        shown: Template,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let account = self.template_account(t, AccountPick::TemplateAccount, &shown, cx);
        let from = self.template_account(t, AccountPick::TemplateFrom, &shown, cx);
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
        let asked = (shown.id.clone(), shown.name.clone());
        let delete = self.template_button(
            t,
            "delete-template",
            t!("settings-templates-delete"),
            cx,
            move |this, cx| {
                this.confirm_delete = Some(asked.clone());
                this.dialog_return = Some(this.stops.handle("delete-template", cx));
                this.pending_focus = Some(this.dialog_focus.clone());
            },
        );
        vec![
            group(
                t,
                None,
                vec![name, account, from, to, cc, bcc, subject, body],
            ),
            div().flex().child(delete).into_any_element(),
        ]
    }

    pub(super) fn shown_template(&self) -> Option<Template> {
        self.templates.editing.as_deref().and_then(template)
    }

    /// A template's account or From: the field, with its list, as Signatures has.
    fn template_account(
        &mut self,
        t: &Theme,
        pick: AccountPick,
        shown: &Template,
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
        change_template(&id, |t| match pick {
            AccountPick::TemplateFrom => t.from = picked,
            _ => t.account = picked,
        });
        cx.notify();
    }

    pub(super) fn delete_template(&mut self) {
        if let Some((id, _)) = self.confirm_delete.take() {
            crate::templates::change(|all| all.remove(&id).is_some());
            self.templates.editing = None;
        }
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
            && self.templates.open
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
            let html = template(&wanted).map(|t| t.html).unwrap_or_default();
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
                if let Some(id) = &page.loaded {
                    change_template(id, |t| t.html = html);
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
