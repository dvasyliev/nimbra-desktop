//! Senders whose conversations take one row in the inbox ("Group mail from"): the
//! addresses and domains picked, for every account alike, and the rules that say which one
//! a sender falls under. Kept next to the settings.

pub use nimbra_core::remote_images::normalize;
use nimbra_core::remote_images::{MAX_ENTRIES, entry};
use std::collections::HashSet;

/// What "Group mail from" offers for a sender.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Off,
    Address,
    Domain,
}

/// The entry `address` is grouped under: its own, or its domain's. A subdomain is a domain
/// of its own (`mail.stripe.com` is not in `stripe.com`).
pub fn group_of<'a>(entries: &'a [String], address: &str) -> Option<&'a str> {
    let address = entry(address, false)?;
    let domain = address.rsplit_once('@')?.1;
    entries
        .iter()
        .map(String::as_str)
        .find(|kept| *kept == address || *kept == domain)
}

/// `group_of` for many senders at once: the entries as a set, so each is found without going
/// through them all.
pub fn group_in<'a>(entries: &HashSet<&'a str>, address: &str) -> Option<&'a str> {
    let address = entry(address, false)?;
    let domain = address.rsplit_once('@')?.1;
    entries
        .get(address.as_str())
        .or_else(|| entries.get(domain))
        .copied()
}

/// The domain "Everyone at" offers for `address`: none for a personal mail provider's.
pub fn domain_of(address: &str) -> Option<String> {
    entry(address, true)
}

/// The entries once `choice` is made for `address`. It replaces what held for the sender
/// before, and a domain takes in the addresses grouped at it.
pub fn choose(entries: &[String], address: &str, choice: Choice) -> Vec<String> {
    let added = match choice {
        Choice::Off => None,
        Choice::Address => entry(address, false),
        Choice::Domain => domain_of(address),
    };
    if choice != Choice::Off && added.is_none() {
        return entries.to_vec();
    }
    let held = group_of(entries, address);
    let mut kept: Vec<String> = entries
        .iter()
        .filter(|kept| Some(kept.as_str()) != held)
        .filter(|kept| choice != Choice::Domain || domain_of(kept) != added)
        .cloned()
        .collect();
    if added.is_some() && kept.len() >= MAX_ENTRIES {
        return entries.to_vec();
    }
    kept.extend(added);
    kept
}

fn path() -> Option<std::path::PathBuf> {
    crate::folders::data_file("grouped.json")
}

fn read(bytes: &[u8]) -> Vec<String> {
    serde_json::from_slice(bytes)
        .map(|entries: Vec<String>| normalize(&entries))
        .unwrap_or_default()
}

pub fn load() -> Vec<String> {
    crate::window_frame::kept()
        .then(path)
        .flatten()
        .and_then(|path| std::fs::read(path).ok())
        .map(|bytes| read(&bytes))
        .unwrap_or_default()
}

static SAVING: crate::folders::Latest<Vec<String>> = crate::folders::Latest::new();

/// The entries just changed: what the next `save` writes.
pub fn changed(entries: &[String]) {
    SAVING.set(entries.to_vec());
}

/// Blocking: call it off the main thread.
pub fn save() {
    let Some(path) = path().filter(|_| crate::window_frame::kept()) else {
        return;
    };
    if SAVING.write(&path, serde_json::to_vec).is_err() {
        eprintln!("nimbra: could not save the grouped senders");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(list: &[&str]) -> Vec<String> {
        list.iter().map(|e| e.to_string()).collect()
    }

    #[test]
    fn an_address_is_grouped_whatever_its_case() {
        let grouped = choose(&[], "News@Linear.App", Choice::Address);
        assert_eq!(grouped, ["news@linear.app"]);
        assert_eq!(
            group_of(&grouped, "NEWS@linear.app"),
            Some("news@linear.app")
        );
        assert_eq!(group_of(&grouped, "team@linear.app"), None);
        assert_eq!(group_of(&grouped, ""), None);
    }

    #[test]
    fn a_domain_takes_everyone_at_it_and_no_subdomain() {
        let grouped = entries(&["stripe.com"]);
        assert_eq!(group_of(&grouped, "a@stripe.com"), Some("stripe.com"));
        assert_eq!(group_of(&grouped, "b@Stripe.com"), Some("stripe.com"));
        assert_eq!(group_of(&grouped, "a@mail.stripe.com"), None);
        assert_eq!(group_of(&grouped, "a@notstripe.com"), None);
    }

    #[test]
    fn a_domain_takes_in_the_addresses_grouped_at_it() {
        let before = entries(&[
            "a@stripe.com",
            "x@linear.app",
            "b@stripe.com",
            "c@mail.stripe.com",
        ]);
        assert_eq!(
            choose(&before, "a@stripe.com", Choice::Domain),
            ["x@linear.app", "c@mail.stripe.com", "stripe.com"]
        );
    }

    #[test]
    fn one_address_takes_the_place_of_its_domain() {
        let before = entries(&["stripe.com", "x@linear.app"]);
        assert_eq!(
            choose(&before, "a@stripe.com", Choice::Address),
            ["x@linear.app", "a@stripe.com"]
        );
    }

    #[test]
    fn off_takes_away_whatever_holds_for_the_sender() {
        let before = entries(&["stripe.com", "x@linear.app", "y@linear.app"]);
        assert_eq!(
            choose(&before, "a@stripe.com", Choice::Off),
            ["x@linear.app", "y@linear.app"]
        );
        assert_eq!(
            choose(&before, "x@linear.app", Choice::Off),
            ["stripe.com", "y@linear.app"]
        );
        assert_eq!(choose(&before, "z@else.org", Choice::Off), before);
    }

    #[test]
    fn a_personal_mail_provider_has_no_domain_to_group() {
        assert_eq!(domain_of("Ada@Stripe.com").as_deref(), Some("stripe.com"));
        assert_eq!(domain_of("ada@gmail.com"), None);
        assert_eq!(domain_of("not an address"), None);
        let before = entries(&["ada@gmail.com"]);
        assert_eq!(choose(&before, "ada@gmail.com", Choice::Domain), before);
    }

    #[test]
    fn at_the_most_entries_kept_another_leaves_the_rest_as_they_were() {
        let full: Vec<String> = (0..MAX_ENTRIES).map(|n| format!("a{n}@b.com")).collect();
        assert_eq!(choose(&full, "new@c.com", Choice::Address), full);
    }

    #[test]
    fn looked_up_in_a_set_a_sender_falls_under_the_same_entry() {
        let grouped = entries(&["stripe.com", "news@linear.app"]);
        let set = grouped.iter().map(String::as_str).collect();
        let senders = [
            "A@Stripe.com",
            "news@linear.app",
            "team@linear.app",
            "a@mail.stripe.com",
            "",
        ];
        for address in senders {
            assert_eq!(
                group_in(&set, address),
                group_of(&grouped, address),
                "{address:?}"
            );
        }
    }

    #[test]
    fn a_damaged_file_reads_as_nobody_grouped() {
        assert!(read(b"{not json").is_empty());
        assert!(read(br#"{"a":1}"#).is_empty());
        assert_eq!(
            read(br#"["Stripe.com","stripe.com","gmail.com","nonsense"]"#),
            ["stripe.com"]
        );
    }
}
