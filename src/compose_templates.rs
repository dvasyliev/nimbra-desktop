//! Email templates in the composer (`templates.rs`): the menu that lists them, putting one
//! into the message, and saving the message as one.

use super::composer::{Field, now_ms};
use super::*;
use crate::templates::{Template, Values};

/// What a row of the composer's Templates menu does.
#[derive(Clone, Debug)]
pub(super) enum TemplateChoice {
    Insert(String),
    Save,
    Manage,
}

/// The sample's templates (screenshots).
pub(super) fn sample_templates() {
    crate::templates::load();
    crate::templates::change(|templates| {
        templates.put(Template {
            id: "sample-intro".into(),
            name: "Intro call".into(),
            to: vec!["ana.lima@example.com".into()],
            subject: "A short call, {first_name|there}?".into(),
            html: "<p>Hi {first_name|there},</p><p>Could we talk about {project} this week? \
                   {cursor}</p><p>{my_first_name}, {date}</p>"
                .into(),
            ..Template::default()
        }) && templates.put(Template {
            id: "sample-thanks".into(),
            name: "Thank you".into(),
            subject: "Thank you".into(),
            html: "<p>Hi {first_name|there},</p><p>Thank you for your time.</p>".into(),
            ..Template::default()
        })
    });
}

impl Nimbra {
    /// The templates offered to the message being written: those of its From account and
    /// the shared ones, by id and name.
    pub(super) fn compose_templates(&self) -> Vec<(String, String)> {
        let from = self.compose_from().unwrap_or_default();
        crate::templates::read(|all| {
            all.for_account(&from)
                .map(|t| (t.id.clone(), t.name.clone()))
                .collect()
        })
        .unwrap_or_default()
    }

    /// Opens the menu of templates under the composer's button, from a key.
    pub(super) fn open_template_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(composer) = &self.compose else {
            return;
        };
        let (left, top) = composer.template_anchor.get();
        self.menu_at = (left, top);
        self.toggle_menu(Menu::Template, window, cx);
    }

    pub(super) fn template_chosen(&mut self, index: usize, cx: &mut Context<Self>) {
        match self.template_choices.get(index).cloned() {
            Some(TemplateChoice::Insert(id)) => self.insert_template(&id, false, cx),
            Some(TemplateChoice::Save) => self.save_as_template(cx),
            Some(TemplateChoice::Manage) => {
                let from = self.compose_from().unwrap_or_default();
                self.open_settings_on(Some(settings_window::Tab::Composing), Some(from), cx);
            }
            None => {}
        }
    }

    /// Opens a new message with the template `id` in it.
    pub(super) fn new_from_template(&mut self, id: &str, cx: &mut Context<Self>) {
        self.open_compose(ComposeKind::New, cx);
        if self.compose.is_some() {
            self.insert_template(id, true, cx);
        }
    }

    /// Puts the template `id` into the message: its text in place of what is written (asked
    /// first, unless `replace`), its recipients added, and in a new message its From and
    /// subject. The signature and the quoted message stay.
    pub(super) fn insert_template(&mut self, id: &str, replace: bool, cx: &mut Context<Self>) {
        let Some(template) = crate::templates::read(|all| all.get(id).cloned()).flatten() else {
            return;
        };
        let Some(composer) = &mut self.compose else {
            return;
        };
        composer.template_ask = None;
        let written = !composer.typed(cx).trim().is_empty()
            || crate::paste_media::has_inline_images(&composer.html);
        if written && !replace && !template.html.is_empty() {
            composer.template_ask = Some(template.id);
            cx.notify();
            return;
        }
        let new = composer.answered.is_none() && composer.reply.is_none();
        if new {
            self.template_from(&template, cx);
        }
        let Some(composer) = &mut self.compose else {
            return;
        };
        for (field, addresses) in [
            (Field::To, &template.to),
            (Field::Cc, &template.cc),
            (Field::Bcc, &template.bcc),
        ] {
            let Some(slot) = composer::Composer::slot(field) else {
                continue;
            };
            for address in addresses {
                let chips = &mut composer.chips[slot];
                if !chips.iter().any(|c| c.eq_ignore_ascii_case(address)) {
                    chips.push(address.clone());
                }
            }
            composer.sync_placeholder(field, cx);
        }
        composer.show_cc |= !template.cc.is_empty() || !template.bcc.is_empty();
        let key = self.template_key();
        if let Some(composer) = &mut self.compose {
            composer.templated = Some(key);
        }
        let values = self.template_values();
        let Some(composer) = &mut self.compose else {
            return;
        };
        if new && !template.subject.is_empty() {
            let subject = crate::templates::fill(&template.subject, &values, false);
            composer
                .subject
                .update(cx, |input, cx| input.set(subject, usize::MAX, cx));
        }
        if !template.html.is_empty() {
            let html = crate::templates::fill(&template.html, &values, true);
            if composer.rich {
                // Once the editor has the message (`sync_editor`).
                composer.template_insert = Some(html);
                composer.focus_body = true;
            } else {
                self.template_lines(&html, cx);
            }
        }
        self.composer_changed(cx);
        cx.notify();
    }

    /// The template's From, when it is an address one of the accounts still sends from.
    fn template_from(&mut self, template: &Template, cx: &mut Context<Self>) {
        let Some(address) = &template.from else {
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
            let filled = crate::templates::fill(&was, &values, false);
            if filled != was {
                input.update(cx, |input, cx| input.set(filled, usize::MAX, cx));
            }
        }
        if composer.rich {
            composer.template_fill = crate::templates::replacements(&composer.text, &values);
        }
    }

    /// Without the formatting editor, the template's words as plain lines.
    pub(super) fn template_lines(&mut self, html: &str, cx: &mut Context<Self>) {
        let text: Vec<String> = nimbra_core::rich::from_html(html)
            .into_iter()
            .map(|block| block.text.replace("{cursor}", ""))
            .collect();
        let text = text.join("\n");
        let Some(mut composer) = self.compose.take() else {
            return;
        };
        composer.lines.truncate(1);
        for (n, line) in text.split('\n').enumerate() {
            let line = line.to_string();
            if n == 0 {
                composer.lines[0].update(cx, |input, cx| input.set(line, 0, cx));
            } else {
                let (input, subscription) = self.new_field(Field::Line(n), "", cx);
                input.update(cx, |input, cx| input.set(line, 0, cx));
                composer.lines.push(input);
                composer._subscriptions.push(subscription);
            }
        }
        self.compose = Some(composer);
    }

    /// Keeps the message as a new template, named by its subject: without the signature
    /// and the quoted message.
    pub(super) fn save_as_template(&mut self, cx: &mut Context<Self>) {
        let Some(composer) = &self.compose else {
            return;
        };
        let subject = composer.subject.read(cx).text().trim().to_string();
        let name = if subject.is_empty() {
            t!("templates-untitled").to_string()
        } else {
            subject.clone()
        };
        let html = if composer.rich {
            crate::paste_media::expand_inline_images(&composer.html, &composer.inline_images)
        } else {
            crate::editor::text_to_html(&composer.typed(cx))
        };
        let listed = |field| {
            let all = composer.recipients(field, cx);
            nimbra_core::mail::addresses(&all).unwrap_or_default()
        };
        let template = Template {
            id: format!("t{}", now_ms()),
            name: name.clone(),
            account: None,
            from: self.compose_address(),
            to: listed(Field::To),
            cc: listed(Field::Cc),
            bcc: listed(Field::Bcc),
            subject,
            html,
        };
        let kept = crate::templates::change(|all| all.put(template));
        self.notice = Some(if kept {
            t!("templates-saved", name = name.as_str())
        } else {
            t!("templates-not-saved")
        });
        cx.notify();
    }
}

impl composer::Composer {
    /// Asks before it goes while variables are still to be filled in: true, with them kept
    /// for the warning (`unfilled`). Send anyway lets the same ones through.
    pub(super) fn unfilled_variables(&mut self, at: Option<i64>, cx: &App) -> bool {
        let text = format!("{}\n{}", self.subject.read(cx).text(), self.typed(cx));
        let left = crate::templates::read(|all| crate::templates::left(&text, all.all()))
            .unwrap_or_default()
            .join(", ");
        self.unfilled = (!left.is_empty() && left != self.unfilled_accepted).then_some((left, at));
        self.unfilled.is_some()
    }
}
