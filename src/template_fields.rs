//! What a template keeps beside its subject and text (`app::templates`): the variables in
//! them, such as `{first_name}`, filled in as it is put into a message, and its From,
//! recipients and account. Those are kept only on this computer, encrypted in an app-wide
//! store of their own (`Store::open_shared`), as notes are, by the template's id.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use nimbra_core::rich::escape;
use nimbra_core::settings::{Settings, Template};
use nimbra_core::{composing, mail, scheduled};
use serde::{Deserialize, Serialize};

use crate::store::Store;

/// The store, and the record in it that held whole templates before the settings did.
const STORE: &str = "templates";
/// The record the fields are kept under.
const RECORD: &str = "fields";
/// The longest variable looked for, between its braces.
const MOST_TOKEN: usize = 60;
/// The text of a template with none: one without any is not kept.
pub const NO_TEXT: &str = "<p>{cursor}</p>";

/// A template's From, recipients and account.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fields {
    /// The one account it is offered in; None: all of them.
    pub account: Option<String>,
    /// The address a new message from it goes out from.
    pub from: Option<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
}

impl Fields {
    /// Whether the template is offered to a message from `account`.
    pub fn offered_in(&self, account: &str) -> bool {
        self.account.as_deref().is_none_or(|own| own == account)
    }
}

/// Every template's fields, by its id. One with none is left out.
pub type AllFields = HashMap<String, Fields>;

/// `all` with each one's account renamed; those `rename` does not know go.
fn with_accounts(all: &AllFields, rename: impl Fn(&str) -> Option<String>) -> AllFields {
    all.iter()
        .filter_map(|(id, fields)| {
            let account = match &fields.account {
                Some(own) => Some(rename(own)?),
                None => None,
            };
            let fields = Fields {
                account,
                ..fields.clone()
            };
            Some((id.clone(), fields))
        })
        .collect()
}

/// The fields for a backup, their accounts by address (`accounts`: id and address): an
/// account has another id on another computer.
pub fn for_backup<'a>(accounts: impl Iterator<Item = (&'a str, &'a str)>) -> AllFields {
    let accounts: Vec<_> = accounts.collect();
    let all = kept(|k| k.as_ref().map(|k| k.fields.clone())).unwrap_or_default();
    with_accounts(&all, |own| {
        let found = accounts.iter().find(|(id, _)| *id == own);
        found.map(|(_, address)| address.trim().to_lowercase())
    })
}

/// Gives the templates a backup added their fields (`for_backup`), the accounts by the ids
/// `accounts` have here. A template's id is another one here: it is found by what it says,
/// under its name or that name numbered. One that has fields here keeps them.
pub fn restore<'a>(
    file: &AllFields,
    in_file: &[Template],
    here: &[Template],
    accounts: impl Iterator<Item = (&'a str, &'a str)>,
) {
    let accounts: Vec<_> = accounts.collect();
    let file = with_accounts(file, |own| {
        let mut all = accounts.iter();
        let found = all.find(|(_, address)| address.trim().eq_ignore_ascii_case(own));
        found.map(|(id, _)| id.to_string())
    });
    for theirs in in_file {
        let Some(fields) = file.get(&theirs.id) else {
            continue;
        };
        let ours = here.iter().find(|t| {
            t.subject == theirs.subject
                && t.html == theirs.html
                && t.name.starts_with(&theirs.name)
                && self::fields(&t.id) == Fields::default()
        });
        if let Some(ours) = ours {
            set(&ours.id, fields.clone());
        }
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
fn marked(text: &str, names: &[String], any: bool) -> Vec<std::ops::Range<usize>> {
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
    marked(
        text,
        &NAMES.lock().unwrap_or_else(PoisonError::into_inner),
        false,
    )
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

/// A template as this app kept it before the settings did.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Old {
    name: String,
    subject: String,
    html: String,
    #[serde(flatten)]
    fields: Fields,
}

/// Puts the `old` templates into the `settings`, each under a name no other has. One already
/// there (the app quit before `old_moved`) is not added again. Those that did not fit.
pub fn move_old(old: Vec<Old>, settings: &mut Settings) -> Vec<Old> {
    old.into_iter()
        .filter(|old| {
            let name = (1..)
                .map(|n| match n {
                    1 => old.name.clone(),
                    n => format!("{} {n}", old.name),
                })
                .find(|name| settings.template_named(name).is_none())
                .unwrap_or_default();
            let html = if nimbra_core::signature::to_text(&old.html).trim().is_empty()
                && !old.html.contains("<img")
            {
                NO_TEXT
            } else {
                &old.html
            };
            let Ok(id) = settings.save_template(&name, &old.name, &old.subject, html) else {
                return true;
            };
            let added = settings.template(&id).cloned().unwrap_or_default();
            let twin = settings.templates.iter().find(|t| {
                t.id != id
                    && t.name == old.name
                    && t.subject == added.subject
                    && t.html == added.html
            });
            match twin.map(|t| t.id.clone()) {
                Some(twin) => {
                    settings.delete_template(&id);
                    set(&twin, old.fields.clone());
                }
                None => set(&id, old.fields.clone()),
            }
            false
        })
        .collect()
}

/// After `move_old`, once what it changed is on the disk: only what did not fit (`left`) is
/// still kept the old way. Blocking.
pub fn old_moved(left: &[Old]) {
    let Some(store) = kept(|k| k.as_ref().and_then(|k| k.store.clone())) else {
        return;
    };
    let saved = nimbra_core::settings::flush()
        && crate::store::flush(Instant::now() + Duration::from_secs(3));
    if !saved {
        return;
    }
    if left.is_empty() {
        store.remove(STORE);
    } else if let Err(error) = store.save(STORE, &left) {
        eprintln!("nimbra: could not keep the templates with no room: {error:#}");
    }
}

struct Kept {
    store: Option<Arc<Store>>,
    fields: AllFields,
}

/// None until read from the store (`load`).
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
/// The variables the templates use, for `marked_in_a_letter`.
static NAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn kept<T>(f: impl FnOnce(&mut Option<Kept>) -> T) -> T {
    f(&mut KEPT.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Reads the fields from their store, once, and says so (`Event::TemplateFields`). Blocking
/// (the keychain): off the main thread. Test copies and screenshots keep theirs in memory.
pub fn load() {
    if kept(|k| k.is_some()) {
        return;
    }
    let store = (crate::window_frame::kept() && !cfg!(test))
        .then(|| Store::open_shared(STORE).ok().map(Arc::new))
        .flatten();
    let read = store.as_ref();
    let fields = read.and_then(|s| s.load(RECORD)).unwrap_or_default();
    let old = read.and_then(|s| s.load(STORE)).unwrap_or_default();
    kept(|k| {
        k.get_or_insert(Kept { store, fields });
    });
    crate::integration::post(crate::integration::Event::TemplateFields(old));
}

/// The fields of the template `id`; none before they are read.
pub fn fields(id: &str) -> Fields {
    kept(|k| k.as_ref()?.fields.get(id).cloned()).unwrap_or_default()
}

/// Changes every template's fields with `f`, and keeps them when they are others now.
fn change(f: impl FnOnce(&mut AllFields)) {
    let changed = kept(|k| {
        let k = k.as_mut()?;
        let was = k.fields.clone();
        f(&mut k.fields);
        (k.fields != was).then(|| (k.store.clone(), k.fields.clone()))
    });
    if let Some((Some(store), fields)) = changed {
        store.save_soon(RECORD, fields);
    }
}

/// Keeps `fields` for the template `id`.
pub fn set(id: &str, fields: Fields) {
    change(|all| {
        if fields == Fields::default() {
            all.remove(id);
        } else {
            all.insert(id.to_string(), fields);
        }
    });
}

/// Forgets the fields of templates that are no more. Not as one is deleted: Undo brings it
/// back with them.
pub fn forget_others(templates: &[Template]) {
    // No templates at all may be settings that could not be read.
    if !templates.is_empty() {
        change(|all| all.retain(|id, _| templates.iter().any(|t| t.id == *id)));
    }
}

/// Keeps the names of the variables the templates use, for `marked_in_a_letter`.
pub fn note_names(templates: &[Template]) {
    *NAMES.lock().unwrap_or_else(PoisonError::into_inner) = names(templates);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(id: &str, name: &str) -> Template {
        Template {
            id: id.into(),
            name: name.into(),
            subject: String::new(),
            html: "<p>Hi {project}</p>".into(),
        }
    }

    fn to(address: &str) -> Fields {
        Fields {
            to: vec![address.into()],
            ..Fields::default()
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
        let templates = [template("1", "A")];
        assert_eq!(
            left(
                "{first_name} {project} {other} {date} {project}",
                &templates
            ),
            ["{first_name}", "{project}"]
        );
    }

    #[test]
    fn a_backup_should_carry_accounts_by_address_and_find_the_new_id() {
        load();
        let of = |account: &str| Fields {
            account: Some(account.into()),
            ..Fields::default()
        };
        set("backup-1", of("id-1"));
        set("backup-9", of("id-9"));
        let file = for_backup([("id-1", "Ana@Example.com")].into_iter());
        assert_eq!(file.get("backup-1"), Some(&of("ana@example.com")));
        assert!(!file.contains_key("backup-9"), "its account is not known");

        let here = [
            template("backup-other", "Other"),
            template("backup-2", "Work 2"),
        ];
        restore(
            &file,
            &[template("backup-1", "Work")],
            &here,
            [("id-2", "ana@example.com")].into_iter(),
        );
        assert_eq!(fields("backup-2"), of("id-2"));
        assert_eq!(fields("backup-other"), Fields::default());
    }

    #[test]
    fn a_template_is_offered_in_its_own_account_or_in_all() {
        let work = Fields {
            account: Some("work".into()),
            ..Fields::default()
        };
        assert!(work.offered_in("work"));
        assert!(!work.offered_in("home"));
        assert!(Fields::default().offered_in("home"));
    }

    #[test]
    fn old_templates_move_once_with_their_fields() {
        load();
        let old: Vec<Old> = serde_json::from_value(serde_json::json!([
            {"id": "t1", "name": "Intro", "to": ["ana@example.com"], "html": "<p>Hi</p>"},
            {"id": "t2", "name": "Empty", "account": null, "html": ""},
        ]))
        .expect("the old record");
        let mut settings = Settings::default();
        settings
            .save_template("Intro", "Untitled", "", "<p>Another</p>")
            .expect("saved");

        assert!(move_old(old.clone(), &mut settings).is_empty());

        let names: Vec<_> = settings.templates.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Intro", "Intro 2", "Empty"]);
        let moved = settings
            .template_named("Intro 2")
            .expect("moved")
            .id
            .clone();
        assert_eq!(fields(&moved), to("ana@example.com"));

        assert!(move_old(old[1..].to_vec(), &mut settings).is_empty());
        assert_eq!(settings.templates.len(), 3, "not added again");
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
        let own = names(&[template("t", "T")]);
        let text = "{first_name|there}, {project}: {css} { date }";
        let found: Vec<&str> = marked(text, &own, false)
            .into_iter()
            .map(|range| &text[range])
            .collect();
        assert_eq!(found, ["{first_name|there}", "{project}"]);
        assert_eq!(marked(text, &own, true).len(), 3);
    }
}
