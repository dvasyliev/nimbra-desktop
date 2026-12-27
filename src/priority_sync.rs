//! Priority kept in Gmail: the label `Priority` on a conversation in it, and one label
//! `Priority/<address>` for each priority sender. What is here, on the server and what was
//! seen there last time are merged; no I/O, `priority_labels.rs` does it.

use crate::priority_senders::{How, Kept, Senders};
use std::collections::BTreeSet;

/// The label of the conversations in Priority, and the one the senders' labels sit in.
pub const BASE: &str = "Priority";

/// What to change so that the senders here and their labels agree.
#[derive(Debug, Default, PartialEq)]
pub struct SenderPlan {
    pub add_here: Vec<String>,
    pub remove_here: Vec<String>,
    pub create: Vec<String>,
    pub delete: Vec<String>,
}

/// `server` is `None` with no `Priority` label: everything here is made again, as that is
/// no removal of each sender.
pub fn senders_plan(
    here: &BTreeSet<String>,
    server: Option<&BTreeSet<String>>,
    seen: &BTreeSet<String>,
) -> SenderPlan {
    let mut plan = SenderPlan::default();
    let Some(server) = server else {
        plan.create = here.iter().cloned().collect();
        return plan;
    };
    for address in here.difference(server) {
        let list = if seen.contains(address) {
            &mut plan.remove_here
        } else {
            &mut plan.create
        };
        list.push(address.clone());
    }
    for address in server.difference(here) {
        let list = if seen.contains(address) {
            &mut plan.delete
        } else {
            &mut plan.add_here
        };
        list.push(address.clone());
    }
    plan
}

/// What a conversation's record and its label need.
#[derive(Debug, PartialEq)]
pub enum Step {
    Nothing,
    /// The label changed on the server: the record to keep.
    Adopt(Kept),
    /// It changed here: put the label on, or take it off.
    Push {
        add: bool,
    },
}

pub fn conversation_step(
    kept: Option<&Kept>,
    has_label: bool,
    latest: i64,
    senders: &Senders,
) -> Step {
    let labeled = kept.is_some_and(|kept| kept.labeled);
    let holds = kept.is_some_and(|kept| kept.holds(senders));
    if has_label != labeled {
        // Labeled elsewhere while already here: it stays in as it was.
        if let Some(kept) = kept.filter(|_| has_label && holds) {
            return Step::Adopt(Kept {
                labeled: true,
                ..kept.clone()
            });
        }
        let how = if has_label { How::Marked } else { How::Out };
        return Step::Adopt(Kept {
            how,
            at: latest,
            labeled: has_label,
        });
    }
    if holds == has_label {
        Step::Nothing
    } else {
        Step::Push { add: holds }
    }
}

/// `new`, what an action or Undo keeps in place of `old`: it says nothing of the server, so
/// what is known of the label stays.
pub fn carried(old: Option<&Kept>, new: Option<Kept>) -> Option<Kept> {
    let labeled = old.is_some_and(|old| old.labeled);
    match new {
        Some(new) => Some(Kept { labeled, ..new }),
        // Forgotten while its label is on: taken out, so the label comes off.
        None => old.filter(|_| labeled).map(|old| Kept {
            how: How::Out,
            ..old.clone()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(ToString::to_string).collect()
    }

    fn plan(add: &[&str], remove: &[&str], create: &[&str], delete: &[&str]) -> SenderPlan {
        let v = |l: &[&str]| l.iter().map(ToString::to_string).collect();
        SenderPlan {
            add_here: v(add),
            remove_here: v(remove),
            create: v(create),
            delete: v(delete),
        }
    }

    fn kept(how: How, labeled: bool) -> Kept {
        Kept {
            how,
            at: 1,
            labeled,
        }
    }

    #[test]
    fn senders_are_merged_from_both_sides() {
        let a = &["a@x.com"][..];
        let none = &[][..];
        let run = |here, server, seen| senders_plan(&s(here), Some(&s(server)), &s(seen));
        assert_eq!(run(a, none, none), plan(none, none, a, none));
        assert_eq!(run(none, a, none), plan(a, none, none, none));
        assert_eq!(run(a, none, a), plan(none, a, none, none));
        assert_eq!(run(none, a, a), plan(none, none, none, a));
    }

    #[test]
    fn a_missing_priority_label_removes_no_sender() {
        let a = s(&["a@x.com"]);
        assert_eq!(
            senders_plan(&a, None, &a),
            plan(&[], &[], &["a@x.com"], &[])
        );
    }

    #[test]
    fn a_conversation_follows_whichever_side_changed() {
        let senders = Senders::default();
        let step = |kept: Option<Kept>, has| conversation_step(kept.as_ref(), has, 1, &senders);
        let adopt = |how, labeled| Step::Adopt(kept(how, labeled));
        assert_eq!(step(None, false), Step::Nothing);
        assert_eq!(step(None, true), adopt(How::Marked, true));
        let marked = |labeled| Some(kept(How::Marked, labeled));
        let out = |labeled| Some(kept(How::Out, labeled));
        assert_eq!(step(marked(false), false), Step::Push { add: true });
        assert_eq!(step(marked(true), false), adopt(How::Out, false));
        assert_eq!(step(marked(true), true), Step::Nothing);
        assert_eq!(step(out(true), true), Step::Push { add: false });
        assert_eq!(step(out(false), true), adopt(How::Marked, true));
        assert_eq!(step(out(false), false), Step::Nothing);
    }

    #[test]
    fn an_action_keeps_what_is_known_of_the_label() {
        let old = kept(How::Marked, true);
        let out = Some(kept(How::Out, false));
        assert_eq!(carried(Some(&old), out), Some(kept(How::Out, true)));
        assert_eq!(carried(Some(&old), None), Some(kept(How::Out, true)));
        assert_eq!(carried(None, None), None);
    }

    #[test]
    fn a_record_from_before_labels_has_none() {
        let read: Kept = serde_json::from_str(r#"{"how":"marked","at":1}"#).unwrap();
        assert_eq!(read, kept(How::Marked, false));
    }
}
