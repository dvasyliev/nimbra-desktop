//! Senders whose new mail goes to the Priority section at the top of the inbox: the
//! addresses picked, for every account alike, and the rules that say which conversations
//! are there. The senders are kept next to the settings, the conversations with their
//! account (`prioritizing.rs`).

use crate::data::{self, Row};
use nimbra_core::mail::{Authenticity, Person};
use nimbra_core::remote_images::{MAX_ENTRIES, entry};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// The conversations' record in an account's store.
pub const RECORD: &str = "priority";
/// The most conversations kept per account, the newest ones.
const MOST_KEPT: usize = 2_000;

/// The priority senders: each address in lower case, and since when (ms). Only mail that
/// came after that goes to Priority by itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "BTreeMap<String, i64>")]
pub struct Senders(BTreeMap<String, i64>);

impl From<BTreeMap<String, i64>> for Senders {
    fn from(read: BTreeMap<String, i64>) -> Self {
        let valid = read
            .into_iter()
            .filter_map(|(address, since)| Some((entry(&address, false)?, since)));
        Senders(valid.take(MAX_ENTRIES).collect())
    }
}

impl Senders {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn addresses(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    pub fn since(&self, address: &str) -> Option<i64> {
        if self.0.is_empty() {
            return None;
        }
        self.0.get(&address.trim().to_lowercase()).copied()
    }

    /// Whether it changed anything: not for what is no address, one there already, or once
    /// the list is full.
    pub fn add(&mut self, address: &str, since: i64) -> bool {
        let Some(address) = entry(address, false) else {
            return false;
        };
        if self.0.len() >= MAX_ENTRIES || self.0.contains_key(&address) {
            return false;
        }
        self.0.insert(address, since);
        true
    }

    /// Since when it was one, if it was.
    pub fn remove(&mut self, address: &str) -> Option<i64> {
        self.0.remove(&address.trim().to_lowercase())
    }

    /// Whether mail from `address` is let through as a priority sender's: never mail that
    /// failed the check of who sent it.
    pub fn let_in(&self, address: &str, authenticity: Authenticity) -> bool {
        authenticity != Authenticity::Fail && self.since(address).is_some()
    }
}

/// What is known of a conversation's place in Priority.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub how: How,
    /// When its latest message had come by then (ms).
    pub at: i64,
    /// Whether it had the Priority label on the server when last looked (`priority_sync.rs`).
    #[serde(default)]
    pub labeled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// Marked as priority by hand: there until it is taken out.
    Marked,
    /// Mail came from `by`, a priority sender since `since`: there while they are one, so
    /// one picked again later does not bring back what came before.
    Came { by: String, since: i64 },
    /// Taken out: until newer mail comes from a priority sender.
    Out,
}

impl Kept {
    pub fn holds(&self, senders: &Senders) -> bool {
        match &self.how {
            How::Marked => true,
            How::Came { by, since } => senders.since(by) == Some(*since),
            How::Out => false,
        }
    }
}

/// An account's conversations, by their key (`message_window::key_of`).
pub type Conversations = HashMap<String, Kept>;

/// The newest message a priority sender wrote in a conversation since they are one: who,
/// and when it came. While it is listed without its messages only the latest is known.
pub fn arrival(row: &Row, senders: &Senders) -> Option<(String, i64)> {
    if senders.is_empty() {
        return None;
    }
    let came = |from: &Person, at: i64, authenticity: Authenticity| {
        let since = senders.since(&from.address)?;
        (at > since && authenticity != Authenticity::Fail)
            .then(|| (from.address.trim().to_lowercase(), at))
    };
    if !row.loaded {
        let from = data::latest_writer(row).filter(|_| !data::own_copy(row))?;
        return came(from, row.timestamp_ms, row.authenticity);
    }
    let latest = (&row.header, row.timestamp_ms);
    let earlier = row.earlier.iter().map(|e| (&e.header, e.header.date_ms));
    std::iter::once(latest)
        .chain(earlier)
        .filter(|(header, _)| !header.own_copy && !header.draft)
        .find_map(|(header, at)| came(&header.from, at, header.authenticity))
}

/// The record of a conversation once `arrival` is known, when it is another than `kept`.
pub fn noted(
    kept: Option<&Kept>,
    arrival: Option<(String, i64)>,
    latest: i64,
    senders: &Senders,
) -> Option<Kept> {
    let (by, at) = arrival?;
    let stays = kept.is_some_and(|kept| match kept.how {
        How::Out => at <= kept.at,
        _ => kept.holds(senders),
    });
    if stays {
        return None;
    }
    let since = senders.since(&by)?;
    Some(Kept {
        how: How::Came { by, since },
        at: latest,
        labeled: false,
    })
}

/// Who wrote the newest message that is not the account's own (`own`, its addresses).
pub fn writer<'a>(row: &'a Row, own: &[String]) -> Option<&'a Person> {
    let headers = std::iter::once(&row.header).chain(row.earlier.iter().map(|e| &e.header));
    headers
        .filter(|header| !header.own_copy && !header.draft)
        .map(|header| &header.from)
        .chain(&row.cast.senders)
        .find(|person| {
            let address = person.address.trim();
            entry(address, false).is_some() && !own.iter().any(|o| o.eq_ignore_ascii_case(address))
        })
}

/// Leaves out the oldest past `MOST_KEPT`.
pub fn trim(kept: &mut Conversations) {
    if kept.len() <= MOST_KEPT {
        return;
    }
    let mut dates: Vec<i64> = kept.values().map(|k| k.at).collect();
    dates.sort_unstable_by_key(|at| std::cmp::Reverse(*at));
    let oldest = dates[MOST_KEPT - 1];
    kept.retain(|_, k| k.at >= oldest);
}

fn path() -> Option<std::path::PathBuf> {
    crate::folders::data_file("priority.json")
}

fn read(bytes: &[u8]) -> Senders {
    serde_json::from_slice(bytes).unwrap_or_default()
}

pub fn load() -> Senders {
    crate::window_frame::kept()
        .then(path)
        .flatten()
        .and_then(|path| std::fs::read(path).ok())
        .map(|bytes| read(&bytes))
        .unwrap_or_default()
}

static SAVING: crate::folders::Latest<Senders> = crate::folders::Latest::new();

/// The senders just changed: what the next `save` writes.
pub fn changed(senders: &Senders) {
    SAVING.set(senders.clone());
}

/// Blocking: call it off the main thread.
pub fn save() {
    let Some(path) = path().filter(|_| crate::window_frame::kept()) else {
        return;
    };
    if SAVING.write(&path, serde_json::to_vec).is_err() {
        eprintln!("nimbra: could not save the priority senders");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nimbra_core::listing::{Earlier, Header};

    const ANA: &str = "ana@example.com";

    fn senders(list: &[(&str, i64)]) -> Senders {
        let mut senders = Senders::default();
        for (address, since) in list {
            assert!(senders.add(address, *since));
        }
        senders
    }

    fn person(address: &str) -> Person {
        Person {
            name: String::new(),
            address: address.into(),
        }
    }

    fn header(from: &str, at: i64) -> Header {
        Header {
            from: person(from),
            date_ms: at,
            ..Header::default()
        }
    }

    /// Listed without its messages.
    fn row(from: &str, at: i64) -> Row {
        Row {
            header: header(from, at),
            timestamp_ms: at,
            ..Row::default()
        }
    }

    /// Opened: its messages, the latest first.
    fn opened(messages: Vec<Header>) -> Row {
        let mut messages = messages.into_iter();
        let latest = messages.next().unwrap();
        let earlier: Vec<Earlier> = messages
            .map(|header| Earlier {
                header,
                ..Default::default()
            })
            .collect();
        Row {
            timestamp_ms: latest.date_ms,
            header: latest,
            earlier: earlier.into(),
            loaded: true,
            ..Row::default()
        }
    }

    fn came(by: &str, since: i64, at: i64) -> Kept {
        let by = by.into();
        Kept {
            how: How::Came { by, since },
            at,
            labeled: false,
        }
    }

    #[test]
    fn mail_that_came_since_the_sender_was_picked_goes_in() {
        let senders = senders(&[("Ana@Example.com", 100)]);
        assert_eq!(arrival(&row(ANA, 101), &senders), Some((ANA.into(), 101)));
        assert_eq!(
            arrival(&row("ANA@example.com", 101), &senders),
            Some((ANA.into(), 101))
        );
        assert_eq!(arrival(&row(ANA, 100), &senders), None);
        assert_eq!(arrival(&row("ben@example.com", 101), &senders), None);
        assert_eq!(arrival(&row(ANA, 101), &Senders::default()), None);
    }

    #[test]
    fn a_forged_sender_does_not_go_in_and_an_unchecked_one_does() {
        let senders = senders(&[(ANA, 100)]);
        let mut mail = row(ANA, 101);
        assert_eq!(mail.authenticity, Authenticity::Unknown);
        assert!(arrival(&mail, &senders).is_some());
        mail.authenticity = Authenticity::Fail;
        assert_eq!(arrival(&mail, &senders), None);
        assert!(!senders.let_in(ANA, Authenticity::Fail));
        assert!(senders.let_in("Ana@example.com", Authenticity::Unknown));
    }

    #[test]
    fn a_reply_or_a_draft_of_mine_is_no_mail_from_them() {
        let senders = senders(&[(ANA, 100)]);
        let mut mail = row(ANA, 101);
        mail.header.own_copy = true;
        assert_eq!(arrival(&mail, &senders), None);
        let draft = Header {
            draft: true,
            ..header(ANA, 102)
        };
        assert_eq!(arrival(&opened(vec![draft]), &senders), None);
    }

    #[test]
    fn an_opened_conversation_is_looked_through_to_their_message() {
        let senders = senders(&[(ANA, 100)]);
        let mine = Header {
            own_copy: true,
            ..header("me@example.com", 103)
        };
        let mail = opened(vec![mine.clone(), header(ANA, 102), header(ANA, 90)]);
        assert_eq!(arrival(&mail, &senders), Some((ANA.into(), 102)));
        let before = opened(vec![mine, header(ANA, 90)]);
        assert_eq!(arrival(&before, &senders), None);
    }

    #[test]
    fn a_marked_conversation_needs_no_sender() {
        let marked = Kept {
            how: How::Marked,
            at: 5,
            labeled: false,
        };
        assert!(marked.holds(&Senders::default()));
        let senders = senders(&[(ANA, 1)]);
        assert_eq!(
            noted(Some(&marked), Some((ANA.into(), 9)), 9, &senders),
            None
        );
    }

    #[test]
    fn what_came_goes_with_its_sender_and_does_not_return_with_them() {
        let mut senders = senders(&[(ANA, 100)]);
        let kept = noted(None, Some((ANA.into(), 101)), 101, &senders).unwrap();
        assert_eq!(kept, came(ANA, 100, 101));
        assert!(kept.holds(&senders));
        assert_eq!(senders.remove("ANA@example.com"), Some(100));
        assert!(!kept.holds(&senders));
        assert!(senders.add(ANA, 200));
        assert!(!kept.holds(&senders));
        // Undo puts them back as they were.
        senders.remove(ANA);
        assert!(senders.add(ANA, 100));
        assert!(kept.holds(&senders));
    }

    #[test]
    fn someone_elses_mail_leaves_what_came_as_it_is() {
        let senders = senders(&[(ANA, 100), ("ben@example.com", 100)]);
        let kept = came(ANA, 100, 101);
        assert_eq!(noted(Some(&kept), None, 105, &senders), None);
        let ben = Some(("ben@example.com".into(), 105));
        assert_eq!(noted(Some(&kept), ben, 105, &senders), None);
    }

    #[test]
    fn one_taken_out_waits_for_newer_mail() {
        let senders = senders(&[(ANA, 100)]);
        let out = Kept {
            how: How::Out,
            at: 110,
            labeled: false,
        };
        assert!(!out.holds(&senders));
        assert_eq!(
            noted(Some(&out), Some((ANA.into(), 110)), 110, &senders),
            None
        );
        assert_eq!(
            noted(Some(&out), Some((ANA.into(), 111)), 111, &senders),
            Some(came(ANA, 100, 111))
        );
    }

    #[test]
    fn the_writer_is_whoever_else_wrote_last() {
        let own = ["Me@example.com".to_string()];
        let mine = Header {
            own_copy: true,
            ..header("me@example.com", 3)
        };
        let mail = opened(vec![mine.clone(), header(ANA, 2)]);
        assert_eq!(writer(&mail, &own).unwrap().address, ANA);
        let mut listed = row("me@example.com", 3);
        listed.cast.senders = vec![person("me@example.com"), person(ANA)];
        assert_eq!(writer(&listed, &own).unwrap().address, ANA);
        assert!(writer(&opened(vec![mine]), &own).is_none());
        assert!(writer(&row("", 1), &own).is_none());
    }

    #[test]
    fn a_damaged_file_reads_as_no_senders() {
        assert!(read(b"{not json").is_empty());
        assert!(read(br#"["ana@example.com"]"#).is_empty());
        let kept = read(br#"{"Ana@Example.com":7,"nonsense":1}"#);
        assert_eq!(kept, senders(&[(ANA, 7)]));
        let written = serde_json::to_vec(&kept).unwrap();
        assert_eq!(read(&written), kept);
    }

    #[test]
    fn no_more_senders_and_conversations_are_kept_than_the_most() {
        let mut full = Senders::default();
        for n in 0..MAX_ENTRIES {
            assert!(full.add(&format!("a{n}@b.com"), 1));
        }
        assert!(!full.add(ANA, 1) && full.since(ANA).is_none());
        let mut kept: Conversations = (0..MOST_KEPT as i64 + 5)
            .map(|at| (at.to_string(), came(ANA, 0, at)))
            .collect();
        trim(&mut kept);
        assert_eq!(kept.len(), MOST_KEPT);
        assert!(!kept.contains_key("4") && kept.contains_key("5"));
    }

    #[test]
    fn a_conversations_record_is_read_as_it_was_written() {
        let kept: Conversations = [
            ("a".to_string(), came(ANA, 1, 2)),
            (
                "b".to_string(),
                Kept {
                    how: How::Out,
                    at: 3,
                    labeled: false,
                },
            ),
        ]
        .into();
        let written = serde_json::to_vec(&kept).unwrap();
        assert_eq!(
            serde_json::from_slice::<Conversations>(&written).unwrap(),
            kept
        );
    }
}
