//! The Priority section at the top of the inbox: what goes in, what takes it out, and Undo
//! (in GPUI's test app, with a server in memory, as `app_tests`).

use super::app_tests::{OneApp, as_gmail_imap, launched_with};
use super::list::Section;
use super::*;
use nimbra_core::mail::Provider;
use nimbra_core::testing::Fake;

type Launched<'a> = (
    OneApp,
    Arc<Fake>,
    Entity<Nimbra>,
    &'a mut gpui::VisualTestContext,
);

fn settle(cx: &mut gpui::VisualTestContext) {
    for _ in 0..10 {
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
    }
}

fn mail_from(id: &str, from: &str, at: i64) -> mail::Summary {
    let mut thread = Fake::thread(id, &["INBOX"], at);
    thread.sender_address = from.into();
    // The fake's search matches the subject.
    thread.subject = format!("{id} from:{from}");
    thread.people = vec![mail::Met {
        from: person(from),
        ..Default::default()
    }];
    thread
}

fn person(address: &str) -> mail::Person {
    mail::Person {
        name: String::new(),
        address: address.into(),
    }
}

fn fill(fake: &Fake) {
    let now = chrono::Utc::now().timestamp_millis();
    fake.add(mail_from("bob", "bob@example.com", now - 60_000));
    fake.add(mail_from("ana", "ana@example.com", now - 120_000));
    fake.add(mail_from("ana-older", "ana@example.com", now - 180_000));
}

/// An inbox, newest first: `bob`, `ana`, `ana-older`.
fn inbox(app: &mut gpui::TestAppContext) -> Launched<'_> {
    let fake = Fake::new("me@example.com");
    fill(&fake);
    let (one, _, nimbra, cx) = launched_with(app, std::slice::from_ref(&fake));
    settle(cx);
    (one, fake, nimbra, cx)
}

fn row(nimbra: &Nimbra, id: &str) -> usize {
    nimbra
        .mails
        .iter()
        .position(|m| m.id.as_deref() == Some(id))
        .expect("listed")
}

/// The conversations in Priority, as listed.
fn priority(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) -> Vec<String> {
    settle(cx);
    nimbra.read_with(cx, |nimbra, _| {
        (nimbra.visible().into_iter())
            .filter(|&i| nimbra.section_at(i) == Section::Priority)
            .filter_map(|i| nimbra.mails[i].id.clone())
            .collect()
    })
}

fn arrive(
    fake: &Fake,
    nimbra: &Entity<Nimbra>,
    cx: &mut gpui::VisualTestContext,
    id: &str,
    from: &str,
) {
    let at = chrono::Utc::now().timestamp_millis() + 60_000;
    fake.add(mail_from(id, from, at));
    fake.changes.lock().unwrap().threads = vec![id.to_string()];
    nimbra.update(cx, |nimbra, cx| nimbra.refresh(cx));
    settle(cx);
}

fn prioritize(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext, id: &str, on: bool) {
    nimbra.update(cx, |nimbra, cx| {
        let at = row(nimbra, id);
        let from = nimbra.mails[at].header.from.clone();
        let from = crate::data::latest_writer(&nimbra.mails[at])
            .cloned()
            .unwrap_or(from);
        nimbra.set_priority_sender(&from, Some(at), on, cx);
    });
}

fn mark(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext, id: &str, on: bool) {
    nimbra.update(cx, |nimbra, cx| {
        let at = row(nimbra, id);
        nimbra.mark_priority(&[at], on, cx);
    });
}

fn undo(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) {
    nimbra.update(cx, |nimbra, cx| nimbra.undo(cx));
}

#[test]
fn prioritizing_a_sender_takes_this_conversation_and_their_new_mail() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = inbox(&mut app);
    assert!(priority(&nimbra, cx).is_empty());
    prioritize(&nimbra, cx, "ana", true);
    assert_eq!(priority(&nimbra, cx), ["ana"]);
    nimbra.read_with(cx, |nimbra, _| {
        let first = nimbra.visible()[0];
        assert_eq!(nimbra.mails[first].id.as_deref(), Some("ana"));
    });
    arrive(&fake, &nimbra, cx, "new", "ana@example.com");
    assert_eq!(priority(&nimbra, cx), ["new", "ana"]);
    prioritize(&nimbra, cx, "ana", false);
    assert!(priority(&nimbra, cx).is_empty());
    undo(&nimbra, cx);
    assert_eq!(priority(&nimbra, cx), ["new", "ana"]);
}

#[test]
fn undo_of_prioritizing_leaves_the_conversation_and_its_sender_as_before() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = inbox(&mut app);
    prioritize(&nimbra, cx, "ana", true);
    undo(&nimbra, cx);
    assert!(priority(&nimbra, cx).is_empty());
    arrive(&fake, &nimbra, cx, "new", "ana@example.com");
    assert!(priority(&nimbra, cx).is_empty());
}

#[test]
fn a_conversation_taken_out_stays_out_until_newer_mail() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = inbox(&mut app);
    prioritize(&nimbra, cx, "ana", true);
    mark(&nimbra, cx, "ana", false);
    assert!(priority(&nimbra, cx).is_empty());
    arrive(&fake, &nimbra, cx, "ana", "ana@example.com");
    assert_eq!(priority(&nimbra, cx), ["ana"]);
}

#[test]
fn a_conversation_marked_by_hand_needs_no_sender_and_undo_takes_it_out() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = inbox(&mut app);
    mark(&nimbra, cx, "bob", true);
    assert_eq!(priority(&nimbra, cx), ["bob"]);
    undo(&nimbra, cx);
    assert!(priority(&nimbra, cx).is_empty());
}

#[test]
fn what_is_in_priority_is_still_there_once_the_inbox_is_listed_again() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = inbox(&mut app);
    mark(&nimbra, cx, "bob", true);
    settle(cx);
    nimbra.update(cx, |nimbra, cx| {
        nimbra.priority.forget_read();
        nimbra.select_mailbox(View::Trash, cx);
    });
    settle(cx);
    nimbra.update(cx, |nimbra, cx| nimbra.select_mailbox(View::Inbox, cx));
    assert_eq!(priority(&nimbra, cx), ["bob"]);
}

#[test]
fn a_rows_menu_marks_under_the_read_item_and_names_the_sender() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = inbox(&mut app);
    let labels = |nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            nimbra.update(cx, |nimbra, cx| {
                let at = row(nimbra, "ana");
                nimbra.toggle_menu(menus::Menu::Row(at), window, cx);
            })
        });
        settle(cx);
        nimbra.read_with(cx, |nimbra, _| {
            (nimbra.row_actions.iter())
                .map(|a| a.label().1.to_string())
                .collect::<Vec<_>>()
        })
    };
    let listed = labels(&nimbra, cx);
    assert_eq!(listed[..2], ["Mark as unread", "Mark as priority"]);
    nimbra.update(cx, |nimbra, cx| {
        let at = row(nimbra, "ana");
        nimbra.click_row(at, Default::default(), 1, cx);
    });
    settle(cx);
    nimbra.update(cx, |nimbra, _| {
        assert!(
            (nimbra.message_menu(0).iter()).any(|(_, _, label)| label.starts_with("Prioritize "))
        );
    });
}

#[test]
fn a_messages_menu_marks_its_conversation_and_takes_it_out() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = inbox(&mut app);
    nimbra.update(cx, |nimbra, cx| {
        let at = row(nimbra, "ana");
        nimbra.click_row(at, Default::default(), 1, cx);
    });
    settle(cx);
    let pick = |label: &str, cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            nimbra.update(cx, |nimbra, cx| {
                nimbra.toggle_menu(menus::Menu::Message(0), window, cx);
            })
        });
        settle(cx);
        nimbra.update(cx, |nimbra, cx| {
            let index = (nimbra.message_menu(0).iter())
                .position(|(_, _, shown)| shown.as_ref() == label)
                .expect("the menu offers it");
            nimbra.menu_choice(menus::Menu::Message(0), index, cx);
        });
    };
    pick("Mark as priority", cx);
    assert_eq!(priority(&nimbra, cx), ["ana"]);
    pick("Remove from Priority", cx);
    assert!(priority(&nimbra, cx).is_empty());
}

#[test]
fn a_priority_conversation_of_a_grouped_sender_stands_alone() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = inbox(&mut app);
    nimbra.update(cx, |nimbra, cx| {
        nimbra.look.group_by_sender = true;
        cx.notify();
    });
    settle(cx);
    nimbra.read_with(cx, |nimbra, _| {
        assert_eq!(nimbra.sender_groups_in(&nimbra.visible()).len(), 1);
    });
    mark(&nimbra, cx, "ana", true);
    assert_eq!(priority(&nimbra, cx), ["ana"]);
    nimbra.read_with(cx, |nimbra, _| {
        // One conversation left of hers: a plain row, no group of one.
        assert!(nimbra.sender_groups_in(&nimbra.visible()).is_empty());
    });
    // Out of Priority, it is back in her group.
    mark(&nimbra, cx, "ana", false);
    nimbra.read_with(cx, |nimbra, _| {
        assert_eq!(nimbra.sender_groups_in(&nimbra.visible()).len(), 1);
    });
}

#[test]
fn all_of_priority_is_not_looked_for_on_the_server() {
    use super::sender_groups_tests::deep;
    let fake = deep("me@example.com", "");
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    settle(cx);
    mark(&nimbra, cx, "news0", true);
    nimbra.update(cx, |nimbra, cx| {
        assert!(nimbra.may_have_older("news@linear.app"));
        nimbra.open_group(super::list::PRIORITY_ENTRY, false, cx);
        assert!(!nimbra.open_group_grows());
    });
}

#[test]
fn the_tinted_ground_runs_from_the_heading_to_the_last_priority_row() {
    use super::list::{Slot, priority_ground};
    let slots = [
        Slot::Section(Section::Priority),
        Slot::Row(0),
        Slot::Row(1),
        Slot::Section(Section::Rest),
        Slot::Row(2),
    ];
    let ground = |k, section| priority_ground(&slots, k, section);
    assert_eq!(ground(0, Section::Priority), Some((true, false)));
    assert_eq!(ground(1, Section::Priority), Some((false, false)));
    assert_eq!(ground(2, Section::Priority), Some((false, true)));
    assert_eq!(ground(3, Section::Rest), None);
    assert_eq!(ground(4, Section::Rest), None);
    // Folded away, its heading is all of it.
    let folded = [
        Slot::Section(Section::Priority),
        Slot::Section(Section::Rest),
    ];
    assert_eq!(
        priority_ground(&folded, 0, Section::Priority),
        Some((true, true))
    );
}

#[test]
fn a_priority_row_has_the_bolt_and_its_menu_item_too() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = inbox(&mut app);
    assert!(cx.debug_bounds("priority-mark").is_none());
    mark(&nimbra, cx, "ana", true);
    settle(cx);
    assert!(cx.debug_bounds("priority-mark").is_some());
    assert_eq!(menus::RowAction::MarkPriority.label().0, "zap");
    assert_eq!(menus::RowAction::RemovePriority.label().0, "zap");
}

/// What the open conversation's first message offers in its menu.
fn message_labels(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) -> Vec<String> {
    nimbra.read_with(cx, |nimbra, _| {
        (nimbra.message_menu(0).iter())
            .map(|(_, _, label)| label.to_string())
            .collect()
    })
}

/// Finds `id` in a search and opens it there.
fn find(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext, id: &str) {
    nimbra.update(cx, |nimbra, cx| {
        let found = nimbra.mails[row(nimbra, id)].clone();
        nimbra.search_for("ana", Some(found), cx);
    });
    settle(cx);
    nimbra.read_with(cx, |nimbra, _| {
        assert!(nimbra.mailbox.base() == View::Search);
        assert_eq!(nimbra.selected, row(nimbra, id));
    });
}

#[test]
fn a_conversation_found_by_a_search_is_marked_there_and_taken_out() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = inbox(&mut app);
    // Their priority is their new mail's: an older conversation is marked on its own.
    prioritize(&nimbra, cx, "ana", true);
    find(&nimbra, cx, "ana-older");
    let offered = message_labels(&nimbra, cx);
    assert_eq!(offered[..2], ["Mark unread from here", "Mark as priority"]);
    nimbra.update(cx, |nimbra, cx| nimbra.toggle_priority(cx));
    settle(cx);
    assert_eq!(message_labels(&nimbra, cx)[1], "Remove from Priority");
    assert!(cx.debug_bounds("priority-mark").is_some());
    nimbra.update(cx, |nimbra, cx| nimbra.select_mailbox(View::Inbox, cx));
    assert_eq!(priority(&nimbra, cx), ["ana", "ana-older"]);
    // Out and in again, one at a time, with the sender still a priority one.
    find(&nimbra, cx, "ana");
    nimbra.update(cx, |nimbra, cx| nimbra.toggle_priority(cx));
    nimbra.update(cx, |nimbra, cx| nimbra.select_mailbox(View::Inbox, cx));
    assert_eq!(priority(&nimbra, cx), ["ana-older"]);
    mark(&nimbra, cx, "ana", true);
    assert_eq!(priority(&nimbra, cx), ["ana", "ana-older"]);
    nimbra.read_with(cx, |n, _| assert!(n.is_priority_sender("ana@example.com")));
}

#[test]
fn spam_is_marked_by_hand_alone_and_stays_there() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = inbox(&mut app);
    prioritize(&nimbra, cx, "ana", true);
    let mut junk = mail_from(
        "junk",
        "ana@example.com",
        chrono::Utc::now().timestamp_millis() + 60_000,
    );
    junk.labels = vec!["SPAM".into()];
    fake.add(junk);
    nimbra.update(cx, |nimbra, cx| nimbra.select_mailbox(View::Spam, cx));
    settle(cx);
    let marked = |nimbra: &Nimbra| nimbra.is_priority(&nimbra.mails[row(nimbra, "junk")]);
    assert!(!nimbra.read_with(cx, |nimbra, _| marked(nimbra)));
    mark(&nimbra, cx, "junk", true);
    settle(cx);
    assert!(nimbra.read_with(cx, |nimbra, _| marked(nimbra)));
    assert!(fake.asked().is_empty());
    nimbra.update(cx, |nimbra, cx| nimbra.select_mailbox(View::Inbox, cx));
    assert_eq!(priority(&nimbra, cx), ["ana"]);
}

#[test]
fn a_marked_conversation_further_down_than_the_list_is_in_priority() {
    use super::sender_groups_tests::{all_kept, deep, from};
    let fake = deep("me@example.com", "");
    fake.add(from("late", "late@example.com", &["INBOX"], 300 * 60_000));
    fake.add(from("gone", "late@example.com", &[], 301 * 60_000));
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    all_kept(&nimbra, cx, &[View::Inbox]);
    let listed = nimbra.read_with(cx, |nimbra, _| nimbra.visible().len());
    let put = |id: &str, cx: &mut gpui::VisualTestContext| {
        nimbra.update(cx, |nimbra, cx| {
            let mut found = nimbra.mails[0].clone();
            found.id = Some(id.into());
            nimbra.search_for("late", Some(found), cx);
        });
        settle(cx);
        mark(&nimbra, cx, id, true);
        nimbra.update(cx, |nimbra, cx| nimbra.select_mailbox(View::Inbox, cx));
        settle(cx);
    };
    put("late", cx);
    // Archived: marked, and not in the inbox.
    put("gone", cx);
    assert_eq!(priority(&nimbra, cx), ["late"]);
    nimbra.read_with(cx, |nimbra, _| {
        assert_eq!(nimbra.visible().len(), listed + 1);
    });
    mark(&nimbra, cx, "late", false);
    assert!(priority(&nimbra, cx).is_empty());
    undo(&nimbra, cx);
    assert_eq!(priority(&nimbra, cx), ["late"]);
}

#[test]
fn show_all_opens_priority_as_a_list_of_its_own_and_back_returns() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = inbox(&mut app);
    prioritize(&nimbra, cx, "ana", true);
    for id in ["n1", "n2", "n3", "n4"] {
        arrive(&fake, &nimbra, cx, id, "ana@example.com");
    }
    let shown = |cx: &mut gpui::VisualTestContext| -> Vec<String> {
        settle(cx);
        nimbra.read_with(cx, |nimbra, _| {
            (nimbra.shown_rows().into_iter())
                .filter_map(|i| nimbra.mails[i].id.clone())
                .collect()
        })
    };
    let click = |cx: &mut gpui::VisualTestContext, what: &'static str| {
        let at = cx.debug_bounds(what).expect(what);
        cx.simulate_click(at.center(), gpui::Modifiers::none());
    };
    let inbox = shown(cx);
    assert_eq!(priority(&nimbra, cx).len(), 4);
    assert!(inbox.contains(&"bob".to_string()));
    click(cx, "priority-show-all");
    let all = shown(cx);
    assert_eq!(all, ["n4", "n3", "n2", "n1", "ana"]);
    assert!(cx.debug_bounds("priority-show-all").is_none());
    // Tinted as the section is.
    assert!(cx.debug_bounds("priority-ground").is_some());
    click(cx, "group-back");
    assert_eq!(shown(cx), inbox);
    assert!(cx.debug_bounds("priority-show-all").is_some());
}

#[test]
fn four_priority_conversations_have_no_show_all() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = inbox(&mut app);
    prioritize(&nimbra, cx, "ana", true);
    for id in ["n1", "n2", "n3"] {
        arrive(&fake, &nimbra, cx, id, "ana@example.com");
    }
    assert_eq!(priority(&nimbra, cx).len(), 4);
    assert!(cx.debug_bounds("priority-show-all").is_none());
}

#[test]
fn a_labels_list_has_priority_and_grouped_senders_too() {
    let fake = Fake::new("me@example.com");
    let now = chrono::Utc::now().timestamp_millis();
    for (n, (id, from)) in [
        ("bob", "bob@example.com"),
        ("ana", "ana@example.com"),
        ("cy", "cy@example.com"),
        ("cy-older", "cy@example.com"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut thread = mail_from(id, from, now - 60_000 * (n as i64 + 1));
        thread.labels.push("Label_9".into());
        thread.message_labels = vec![thread.labels.clone()];
        fake.add(thread);
    }
    fake.labels
        .lock()
        .unwrap()
        .push(mail::Label::new("Label_9", "Work"));
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    settle(cx);
    prioritize(&nimbra, cx, "ana", true);
    nimbra.update(cx, |nimbra, cx| {
        nimbra.look.group_by_sender = true;
        cx.notify();
    });
    let work = nimbra
        .read_with(cx, |n, _| n.labels.iter().position(|l| l.id == "Label_9"))
        .expect("Work in the sidebar");
    nimbra.update(cx, |n, cx| n.select_mailbox(View::Label(work), cx));
    assert_eq!(priority(&nimbra, cx), ["ana"]);
    nimbra.read_with(cx, |nimbra, _| {
        assert!(nimbra.in_sections());
        let groups = nimbra.sender_groups_in(&nimbra.shown_rows());
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].rows.len(), 2);
    });
}

/// The server's label of that name.
fn label_id(fake: &Fake, name: &str) -> Option<String> {
    let labels = fake.labels().unwrap();
    labels.into_iter().find(|l| l.name == name).map(|l| l.id)
}

fn ask_labels(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) {
    nimbra.update(cx, |nimbra, cx| nimbra.refresh_labels(true, cx));
    settle(cx);
}

fn delete(fake: &Fake, name: &str) {
    let id = label_id(fake, name).expect("the label");
    fake.delete_label(&id).unwrap();
}

fn is_sender(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext, address: &str) -> bool {
    nimbra.read_with(cx, |nimbra, _| nimbra.is_priority_sender(address))
}

/// `inbox` and the rest, signed in with Google: the labels are Gmail's.
fn launched_with_gmail<'a>(
    app: &'a mut gpui::TestAppContext,
    fakes: &[Arc<Fake>],
) -> (OneApp, Entity<Nimbra>, &'a mut gpui::VisualTestContext) {
    let (one, _, nimbra, cx) = launched_with(app, fakes);
    settle(cx);
    // The same server in memory, the accounts now counted as Google's.
    nimbra.update(cx, |nimbra, cx| {
        let accounts = nimbra.settings.accounts.iter_mut();
        accounts.for_each(|a| a.servers = None);
        nimbra.save_settings(cx);
    });
    ask_labels(&nimbra, cx);
    (one, nimbra, cx)
}

fn gmail_inbox(app: &mut gpui::TestAppContext) -> Launched<'_> {
    let fake = Fake::new("me@example.com");
    fill(&fake);
    let (one, nimbra, cx) = launched_with_gmail(app, std::slice::from_ref(&fake));
    (one, fake, nimbra, cx)
}

const ANA: &str = "Priority/ana@example.com";

#[test]
fn prioritizing_a_sender_makes_their_label() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = gmail_inbox(&mut app);
    prioritize(&nimbra, cx, "ana", true);
    settle(cx);
    assert!(label_id(&fake, ANA).is_some());
    let base = label_id(&fake, "Priority").expect("the Priority label");
    assert!(fake.labels_of("ana").contains(&base));
    mark(&nimbra, cx, "ana", false);
    settle(cx);
    assert!(!fake.labels_of("ana").contains(&base));
}

#[test]
fn a_label_made_elsewhere_prioritizes_the_sender() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = gmail_inbox(&mut app);
    fake.create_label("Priority").unwrap();
    fake.create_label(ANA).unwrap();
    ask_labels(&nimbra, cx);
    assert!(is_sender(&nimbra, cx, "ana@example.com"));
}

#[test]
fn a_label_deleted_elsewhere_stops_the_sender() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = gmail_inbox(&mut app);
    prioritize(&nimbra, cx, "ana", true);
    settle(cx);
    delete(&fake, ANA);
    ask_labels(&nimbra, cx);
    assert!(!is_sender(&nimbra, cx, "ana@example.com"));
    assert!(label_id(&fake, ANA).is_none());
}

#[test]
fn a_deleted_priority_label_comes_back() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = gmail_inbox(&mut app);
    prioritize(&nimbra, cx, "ana", true);
    settle(cx);
    delete(&fake, "Priority");
    ask_labels(&nimbra, cx);
    let base = label_id(&fake, "Priority").expect("made again");
    assert!(is_sender(&nimbra, cx, "ana@example.com"));
    assert_eq!(priority(&nimbra, cx), ["ana"]);
    assert!(fake.labels_of("ana").contains(&base));
}

/// The news that the conversations lost the label can come before the list of labels.
#[test]
fn a_priority_label_deleted_elsewhere_removes_nothing() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = gmail_inbox(&mut app);
    prioritize(&nimbra, cx, "ana", true);
    settle(cx);
    let base = label_id(&fake, "Priority").expect("the Priority label");
    delete(&fake, "Priority");
    fake.relabel("ana", &[], &[&base]).unwrap();
    fake.changes.lock().unwrap().threads = vec!["ana".into()];
    nimbra.update(cx, |nimbra, cx| nimbra.refresh(cx));
    assert_eq!(priority(&nimbra, cx), ["ana"]);
    let base = label_id(&fake, "Priority").expect("made again");
    assert!(fake.labels_of("ana").contains(&base));
}

#[test]
fn a_conversation_labeled_elsewhere_goes_in() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = gmail_inbox(&mut app);
    let base = fake.create_label("Priority").unwrap().id;
    ask_labels(&nimbra, cx);
    for (add, held) in [(true, &["bob"][..]), (false, &[])] {
        let ids = [base.as_str()];
        let (add, remove): (&[&str], &[&str]) = if add { (&ids, &[]) } else { (&[], &ids) };
        fake.relabel("bob", add, remove).unwrap();
        fake.changes.lock().unwrap().threads = vec!["bob".into()];
        nimbra.update(cx, |nimbra, cx| nimbra.refresh(cx));
        assert_eq!(priority(&nimbra, cx), held);
    }
}

#[test]
fn a_gmail_account_with_an_app_password_syncs_priority() {
    let fake = Fake::new("me@gmail.com");
    fill(&fake);
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, std::slice::from_ref(&fake));
    settle(cx);
    as_gmail_imap(&nimbra, cx);
    ask_labels(&nimbra, cx);
    prioritize(&nimbra, cx, "ana", true);
    settle(cx);
    assert!(label_id(&fake, ANA).is_some());
    let base = label_id(&fake, "Priority").expect("the Priority label");
    assert!(fake.labels_of("ana").contains(&base));
}

/// Over IMAP a label's id comes of its name: made again, it has the same one.
#[test]
fn a_priority_label_made_again_with_the_same_id_keeps_the_conversations() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = gmail_inbox(&mut app);
    // The fake numbers its labels: `Priority` gets the number it will be made again with,
    // two on, past the sender's label.
    let last = fake.create_label("Other").unwrap().id;
    let last: usize = last.trim_start_matches("Label_").parse().unwrap();
    let base = format!("Label_{}", last + 2);
    fake.labels
        .lock()
        .unwrap()
        .push(mail::Label::new(&base, "Priority"));
    ask_labels(&nimbra, cx);
    prioritize(&nimbra, cx, "ana", true);
    settle(cx);
    delete(&fake, "Priority");
    fake.relabel("ana", &[], &[&base]).unwrap();
    fake.changes.lock().unwrap().threads = vec!["ana".into()];
    nimbra.update(cx, |nimbra, cx| nimbra.refresh(cx));
    ask_labels(&nimbra, cx);
    assert_eq!(label_id(&fake, "Priority"), Some(base.clone()));
    assert_eq!(priority(&nimbra, cx), ["ana"]);
    assert!(fake.labels_of("ana").contains(&base));
}

#[test]
fn an_offline_sync_changes_nothing() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = gmail_inbox(&mut app);
    fake.offline
        .store(true, std::sync::atomic::Ordering::SeqCst);
    prioritize(&nimbra, cx, "ana", true);
    settle(cx);
    assert!(is_sender(&nimbra, cx, "ana@example.com"));
    fake.offline
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(label_id(&fake, "Priority").is_none());
    ask_labels(&nimbra, cx);
    assert!(label_id(&fake, ANA).is_some());
}

#[test]
fn a_sender_removed_in_one_account_goes_from_both() {
    let mut app = gpui::TestAppContext::single();
    let fakes = [Fake::new("me@example.com"), Fake::new("two@example.com")];
    let now = chrono::Utc::now().timestamp_millis();
    for fake in &fakes {
        fake.add(mail_from("ana", "ana@example.com", now - 60_000));
    }
    let (_one, nimbra, cx) = launched_with_gmail(&mut app, &fakes);
    settle(cx);
    prioritize(&nimbra, cx, "ana", true);
    settle(cx);
    assert!(label_id(&fakes[1], ANA).is_some());
    delete(&fakes[1], ANA);
    ask_labels(&nimbra, cx);
    ask_labels(&nimbra, cx);
    assert!(!is_sender(&nimbra, cx, "ana@example.com"));
    assert!(label_id(&fakes[0], ANA).is_none());
    assert!(label_id(&fakes[1], ANA).is_none());
}

#[test]
fn a_sender_with_no_mail_in_an_account_gets_no_label_there() {
    let mut app = gpui::TestAppContext::single();
    let fakes = [Fake::new("me@example.com"), Fake::new("two@example.com")];
    let now = chrono::Utc::now().timestamp_millis();
    fakes[0].add(mail_from("ana", "ana@example.com", now - 60_000));
    fakes[1].add(mail_from("bob", "bob@example.com", now - 120_000));
    let (_one, nimbra, cx) = launched_with_gmail(&mut app, &fakes);
    prioritize(&nimbra, cx, "ana", true);
    settle(cx);
    assert!(label_id(&fakes[0], ANA).is_some());
    assert!(label_id(&fakes[1], ANA).is_none());
    assert!(label_id(&fakes[1], "Priority").is_none());
    assert!(is_sender(&nimbra, cx, "ana@example.com"));
}

#[test]
fn labels_left_where_there_is_no_mail_are_removed() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = gmail_inbox(&mut app);
    fake.create_label("Priority").unwrap();
    fake.create_label("Priority/zoe@example.com").unwrap();
    ask_labels(&nimbra, cx);
    assert!(label_id(&fake, "Priority/zoe@example.com").is_none());
    assert!(label_id(&fake, "Priority").is_none());
    assert!(!is_sender(&nimbra, cx, "zoe@example.com"));
}

#[test]
fn priority_stays_for_a_marked_conversation() {
    let mut app = gpui::TestAppContext::single();
    let (_one, fake, nimbra, cx) = gmail_inbox(&mut app);
    mark(&nimbra, cx, "bob", true);
    settle(cx);
    fake.create_label("Priority/zoe@example.com").unwrap();
    ask_labels(&nimbra, cx);
    assert!(label_id(&fake, "Priority/zoe@example.com").is_none());
    let base = label_id(&fake, "Priority").expect("kept");
    assert!(fake.labels_of("bob").contains(&base));
}

#[test]
fn the_priority_labels_are_no_chip_on_a_conversation() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _fake, nimbra, cx) = gmail_inbox(&mut app);
    prioritize(&nimbra, cx, "ana", true);
    settle(cx);
    nimbra.read_with(cx, |nimbra, _| {
        let mail = &nimbra.mails[row(nimbra, "ana")];
        assert!(!mail.labels.is_empty());
        assert!(nimbra.thread_labels(mail).is_empty());
    });
}
