//! Email templates: a letter saved to be written again, with variables such as
//! `{first_name}` filled in as it is put into a message. Kept only on this computer,
//! encrypted in an app-wide store of its own (`Store::open_shared`), as notes are.

use std::sync::{Arc, Mutex, PoisonError};

use nimbra_core::rich::escape;
use nimbra_core::{composing, mail, scheduled};
use serde::{Deserialize, Serialize};

use crate::store::Store;

/// The record the templates are kept under.
const RECORD: &str = "templates";
/// The most templates kept.
pub const MOST: usize = 100;
/// The most HTML one template keeps, in bytes.
pub const MOST_HTML: usize = 200 * 1024;
/// The longest variable looked for, between its braces.
const MOST_TOKEN: usize = 60;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Template {
    pub id: String,
    pub name: String,
    /// The one account it is offered in; None: all of them.
    pub account: Option<String>,
    /// The address a new message from it goes out from.
    pub from: Option<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub html: String,
}

/// Every template, listed by name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Templates(Vec<Template>);

impl Templates {
    pub fn all(&self) -> &[Template] {
        &self.0
    }

    pub fn get(&self, id: &str) -> Option<&Template> {
        self.0.iter().find(|t| t.id == id)
    }

    /// The templates offered to a message from `account`.
    pub fn for_account<'a>(&'a self, account: &'a str) -> impl Iterator<Item = &'a Template> {
        self.0
            .iter()
            .filter(move |t| t.account.as_deref().is_none_or(|own| own == account))
    }

    /// Adds `template`, or replaces the one with its id. Whether it was kept: not one
    /// without a name, one too large, or a new one past `MOST`.
    pub fn put(&mut self, mut template: Template) -> bool {
        template.name = template.name.trim().to_string();
        if template.id.is_empty() || template.name.is_empty() || template.html.len() > MOST_HTML {
            return false;
        }
        let full = self.0.len() >= MOST;
        match self.0.iter_mut().find(|t| t.id == template.id) {
            Some(was) => *was = template,
            None if full => return false,
            None => self.0.push(template),
        }
        self.0
            .sort_by_cached_key(|t| (t.name.to_lowercase(), t.id.clone()));
        true
    }

    pub fn remove(&mut self, id: &str) -> Option<Template> {
        let at = self.0.iter().position(|t| t.id == id)?;
        Some(self.0.remove(at))
    }

    /// The templates for a backup, their accounts by address (`accounts`: id and address):
    /// an account has another id on another computer.
    pub fn for_backup<'a>(&self, accounts: impl Iterator<Item = (&'a str, &'a str)>) -> Templates {
        let accounts: Vec<_> = accounts.collect();
        self.with_accounts(|own| {
            let found = accounts.iter().find(|(id, _)| *id == own);
            found.map(|(_, address)| address.trim().to_lowercase())
        })
    }

    /// A backup's templates (`for_backup`) by the ids `accounts` have here. Those of an
    /// account that is not here are left out.
    pub fn by_ids<'a>(self, accounts: impl Iterator<Item = (&'a str, &'a str)>) -> Templates {
        let accounts: Vec<_> = accounts.collect();
        self.with_accounts(|own| {
            let mut all = accounts.iter();
            let found = all.find(|(_, address)| address.trim().eq_ignore_ascii_case(own));
            found.map(|(id, _)| id.to_string())
        })
    }

    /// The templates with each one's account renamed; those `rename` does not know go.
    fn with_accounts(&self, rename: impl Fn(&str) -> Option<String>) -> Templates {
        let renamed = self.0.iter().filter_map(|t| {
            let account = match &t.account {
                Some(own) => Some(rename(own)?),
                None => None,
            };
            Some(Template {
                account,
                ..t.clone()
            })
        });
        Templates(renamed.collect())
    }

    /// Adds `from`'s templates (a backup's): the file's copy of one here already replaces
    /// it. Whether any changed.
    pub fn merge(&mut self, from: Templates) -> bool {
        let was = self.clone();
        for template in from.0 {
            self.put(template);
        }
        *self != was
    }
}

/// What the variables stand for in one message. None: not known yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Values {
    /// The first recipient's.
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub name: Option<String>,
    pub email: Option<String>,
    /// The sender's.
    pub my_first_name: Option<String>,
    pub my_last_name: Option<String>,
    pub my_name: Option<String>,
    pub my_email: Option<String>,
    /// Today, only as the message leaves.
    pub date: Option<String>,
}

impl Values {
    pub fn recipient(&mut self, name: Option<&str>, email: &str) {
        let (first, last, full) = split_name(name.unwrap_or_default());
        (self.first_name, self.last_name, self.name) = (first, last, full);
        self.email = present(email);
    }

    pub fn sender(&mut self, name: Option<&str>, email: &str) {
        let (first, last, full) = split_name(name.unwrap_or_default());
        (self.my_first_name, self.my_last_name, self.my_name) = (first, last, full);
        self.my_email = present(email);
    }

    /// `key`'s value, and whether the person it is about is known (so a fallback applies);
    /// None for a variable of the user's own.
    fn get(&self, key: &str) -> Option<(Option<&str>, bool)> {
        let (value, person) = match key {
            "first_name" => (&self.first_name, self.email.is_some()),
            "last_name" => (&self.last_name, self.email.is_some()),
            "name" => (&self.name, self.email.is_some()),
            "email" => (&self.email, self.email.is_some()),
            "my_first_name" => (&self.my_first_name, self.my_email.is_some()),
            "my_last_name" => (&self.my_last_name, self.my_email.is_some()),
            "my_name" => (&self.my_name, self.my_email.is_some()),
            "my_email" => (&self.my_email, self.my_email.is_some()),
            "date" => (&self.date, self.date.is_some()),
            _ => return None,
        };
        Some((value.as_deref(), person))
    }
}

/// The variables a template's editor offers, in order.
pub const VARIABLES: [&str; 10] = [
    "my_first_name",
    "my_last_name",
    "my_name",
    "my_email",
    "first_name",
    "last_name",
    "name",
    "email",
    "date",
    "cursor",
];

fn present(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// A person's first, last and full name. "Lima, Ana" is Ana Lima. An address is no name.
pub fn split_name(name: &str) -> (Option<String>, Option<String>, Option<String>) {
    let name = name.trim().trim_matches(['"', '\'']).trim();
    if name.is_empty() || name.contains('@') {
        return (None, None, None);
    }
    let (first, last) = match name.split_once(',') {
        Some((last, first)) => (first.trim(), last.trim()),
        None => name
            .split_once(char::is_whitespace)
            .map(|(first, last)| (first, last.trim()))
            .unwrap_or((name, "")),
    };
    let full = format!("{first} {last}");
    (present(first), present(last), present(&full))
}

/// The variables in `text`, in order: where each is, its name and its fallback. Braces
/// around a space first, a tag or a line break (code, say) are not one.
fn tokens(text: &str) -> impl Iterator<Item = (std::ops::Range<usize>, &str, Option<&str>)> {
    text.match_indices('{').filter_map(move |(start, _)| {
        let rest = &text[start + 1..];
        let end = rest.find(['{', '}', '<', '>', '\n'])?;
        let inner = &rest[..end];
        if rest.as_bytes()[end] != b'}'
            || inner.len() > MOST_TOKEN
            || inner.starts_with(char::is_whitespace)
        {
            return None;
        }
        let (key, fallback) = match inner.split_once('|') {
            Some((key, fallback)) => (key.trim_end(), Some(fallback)),
            None => (inner.trim_end(), None),
        };
        (!key.is_empty()).then_some((start..start + end + 2, key, fallback))
    })
}

/// The names that are variables: the built-in ones, and those the templates use.
pub fn names(templates: &[Template]) -> Vec<String> {
    let mut names: Vec<String> = VARIABLES.iter().map(|name| name.to_string()).collect();
    for template in templates {
        for (_, key, _) in tokens(&template.html).chain(tokens(&template.subject)) {
            if !names.iter().any(|seen| seen == key) {
                names.push(key.to_string());
            }
        }
    }
    names
}

/// Where the variables of `text` are, to be coloured as they are written: every one in a
/// template's own text (`any`), in a letter only those `names` lists.
pub fn marked(text: &str, templates: &[Template], any: bool) -> Vec<std::ops::Range<usize>> {
    let names = names(templates);
    tokens(text)
        .filter(|(_, key, _)| any || names.iter().any(|name| name == key))
        .map(|(range, ..)| range)
        .collect()
}

/// `marked` for a template's Subject field.
pub fn marked_in_a_template(text: &str) -> Vec<std::ops::Range<usize>> {
    marked(text, &[], true)
}

/// `marked` for a letter's Subject field.
pub fn marked_in_a_letter(text: &str) -> Vec<std::ops::Range<usize>> {
    read(|all| marked(text, all.all(), false)).unwrap_or_default()
}

/// `text` with the variables `values` knows filled in, in one pass: a value is never read
/// as a variable. With `html`, values are escaped. The rest stays as written.
pub fn fill(text: &str, values: &Values, html: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (range, key, fallback) in tokens(text) {
        let Some((value, person)) = values.get(key) else {
            continue;
        };
        let value = match (value, fallback) {
            (Some(value), _) if html => escape(value),
            (Some(value), _) => value.to_string(),
            // The template's own words: already as the text is written.
            (None, Some(fallback)) if person => fallback.to_string(),
            _ => continue,
        };
        out.push_str(&text[done..range.start]);
        out.push_str(&value);
        done = range.end;
    }
    out.push_str(&text[done..]);
    out
}

/// The variables still to be filled in `text` before it is sent: the app's own, and the
/// user's own that some template has. `{date}` and `{cursor}` fill themselves.
pub fn left(text: &str, templates: &[Template]) -> Vec<String> {
    let from_a_template = |key: &str| {
        templates.iter().any(|t| {
            tokens(&t.html)
                .chain(tokens(&t.subject))
                .any(|(_, own, _)| own == key)
        })
    };
    let mut left: Vec<String> = Vec::new();
    for (range, key, _) in tokens(text) {
        let token = &text[range];
        if !matches!(key, "date" | "cursor")
            && (VARIABLES.contains(&key) || from_a_template(key))
            && !left.iter().any(|seen| seen == token)
        {
            left.push(token.to_string());
        }
    }
    left
}

/// The variables in `text` that `values` now fills, as written, each with its value.
pub fn replacements(text: &str, values: &Values) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for (range, ..) in tokens(text) {
        let token = &text[range];
        let filled = fill(token, values, false);
        if filled != token && !found.iter().any(|(seen, _)| seen == token) {
            found.push((token.to_string(), filled));
        }
    }
    found
}

/// Writes `date` where `{date}` stands in the subject and in what was written, leaving the
/// `quoted` earlier message as it is. Whether there was one.
pub fn date(outgoing: &mut mail::Outgoing, quoted: Option<&str>, date: &str) -> bool {
    let values = Values {
        date: Some(date.to_string()),
        ..Values::default()
    };
    // `text` with the date in its first `own` bytes.
    let dated = |text: &str, own: usize, html: bool| {
        let (own, rest) = text.split_at(own);
        format!("{}{rest}", fill(own, &values, html))
    };
    let was = (
        outgoing.subject.clone(),
        outgoing.body.clone(),
        outgoing.html.clone(),
    );
    outgoing.subject = dated(&was.0, was.0.len(), false);
    let own = quoted
        .and_then(|quoted| was.1.strip_suffix(quoted))
        .map_or(was.1.len(), str::len);
    outgoing.body = dated(&was.1, own, false);
    outgoing.html = was.2.as_deref().map(|html| {
        let own = composing::own_html(html).map_or(html.len(), |own| own.len());
        dated(html, own, true)
    });
    was != (
        outgoing.subject.clone(),
        outgoing.body.clone(),
        outgoing.html.clone(),
    )
}

/// Today, as `{date}` writes it.
pub fn today() -> String {
    crate::when::local(chrono::Local::now(), crate::when::DAY_MONTH_YEAR)
}

/// Before a scheduled send: writes today's date where the saved draft says `{date}`,
/// saving it again and moving its place in the list to the id it now has. The id to send,
/// or None to try later rather than send it undated. Blocking.
pub fn date_scheduled(store: &Store, client: &mail::Client, id: &str) -> Option<String> {
    // A draft that cannot be read is left to the send, which says what became of it.
    let Ok(draft) = client.draft(id) else {
        return Some(id.to_string());
    };
    let mut outgoing = mail::Outgoing::from(&draft);
    if !date(&mut outgoing, draft.quoted.as_deref(), &today()) {
        return Some(id.to_string());
    }
    let saved = client.save_draft(Some(id), &outgoing).ok()?;
    if saved.id != id {
        let mut item = scheduled::list(store)
            .into_iter()
            .find(|item| item.draft_id == id)?;
        item.draft_id = saved.id.clone();
        scheduled::add(store, item).ok()?;
        scheduled::remove(store, id).ok()?;
    }
    Some(saved.id)
}

struct Kept {
    store: Option<Arc<Store>>,
    templates: Templates,
}

/// None until read from the store (`load`).
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

fn kept<T>(f: impl FnOnce(&mut Option<Kept>) -> T) -> T {
    f(&mut KEPT.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Reads the templates from their store, once. Blocking (the keychain): off the main
/// thread. Test copies and screenshots keep theirs in memory only.
pub fn load() {
    if kept(|k| k.is_some()) {
        return;
    }
    let store = (crate::window_frame::kept() && !cfg!(test))
        .then(|| Store::open_shared(RECORD).ok().map(Arc::new))
        .flatten();
    let templates = store
        .as_ref()
        .and_then(|s| s.load::<Templates>(RECORD))
        .unwrap_or_default();
    kept(|k| {
        k.get_or_insert(Kept { store, templates });
    });
}

/// Every template; None before they are read.
pub fn read<T>(f: impl FnOnce(&Templates) -> T) -> Option<T> {
    kept(|k| k.as_ref().map(|k| f(&k.templates)))
}

/// Changes the templates with `f` and, if it says they changed, keeps them. False before
/// they are read.
pub fn change(f: impl FnOnce(&mut Templates) -> bool) -> bool {
    let changed = kept(|k| {
        let k = k.as_mut()?;
        f(&mut k.templates).then(|| (k.store.clone(), k.templates.clone()))
    });
    let Some((store, templates)) = changed else {
        return false;
    };
    if let Some(store) = store {
        store.save_soon(RECORD, templates);
    }
    true
}

/// Adds a backup's templates to those here.
pub fn restore(from: Templates) {
    change(|templates| templates.merge(from));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(id: &str, name: &str, account: Option<&str>) -> Template {
        Template {
            id: id.into(),
            name: name.into(),
            account: account.map(str::to_string),
            html: "<p>Hi {project}</p>".into(),
            ..Template::default()
        }
    }

    fn values() -> Values {
        let mut values = Values::default();
        values.recipient(Some("Lima, Ana"), "ana@example.com");
        values.sender(Some("Bo Vu"), "bo@example.com");
        values
    }

    #[test]
    fn fill_should_put_known_values_and_keep_the_rest() {
        assert_eq!(
            fill(
                "{first_name} {last_name}, {my_name}: {project} {date} {cursor}",
                &values(),
                false
            ),
            "Ana Lima, Bo Vu: {project} {date} {cursor}"
        );
    }

    #[test]
    fn fill_should_use_fallback_only_for_a_known_person_without_a_name() {
        let mut nameless = Values::default();
        assert_eq!(
            fill("{first_name|there}", &nameless, false),
            "{first_name|there}"
        );
        nameless.recipient(None, "a@example.com");
        assert_eq!(fill("{first_name|there}", &nameless, false), "there");
    }

    #[test]
    fn fill_should_escape_values_and_not_read_them_again() {
        let mut values = Values::default();
        values.recipient(Some("<b>{date}</b>"), "x@example.com");
        values.date = Some("today".into());
        assert_eq!(
            fill("<p>{name}</p>", &values, true),
            format!("<p>{}</p>", escape("<b>{date}</b>"))
        );
    }

    #[test]
    fn fill_should_leave_code_braces_alone() {
        let text = "a { name } {\n} {<br>} {}";
        assert_eq!(fill(text, &values(), false), text);
    }

    #[test]
    fn left_should_name_app_variables_and_template_fields_only() {
        let templates = [template("1", "A", None)];
        assert_eq!(
            left(
                "{first_name} {project} {other} {date} {project}",
                &templates
            ),
            ["{first_name}", "{project}"]
        );
    }

    #[test]
    fn put_should_refuse_nameless_oversized_and_too_many() {
        let mut all = Templates::default();
        assert!(!all.put(template("1", "  ", None)));
        let mut large = template("1", "A", None);
        large.html = "x".repeat(MOST_HTML + 1);
        assert!(!all.put(large));
        for i in 0..MOST {
            assert!(all.put(template(&i.to_string(), "A", None)));
        }
        assert!(!all.put(template("more", "A", None)));
        assert!(all.put(template("0", "B", None)));
    }

    #[test]
    fn a_backup_should_carry_accounts_by_address() {
        let mut all = Templates::default();
        all.put(template("1", "shared", None));
        all.put(template("2", "work", Some("id-1")));
        all.put(template("3", "gone", Some("id-9")));
        let file = all.for_backup([("id-1", "Ana@Example.com")].into_iter());
        let here = file.by_ids([("id-2", "ana@example.com")].into_iter());
        let accounts: Vec<_> = here.all().iter().map(|t| t.account.as_deref()).collect();
        assert_eq!(accounts, [None, Some("id-2")]);
    }

    #[test]
    fn for_account_should_offer_shared_and_own_templates() {
        let mut all = Templates::default();
        all.put(template("1", "b", None));
        all.put(template("2", "A", Some("work")));
        all.put(template("3", "c", Some("home")));
        let names: Vec<_> = all.for_account("work").map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["A", "b"]);
    }

    #[test]
    fn the_date_should_be_written_in_what_was_written_not_in_the_quote() {
        let quote = "On Monday Ana wrote:\n> Due {date}";
        let html = "<div>Sent {date}</div><div class=\"nimbra-quote\">{date}</div>";
        let mut outgoing = mail::Outgoing {
            subject: "Report {date}".into(),
            body: format!("Sent {{date}}\n\n{quote}"),
            html: Some(html.into()),
            ..Default::default()
        };

        assert!(date(&mut outgoing, Some(quote), "1 May"));

        assert_eq!(outgoing.subject, "Report 1 May");
        assert_eq!(outgoing.body, format!("Sent 1 May\n\n{quote}"));
        assert_eq!(
            outgoing.html.as_deref(),
            Some("<div>Sent 1 May</div><div class=\"nimbra-quote\">{date}</div>")
        );
    }

    #[test]
    fn replacements_should_list_only_what_is_now_known() {
        let mut values = Values::default();
        values.recipient(Some("Ana Lima"), "ana@example.com");

        let found = replacements("Hi {first_name}, {project} {first_name}", &values);

        assert_eq!(found, [("{first_name}".to_string(), "Ana".to_string())]);
    }

    #[test]
    fn a_letters_variables_are_the_known_ones_and_the_templates_own() {
        let own = [template("t", "T", None)];
        let text = "{first_name|there}, {project}: {css} { date }";
        let found: Vec<&str> = marked(text, &own, false)
            .into_iter()
            .map(|range| &text[range])
            .collect();
        assert_eq!(found, ["{first_name|there}", "{project}"]);
        assert_eq!(marked(text, &own, true).len(), 3);
    }
}
