//! Templates: messages saved to start others from, as Gmail's. The composer's Templates
//! button lists them (with a search) to put one into the message, saves what is written as
//! one, or opens Settings › Composing, where they are renamed and deleted. They are kept in
//! the settings (`Settings::templates`), every account's, on this computer only.
//!
//! A template is the subject and the message, with its formatting and pictures, and its
//! From, recipients and account (`template_fields`): never the attachments, signature or
//! quote. Put into a message, it goes where the cursor was (or fills a message with nothing
//! written), with its variables filled in, and fills the subject only when that is empty,
//! so a reply keeps its "Re:". Its recipients are added, and a new message takes its From. Saved under a name one already has, it takes
//! that one's place: that is how a template is changed.

use nimbra_core::settings::{Template, TemplateError};

use super::composer::Field;
use super::*;
use crate::template_fields::{Fields, Old, Values};

/// What an item of the Templates menu does.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum TemplateChoice {
    /// Puts the template with this id into the message.
    Insert(String),
    /// Nothing saved yet: says how to make one.
    None,
    /// Save as template…: asks for a name.
    Save,
    /// Settings › Composing, on the templates.
    Manage,
}

/// The composer's "Save as template" question: the name field, and why the last try was
/// refused.
pub(super) struct TemplateAsk {
    pub(super) name: Entity<TextInput>,
    pub(super) error: Option<SharedString>,
    _input: gpui::Subscription,
}

impl Composer {
    /// Something written in the message itself (not its signature, quote or fields): what
    /// Save as template needs.
    pub(super) fn body_written(&self, cx: &App) -> bool {
        if self.rich {
            !self.text.trim().is_empty() || crate::paste_media::has_inline_images(&self.html)
        } else {
            self.lines
                .iter()
                .any(|l| !l.read(cx).text().trim().is_empty())
        }
    }

    /// Asks before it goes while variables are still to be filled in: true, with them kept
    /// for the warning (`unfilled`). Send anyway lets the same ones through.
    pub(super) fn unfilled_variables(
        &mut self,
        templates: &[Template],
        at: Option<i64>,
        cx: &App,
    ) -> bool {
        let text = format!("{}\n{}", self.subject.read(cx).text(), self.typed(cx));
        let left = crate::template_fields::left(&text, templates).join(", ");
        self.unfilled = (!left.is_empty() && left != self.unfilled_accepted).then_some((left, at));
        self.unfilled.is_some()
    }
}

/// Why a template could not be saved, renamed or put back.
pub(super) fn why_not(error: TemplateError) -> SharedString {
    match error {
        TemplateError::Empty => t!("compose-templates-empty"),
        TemplateError::TooLarge => t!("compose-templates-too-large"),
        TemplateError::NoRoom => t!("compose-templates-no-room"),
        TemplateError::Full => t!(
            "compose-templates-full",
            n = nimbra_core::settings::MAX_TEMPLATES
        ),
        TemplateError::NameTaken => t!("compose-templates-taken"),
    }
}

/// The sample's templates (screenshots).
pub(super) fn sample_templates(settings: &mut nimbra_core::settings::Settings) {
    let templates = [
        (
            "Intro call",
            "A short call, {first_name|there}?",
            "<p>Hi {first_name|there},</p><p>Could we talk about {project} this week? \
             {cursor}</p><p>{my_first_name}, {date}</p>",
        ),
        (
            "Thank you",
            "Thank you",
            "<p>Hi {first_name|there},</p><p>Thank you for your time.</p>",
        ),
    ];
    for (name, subject, html) in templates {
        settings.save_template(name, name, subject, html).ok();
    }
    crate::template_fields::load();
    if let Some(first) = settings.templates.first() {
        let to = vec!["ana.lima@example.com".into()];
        crate::template_fields::set(
            &first.id,
            Fields {
                to,
                ..Fields::default()
            },
        );
    }
}

impl Nimbra {
    /// The templates' fields were read: the templates kept the `old` way go to the settings.
    pub(super) fn template_fields_read(&mut self, old: Vec<Old>, cx: &mut Context<Self>) {
        crate::template_fields::forget_others(&self.settings.templates);
        if old.is_empty() {
            return;
        }
        let left = crate::template_fields::move_old(old, &mut self.settings);
        self.save_settings(cx);
        cx.background_spawn(async move { crate::template_fields::old_moved(&left) })
            .detach();
        cx.notify();
    }

    /// The templates offered to the message being written: those of its From account and
    /// the shared ones.
    fn compose_templates(&self) -> impl Iterator<Item = &Template> {
        let from = self.compose_from().unwrap_or_default();
        self.settings
            .templates
            .iter()
            .filter(move |t| crate::template_fields::fields(&t.id).offered_in(&from))
    }

    /// The Templates menu, from a key.
    pub(super) fn open_template_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(composer) = &self.compose {
            let at = composer.template_anchor.get();
            self.open_templates_menu(at, window, cx);
        }
    }

    /// Opens a new message with the template `id` in it.
    pub(super) fn new_from_template(&mut self, id: &str, cx: &mut Context<Self>) {
        self.open_compose(ComposeKind::New, cx);
        if self.compose.is_some() {
            self.insert_template(id, cx);
        }
    }

    /// The Templates menu's items, kept in `template_choices`, and the templates as the
    /// picker lists them (searched by name and subject).
    pub(super) fn template_items(
        &mut self,
        t: &Theme,
        cx: &App,
    ) -> (
        Vec<(&'static str, SharedString, Hsla)>,
        Vec<labels::PickLabel>,
    ) {
        let mut choices: Vec<TemplateChoice> = self
            .compose_templates()
            .map(|template| TemplateChoice::Insert(template.id.clone()))
            .collect();
        if choices.is_empty() {
            choices.push(TemplateChoice::None);
        }
        choices.push(TemplateChoice::Save);
        choices.push(TemplateChoice::Manage);
        let written = self.compose.as_ref().is_some_and(|c| c.body_written(cx));
        let items = choices
            .iter()
            .map(|choice| match choice {
                TemplateChoice::Insert(id) => {
                    let name = self
                        .settings
                        .template(id)
                        .map(|t| t.name.clone())
                        .unwrap_or_default();
                    ("file-text", short(&name, 60), t.text2)
                }
                TemplateChoice::None => ("file-text", t!("compose-templates-none"), t.text3),
                // Greyed with nothing written to save.
                TemplateChoice::Save => (
                    "file-plus",
                    t!("compose-templates-save"),
                    if written { t.text2 } else { t.text3 },
                ),
                TemplateChoice::Manage => ("settings", t!("compose-templates-manage"), t.text2),
            })
            .collect();
        let tree = self
            .compose_templates()
            .enumerate()
            .map(|(item, template)| labels::PickLabel {
                item,
                depth: 0,
                own: template.name.clone(),
                whole: template.name.clone(),
                above: Vec::new(),
                parent: false,
                inbox: false,
                also: template.subject.clone(),
                note: String::new(),
            })
            .collect();
        self.template_choices = choices;
        (items, tree)
    }

    /// The Templates menu, above the composer's button (`at`: the button's top left, in
    /// window points).
    pub(super) fn open_templates_menu(
        &mut self,
        at: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .compose
            .as_ref()
            .is_none_or(|c| c.template_ask.is_some())
        {
            return;
        }
        self.menu_at = at;
        self.toggle_menu(Menu::Templates, window, cx);
    }

    /// A pick in the Templates menu.
    pub(super) fn template_chosen(&mut self, index: usize, cx: &mut Context<Self>) {
        match self.template_choices.get(index).cloned() {
            Some(TemplateChoice::Insert(id)) => self.insert_template(&id, cx),
            Some(TemplateChoice::Save) => self.ask_template_name(cx),
            Some(TemplateChoice::Manage) => self.open_settings_with(
                Some(settings_window::Tab::Composing),
                None,
                false,
                Some("templates"),
                cx,
            ),
            Some(TemplateChoice::None) | None => {}
        }
    }

    /// Whether Save as template is asking for a name.
    pub(super) fn naming_template(&self) -> bool {
        self.compose
            .as_ref()
            .is_some_and(|c| c.template_ask.is_some())
    }

    /// Puts the template `id` into the message (`editor::insert_template`), and its subject
    /// into an empty subject, their variables filled in; adds its recipients, and gives a
    /// new message its From.
    pub(super) fn insert_template(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(template) = self.settings.template(id).cloned() else {
            return;
        };
        let fields = crate::template_fields::fields(id);
        let Some(composer) = &self.compose else {
            return;
        };
        if composer.answered.is_none() && composer.reply.is_none() {
            self.template_from(&fields, cx);
        }
        let Some(composer) = self.compose.as_mut() else {
            return;
        };
        for (field, addresses) in [
            (Field::To, &fields.to),
            (Field::Cc, &fields.cc),
            (Field::Bcc, &fields.bcc),
        ] {
            let Some(slot) = Composer::slot(field) else {
                continue;
            };
            let chips = &mut composer.chips[slot];
            for address in addresses {
                if !chips.iter().any(|c| c.eq_ignore_ascii_case(address)) {
                    chips.push(address.clone());
                }
            }
            composer.sync_placeholder(field, cx);
        }
        composer.show_cc |= !fields.cc.is_empty() || !fields.bcc.is_empty();
        let key = self.template_key();
        let values = self.template_values();
        let Some(composer) = self.compose.as_mut() else {
            return;
        };
        composer.templated = Some(key);
        let subject_empty = composer.subject.read(cx).text().trim().is_empty();
        if subject_empty && !template.subject.is_empty() {
            let subject = crate::template_fields::fill(&template.subject, &values, false);
            composer
                .subject
                .update(cx, |input, cx| input.set(subject, usize::MAX, cx));
        }
        // Its pictures by their ids, as pasted ones: the page would otherwise send them
        // whole with every key typed after.
        let html = if composer.rich {
            crate::paste_media::ingest_data_images(&template.html, &mut composer.inline_images)
        } else {
            template.html
        };
        let html = crate::template_fields::fill(&html, &values, true);
        if composer.rich {
            // Once the editor has the message (`sync_editor`).
            composer.template_insert = Some(html);
            composer.focus_body = true;
            self.pending_focus = Some(self.editor_focus.clone());
        } else {
            self.template_lines(&html, cx);
        }
        self.composer_changed(cx);
        cx.notify();
    }

    /// Without the web editor, the template's words as plain lines: after what is written,
    /// a line apart.
    pub(super) fn template_lines(&mut self, html: &str, cx: &mut Context<Self>) {
        let Some(composer) = &self.compose else {
            return;
        };
        let text = nimbra_core::signature::to_text(html).replace("{cursor}", "");
        let written = composer
            .lines
            .iter()
            .map(|line| line.read(cx).text())
            .collect::<Vec<_>>()
            .join("\n");
        let whole = if written.trim().is_empty() {
            text
        } else {
            format!("{}\n\n{text}", written.trim_end())
        };
        self.replace_plain_lines(&whole, cx);
        self.back_to_message(cx);
    }

    /// The template's From, when it is an address one of the accounts still sends from.
    fn template_from(&mut self, fields: &Fields, cx: &mut Context<Self>) {
        let Some(address) = &fields.from else {
            return;
        };
        let owner = self.settings.accounts.iter().find(|a| a.owns(address));
        let Some(id) = owner.map(|a| a.id.clone()) else {
            return;
        };
        if self.settings.is_off(&id) {
            return;
        }
        let alias = self.alias_from(&id, address);
        self.set_compose_account(id, alias, cx);
    }

    /// What the variables stand for in the message being written.
    fn template_values(&self) -> Values {
        let mut values = Values::default();
        let Some(composer) = &self.compose else {
            return values;
        };
        let from = self.compose_from().unwrap_or_default();
        if let Some(address) = self.compose_address() {
            let name = composer
                .from
                .as_ref()
                .map(|p| p.name.clone())
                .filter(|name| !name.is_empty())
                .or_else(|| self.account_ref(&from).map(|a| a.name.clone()));
            values.sender(name.as_deref(), &address);
        }
        let first = self.template_key().0;
        if let Some(address) = first {
            // The answered message's own name for them, else the contacts'.
            let answered = composer
                .answered
                .as_ref()
                .filter(|_| composer.answering.is_some())
                .filter(|source| {
                    let replied = source.fallback_to.as_ref();
                    replied.is_some_and(|a| a.eq_ignore_ascii_case(&address))
                })
                .map(|source| source.sender.clone());
            let name = answered
                .or_else(|| crate::system_contacts::book()?.name_of(&address))
                .or_else(|| self.client_for(Some(&from))?.contacts()?.name_of(&address));
            values.recipient(name.as_deref(), &address);
        }
        values
    }

    /// Whom the variables are about: the first recipient's address and the sender's.
    fn template_key(&self) -> (Option<String>, Option<String>) {
        let slot = composer::Composer::slot(Field::To);
        let first = self
            .compose
            .as_ref()
            .zip(slot)
            .and_then(|(composer, slot)| composer.chips[slot].first())
            .and_then(|chip| nimbra_core::mail::addresses(chip).ok())
            .and_then(|all| all.into_iter().next());
        (first, self.compose_address())
    }

    /// Fills what a template left open once it is known: when the first recipient or From
    /// changes. What was filled stays.
    pub(super) fn refill_template(&mut self, cx: &mut Context<Self>) {
        let key = self.template_key();
        let waiting = self.compose.as_ref().is_none_or(|composer| {
            composer.template_insert.is_some()
                || composer.templated.as_ref().is_none_or(|was| *was == key)
        });
        if waiting {
            return;
        }
        let values = self.template_values();
        let Some(composer) = &mut self.compose else {
            return;
        };
        composer.templated = Some(key);
        let lines = (!composer.rich).then_some(composer.lines.iter());
        for input in lines
            .into_iter()
            .flatten()
            .chain(std::iter::once(&composer.subject))
        {
            let was = input.read(cx).text();
            let filled = crate::template_fields::fill(&was, &values, false);
            if filled != was {
                input.update(cx, |input, cx| input.set(filled, usize::MAX, cx));
            }
        }
        if composer.rich {
            composer.template_fill = crate::template_fields::replacements(&composer.text, &values);
        }
    }

    /// The From and recipients Save as template keeps.
    fn fields_of_message(&self, cx: &App) -> Fields {
        let listed = |field| {
            let all = self.compose.as_ref().map(|c| c.recipients(field, cx));
            nimbra_core::mail::addresses(&all.unwrap_or_default()).unwrap_or_default()
        };
        Fields {
            account: None,
            from: self.compose_address(),
            to: listed(Field::To),
            cc: listed(Field::Cc),
            bcc: listed(Field::Bcc),
        }
    }

    /// What Save as template keeps: the subject and the message as it would be sent
    /// (its pictures in it), without the signature or the quote.
    fn template_of_message(&self, cx: &App) -> Option<(String, String)> {
        let composer = self.compose.as_ref()?;
        let html = if composer.rich {
            crate::paste_media::expand_inline_images(&composer.html, &composer.inline_images)
        } else {
            let text = composer
                .lines
                .iter()
                .map(|line| line.read(cx).text())
                .collect::<Vec<_>>()
                .join("\n");
            crate::editor::text_to_html(&text)
        };
        Some((composer.subject.read(cx).text(), html))
    }

    /// Save as template…: asks for its name, the subject's (or the message's first line)
    /// to start with, all of it picked so typing replaces it.
    pub(super) fn ask_template_name(&mut self, cx: &mut Context<Self>) {
        let written = self.compose.as_ref().is_some_and(|c| c.body_written(cx));
        if !written {
            self.notice = Some(t!("compose-templates-empty"));
            cx.notify();
            return;
        }
        let subject = self
            .compose
            .as_ref()
            .map(|c| c.subject.read(cx).text())
            .unwrap_or_default();
        let first_line = self
            .compose
            .as_ref()
            .and_then(|c| {
                let text = if c.rich {
                    c.text.clone()
                } else {
                    c.lines
                        .iter()
                        .map(|l| l.read(cx).text())
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                text.lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .map(str::to_string)
            })
            .unwrap_or_default();
        let name = nimbra_core::settings::template_name(if subject.trim().is_empty() {
            &first_line
        } else {
            &subject
        });
        let t = self.theme();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx, &t!("compose-templates-name"), t.faint, t.violet);
            input.set_label(t!("compose-templates-name"));
            input.set(name, usize::MAX, cx);
            input.select_all_text(cx);
            input
        });
        let subscription = cx.subscribe(&input, |this, _, event: &InputEvent, cx| match event {
            InputEvent::Enter => this.answer_template(true, cx),
            InputEvent::Changed => {
                if let Some(ask) = this.compose.as_mut().and_then(|c| c.template_ask.as_mut()) {
                    ask.error = None;
                }
                cx.notify();
            }
            _ => {}
        });
        self.pending_focus = Some(input.read(cx).focus_handle(cx));
        if let Some(composer) = self.compose.as_mut() {
            composer.template_ask = Some(TemplateAsk {
                name: input,
                error: None,
                _input: subscription,
            });
        }
        cx.notify();
    }

    /// The answer to "Save as template": saved (under the name typed, in place of one so
    /// named) or let go. A refusal stays in the question, said under the name.
    pub(super) fn answer_template(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(ask) = self.compose.as_ref().and_then(|c| c.template_ask.as_ref()) else {
            return;
        };
        if save {
            let name = ask.name.read(cx).text();
            let Some((subject, html)) = self.template_of_message(cx) else {
                return;
            };
            match self.settings.save_template(
                &name,
                &t!("compose-templates-untitled"),
                &subject,
                &html,
            ) {
                Ok(id) => {
                    let account = crate::template_fields::fields(&id).account;
                    let fields = self.fields_of_message(cx);
                    crate::template_fields::set(&id, Fields { account, ..fields });
                    self.save_settings(cx);
                    let name = self
                        .settings
                        .template(&id)
                        .map(|t| t.name.clone())
                        .unwrap_or_default();
                    self.notice = Some(t!("compose-templates-saved", name = name));
                }
                Err(error) => {
                    let said = why_not(error);
                    if let Some(ask) = self.compose.as_mut().and_then(|c| c.template_ask.as_mut()) {
                        ask.error = Some(said);
                    }
                    cx.notify();
                    return;
                }
            }
        }
        if let Some(composer) = self.compose.as_mut() {
            composer.template_ask = None;
        }
        self.back_to_message(cx);
        cx.notify();
    }

    /// "Save as template" over the composer, as "Save this draft?" is.
    pub(super) fn template_dialog(
        &self,
        t: &Theme,
        docked: bool,
        full: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ask = self.compose.as_ref()?.template_ask.as_ref()?;
        let typed = ask.name.read(cx).text();
        // Left empty, it is saved as Untitled, which may be there already.
        let name = if nimbra_core::settings::template_name(&typed).is_empty() {
            t!("compose-templates-untitled").to_string()
        } else {
            typed
        };
        let replaces = self
            .settings
            .template_named(&name)
            .map(|template| template.name.clone());
        let save_label = if replaces.is_some() {
            t!("compose-templates-replace")
        } else {
            t!("compose-templates-do-save")
        };
        let note = match (&ask.error, &replaces) {
            (Some(error), _) => Some((error.clone(), t.rose)),
            (None, Some(_)) => Some((t!("compose-templates-replaces"), t.amber)),
            // How to change one, till the warning says it.
            _ => Some((t!("compose-templates-replace-how"), t.text3)),
        };
        Some(
            div()
                .id("template-ask")
                .role(gpui::Role::Dialog)
                .aria_label(t!("compose-templates-save-title"))
                .aria_description(t!("compose-templates-save-keeps"))
                // Esc lets it go (back to writing); Return saves, from the name field.
                .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                        cx.stop_propagation();
                        this.answer_template(false, cx);
                    }
                }))
                .absolute()
                .top(dp(-1.))
                .left(dp(if docked { 0. } else { -1. }))
                .right(dp(if docked { 0. } else { -1. }))
                .bottom(dp(if docked { 0. } else { -1. }))
                .flex()
                .items_center()
                .justify_center()
                .when(!full && !docked, |d| d.rounded(dp(18.)))
                .px(dp(16.))
                .bg(t.scrim)
                .occlude()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(dp(14.))
                        .w(dp(440.))
                        .max_w_full()
                        .p(dp(22.))
                        .rounded(dp(16.))
                        .bg(t.raised)
                        .border_1()
                        .border_color(t.border)
                        .shadow(vec![shadow(c(0x000000, 0.35), 18., 50., -8.)])
                        .child(title_text(&t!("compose-templates-save-title"), 18., t.text))
                        .child(meta(t!("compose-templates-save-keeps"), t.text2))
                        .child(
                            div()
                                .px(dp(12.))
                                .py(dp(8.))
                                .rounded(dp(10.))
                                .bg(t.hover)
                                .border_1()
                                .border_color(t.border)
                                .text_size(dp(14.))
                                .child(ask.name.clone()),
                        )
                        .children(note.map(|(said, color)| {
                            div()
                                .id("template-ask-note")
                                .role(gpui::Role::Status)
                                .aria_live(gpui::Live::Polite)
                                .aria_label(said.clone())
                                .mt(dp(-6.))
                                .child(meta(said, color))
                        }))
                        .child(
                            crate::ui::dialog_buttons(
                                None,
                                [
                                    button(
                                        t,
                                        ButtonKind::Secondary,
                                        &t!("compose-cancel"),
                                        Some("esc"),
                                    )
                                    .id("template-cancel")
                                    .a11y_button(t!("compose-cancel"))
                                    .aria_keyshortcuts("Esc")
                                    .press_soft()
                                    .on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.answer_template(false, cx)
                                        }),
                                    )
                                    .into_any_element(),
                                    crate::ui::glow(
                                        button(t, ButtonKind::Primary, &save_label, Some("↵"))
                                            .id("template-save")
                                            .a11y_button(save_label.clone())
                                            .aria_keyshortcuts(crate::shortcuts::shown("↵"))
                                            .press_soft()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.answer_template(true, cx)
                                            })),
                                        "template-save",
                                        true,
                                    )
                                    .into_any_element(),
                                ],
                            )
                            .pt(dp(4.)),
                        ),
                )
                .into_any_element(),
        )
    }
}
