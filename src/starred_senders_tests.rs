//! Starred senders, as a user does it: Star sender in a row's menu, a message's ⋯, the
//! bar and Block.

use super::*;
use crate::app::app_tests::{asked_of, inbox, open_the_top, rows, signed_in};
use gpui::VisualTestContext;
use nimbra_core::testing::Fake;

/// Signed in to the three sample threads, Starred senders on.
fn on<'a>(
    app: &'a mut gpui::TestAppContext,
    fake: &Arc<Fake>,
) -> (
    crate::app::app_tests::OneApp,
    Entity<Nimbra>,
    &'a mut VisualTestContext,
) {
    let (one, nimbra, cx) = signed_in(app, fake.clone());
    nimbra.update(cx, |nimbra, _| nimbra.settings.starred_senders_on = true);
    open_the_top(cx);
    (one, nimbra, cx)
}

fn toggle(nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext) {
    nimbra.update(cx, |nimbra, cx| nimbra.toggle_star_sender(None, cx));
    cx.run_until_parked();
}

fn senders(nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext) -> Vec<String> {
    nimbra.read_with(cx, |nimbra, _| {
        let list = &nimbra.settings.starred_senders;
        list.iter().map(|s| s.address.clone()).collect()
    })
}

fn z(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("z");
    cx.run_until_parked();
}

#[test]
fn star_sender_stars_the_conversation_and_z_takes_both_back() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    toggle(&nimbra, cx);
    assert_eq!(senders(&nimbra, cx), ["t1@example.com"]);
    assert_eq!(rows(&nimbra, cx), ["t1+", "t2*", "t3"]);
    assert_eq!(asked_of(&fake, "t1"), ["Star"]);
    z(cx);
    assert_eq!(senders(&nimbra, cx), Vec::<String>::new());
    assert_eq!(rows(&nimbra, cx), ["t1", "t2*", "t3"]);
    assert_eq!(asked_of(&fake, "t1"), ["Star", "Unstar"]);
}

// The display name is the sender's to write; what was added is the address.
#[test]
fn the_notice_names_the_address_not_the_display_name() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    let said = |n: &Nimbra| n.undo_said.clone().unwrap();
    for _ in ["added", "removed"] {
        toggle(&nimbra, cx);
        let said = nimbra.read_with(cx, |n, _| said(n));
        assert!(said.contains("t1@example.com"), "{said}");
    }
}

#[test]
fn z_leaves_a_star_the_conversation_already_had() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    cx.simulate_keystrokes("s");
    cx.run_until_parked();
    toggle(&nimbra, cx);
    z(cx);
    assert_eq!(senders(&nimbra, cx), Vec::<String>::new());
    assert_eq!(rows(&nimbra, cx), ["t1+", "t2*", "t3"]);
    assert_eq!(asked_of(&fake, "t1"), ["Star"]);
}

#[test]
fn stop_starring_keeps_the_star_and_z_puts_the_sender_back_since_when_they_were() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    toggle(&nimbra, cx);
    let since = |n: &Nimbra| n.settings.starred_senders[0].since_ms;
    let added = nimbra.read_with(cx, |n, _| since(n));
    toggle(&nimbra, cx);
    assert_eq!(senders(&nimbra, cx), Vec::<String>::new());
    assert_eq!(rows(&nimbra, cx)[0], "t1+");
    z(cx);
    assert_eq!(nimbra.read_with(cx, |n, _| since(n)), added);
    assert_eq!(asked_of(&fake, "t1"), ["Star"]);
}

#[test]
fn a_refused_star_is_said_and_leaves_the_sender_listed() {
    let fake = inbox();
    *fake.refused_threads.lock().unwrap() = vec!["t1".into()];
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    toggle(&nimbra, cx);
    // As a plain Star the server refuses: said, the server's copy left without it.
    assert!(nimbra.read_with(cx, |n, _| n.notice.is_some()));
    assert!(!fake.labels_of("t1").contains(&"STARRED".to_string()));
    assert_eq!(senders(&nimbra, cx), ["t1@example.com"]);
}

#[test]
fn offline_the_sender_is_listed_and_the_star_goes_once_the_server_answers_again() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    fake.offline
        .store(true, std::sync::atomic::Ordering::SeqCst);
    toggle(&nimbra, cx);
    assert_eq!(senders(&nimbra, cx), ["t1@example.com"]);
    assert_eq!(rows(&nimbra, cx)[0], "t1+");
    fake.offline
        .store(false, std::sync::atomic::Ordering::SeqCst);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(120));
    cx.run_until_parked();
    assert_eq!(rows(&nimbra, cx)[0], "t1+");
    assert!(fake.labels_of("t1").contains(&"STARRED".to_string()));
}

#[test]
fn it_is_offered_only_where_it_can_be_done() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    let offered = |nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext| {
        nimbra.read_with(cx, |n, _| n.starrable(n.selected, None).is_some())
    };
    assert!(offered(&nimbra, cx));
    nimbra.update(cx, |n, _| n.settings.starred_senders_on = false);
    assert!(!offered(&nimbra, cx), "off");
    toggle(&nimbra, cx);
    assert_eq!(senders(&nimbra, cx), Vec::<String>::new());
    assert_eq!(rows(&nimbra, cx), ["t1", "t2*", "t3"]);
    nimbra.update(cx, |n, _| {
        n.settings.starred_senders_on = true;
        n.picked.extend([0, 1]);
    });
    assert!(!offered(&nimbra, cx), "several picked");
    nimbra.update(cx, |n, _| {
        n.picked.clear();
        n.settings.accounts[0].email = "t1@example.com".into();
    });
    assert!(!offered(&nimbra, cx), "one's own address");
}

#[test]
fn a_rows_menu_stars_its_sender_and_then_offers_to_stop() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    let menu = |nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            nimbra.update(cx, |n, cx| {
                n.open_row_menu(0, gpui::point(px(40.), px(80.)), window, cx)
            })
        });
        cx.run_until_parked();
        nimbra.read_with(cx, |n, _| n.row_actions.clone())
    };
    let actions = menu(&nimbra, cx);
    let at = actions.iter().position(|a| *a == RowAction::StarSender(0));
    let at = at.expect("offered");
    nimbra.update(cx, |n, cx| {
        n.close_menu_window(cx);
        n.row_action(0, actions[at], cx);
    });
    cx.run_until_parked();
    assert_eq!(senders(&nimbra, cx), ["t1@example.com"]);
    assert!(menu(&nimbra, cx).contains(&RowAction::UnstarSender(0)));
}

#[test]
fn a_rows_menu_acts_on_its_own_row() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    nimbra.update(cx, |n, cx| n.row_action(2, RowAction::StarSender(0), cx));
    cx.run_until_parked();
    assert_eq!(senders(&nimbra, cx), ["t3@example.com"]);
    assert_eq!(rows(&nimbra, cx), ["t1", "t2*", "t3+"]);
}

#[test]
fn blocking_takes_the_sender_off_and_z_puts_them_back() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    toggle(&nimbra, cx);
    nimbra.update(cx, |n, cx| n.toggle_block_from(None, cx));
    cx.run_until_parked();
    assert_eq!(senders(&nimbra, cx), Vec::<String>::new());
    z(cx);
    assert_eq!(senders(&nimbra, cx), ["t1@example.com"]);
}

#[test]
fn a_block_the_server_refused_keeps_the_sender() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    toggle(&nimbra, cx);
    fake.offline
        .store(true, std::sync::atomic::Ordering::SeqCst);
    nimbra.update(cx, |n, cx| n.toggle_block_from(None, cx));
    cx.run_until_parked();
    assert_eq!(senders(&nimbra, cx), ["t1@example.com"]);
}

#[test]
fn the_bar_offers_it_by_what_it_will_do() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    let named = |nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext| {
        nimbra.read_with(cx, |n, _| {
            n.command_rows("starring")
                .into_iter()
                .chain(n.command_rows("star"))
                .map(|row| row.label)
                .collect::<Vec<_>>()
        })
    };
    assert!(named(&nimbra, cx).contains(&"Star t1@example.com".to_string()));
    toggle(&nimbra, cx);
    assert!(named(&nimbra, cx).contains(&"Stop starring t1@example.com".to_string()));
}

#[test]
fn a_no_in_the_gatekeeper_takes_the_sender_off_and_z_puts_them_back() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    toggle(&nimbra, cx);
    nimbra.update(cx, |n, cx| {
        let account = n.account_id.clone();
        n.answer(&account, "t1@example.com", "Sender t1", false, cx)
    });
    cx.run_until_parked();
    assert_eq!(senders(&nimbra, cx), Vec::<String>::new());
    z(cx);
    assert_eq!(senders(&nimbra, cx), ["t1@example.com"]);
}

// The unblock from the message itself, not from Settings.
#[test]
fn unblocking_from_the_message_puts_the_sender_back_and_z_takes_them_off() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    toggle(&nimbra, cx);
    nimbra.update(cx, |n, cx| n.toggle_block_from(None, cx));
    cx.run_until_parked();
    nimbra.update(cx, |n, cx| {
        let row = n.mails.iter().position(|m| m.id.as_deref() == Some("t1"));
        let row = row.expect("the blocked thread's row");
        let account = n.account_id.clone();
        let label = n
            .labels_of(&account)
            .iter()
            .find(|l| crate::blocking::is_label(&l.name))
            .map(|l| l.id.clone())
            .expect("the Blocked label");
        n.mails[row].labels = vec![label];
        n.done[row] = false;
        n.selected = row;
        n.toggle_block_from(None, cx);
    });
    cx.run_until_parked();
    assert_eq!(senders(&nimbra, cx), ["t1@example.com"]);
    z(cx);
    assert_eq!(senders(&nimbra, cx), Vec::<String>::new());
}

#[test]
fn a_no_in_the_gatekeeper_then_an_unblock_puts_the_sender_back() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    toggle(&nimbra, cx);
    let account = nimbra.read_with(cx, |n, _| n.account_id.clone());
    nimbra.update(cx, |n, cx| {
        n.answer(&account, "t1@example.com", "Sender t1", false, cx)
    });
    cx.run_until_parked();
    nimbra.update(cx, |n, cx| n.restar(&account, "t1@example.com", cx));
    assert_eq!(senders(&nimbra, cx), ["t1@example.com"]);
}

// Unstarred mail dated between the starred ones is drawn under the section.
#[test]
fn done_opens_the_next_starred_past_unstarred_mail_dated_between() {
    let fake = six_starred();
    fake.add(Fake::thread("between", &["INBOX"], 9_750));
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = starred_first(&mut app, &fake, true);
    let open = |cx: &mut VisualTestContext| {
        nimbra.read_with(cx, |n, _| {
            n.mails[n.selected].id.clone().unwrap_or_default()
        })
    };
    cx.simulate_keystrokes("j");
    cx.run_until_parked();
    assert_eq!(open(cx), "s2");
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    assert_eq!(open(cx), "s3");
}

#[test]
fn an_arrival_star_is_the_listed_rows_own_flag_in_all_inboxes() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    nimbra.update(cx, |n, _| {
        n.mails[0].primary_flags = Some(crate::data::PrimaryFlags {
            unread: n.mails[0].unread,
            starred: false,
            timestamp_ms: n.mails[0].timestamp_ms,
            has_attachments: None,
            has_invite: None,
            beyond: false,
        });
        let mut new = n.mails[0].clone();
        new.starred = true;
        new.account = Some(n.account_of(&n.mails[0]).to_string());
        n.star_listed(&[new]);
        assert!(n.mails[0].raw_starred());
    });
}

/// Six starred conversations, newest first, over an unstarred one.
fn six_starred() -> Arc<Fake> {
    let fake = Fake::new("me@example.com");
    for n in 1..=6i64 {
        fake.add(Fake::thread(
            &format!("s{n}"),
            &["INBOX", "STARRED"],
            10_000 - n * 100,
        ));
    }
    fake.add(Fake::thread("t1", &["INBOX"], 1_000));
    fake
}

/// Signed in to `fake`, with Starred first, and Starred senders and the collapsed section as
/// told.
fn starred_first<'a>(
    app: &'a mut gpui::TestAppContext,
    fake: &Arc<Fake>,
    senders_on: bool,
) -> (
    crate::app::app_tests::OneApp,
    Entity<Nimbra>,
    &'a mut VisualTestContext,
) {
    let (one, nimbra, cx) = on(app, fake);
    nimbra.update(cx, |nimbra, _| {
        nimbra.settings.starred_senders_on = senders_on;
        nimbra.settings.collapse_starred = senders_on;
        nimbra.look.starred_first = true;
    });
    (one, nimbra, cx)
}

fn has_show_all(nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext) -> bool {
    nimbra.read_with(cx, |nimbra, _| {
        nimbra
            .list_slots(&nimbra.visible())
            .contains(&list::Slot::ShowStarred)
    })
}

fn listed(nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext) -> String {
    rows(nimbra, cx).join(" ")
}

#[test]
fn the_section_lists_the_four_newest_and_show_all_from_the_fifth() {
    let fake = six_starred();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = starred_first(&mut app, &fake, true);
    assert_eq!(listed(&nimbra, cx), "s1+ s2+ s3+ s4+ t1");
    assert!(has_show_all(&nimbra, cx));
    // Four left: nothing to show besides.
    nimbra.update(cx, |nimbra, cx| {
        let rows = nimbra.visible();
        nimbra.set_row_starred(rows[0], false, cx);
        let rows = nimbra.visible();
        nimbra.set_row_starred(rows[0], false, cx);
    });
    cx.run_until_parked();
    assert_eq!(listed(&nimbra, cx), "s3+ s4+ s5+ s6+ s1 s2 t1");
    assert!(!has_show_all(&nimbra, cx));
}

#[test]
fn with_the_section_not_collapsed_it_lists_every_starred_one() {
    let fake = six_starred();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = starred_first(&mut app, &fake, false);
    assert_eq!(listed(&nimbra, cx), "s1+ s2+ s3+ s4+ s5+ s6+ t1");
    assert!(!has_show_all(&nimbra, cx));
}

#[test]
fn the_open_conversation_stays_listed_past_the_four() {
    let fake = six_starred();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = starred_first(&mut app, &fake, true);
    nimbra.update(cx, |nimbra, _| {
        let row = (0..nimbra.mails.len())
            .find(|&i| nimbra.mails[i].id.as_deref() == Some("s6"))
            .unwrap();
        nimbra.open(row);
    });
    assert_eq!(listed(&nimbra, cx), "s1+ s2+ s3+ s4+ s6+ t1");
    nimbra.update(cx, |nimbra, _| assert!(nimbra.is_visible(nimbra.selected)));
}

#[test]
fn show_all_opens_the_starred_mailbox() {
    let fake = six_starred();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = starred_first(&mut app, &fake, true);
    nimbra.update(cx, |nimbra, cx| nimbra.go_to(View::Starred, cx));
    cx.run_until_parked();
    assert_eq!(listed(&nimbra, cx), "s1+ s2+ s3+ s4+ s5+ s6+");
    assert!(!has_show_all(&nimbra, cx));
}

#[test]
fn all_inboxes_list_four_starred_of_all_the_accounts() {
    let work = six_starred();
    let home = Fake::new("me@home.example");
    home.add(Fake::thread("h1", &["INBOX", "STARRED"], 9_950));
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = crate::app::app_tests::launched_with(&mut app, &[work, home]);
    nimbra.update(cx, |nimbra, cx| {
        nimbra.settings.collapse_starred = true;
        nimbra.look.starred_first = true;
        nimbra.select_mailbox(View::ALL_INBOXES, cx);
    });
    cx.run_until_parked();
    assert_eq!(listed(&nimbra, cx), "h1+ s1+ s2+ s3+ t1");
    assert!(has_show_all(&nimbra, cx));
}

#[test]
fn the_keys_and_select_all_go_over_what_the_section_lists() {
    let fake = six_starred();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = starred_first(&mut app, &fake, true);
    // From the fourth starred one down to everything else.
    for _ in 0..4 {
        cx.simulate_keystrokes("j");
        cx.run_until_parked();
    }
    nimbra.read_with(cx, |nimbra, _| {
        assert_eq!(nimbra.mails[nimbra.selected].id.as_deref(), Some("t1"));
    });
    cx.simulate_keystrokes("secondary-a");
    cx.run_until_parked();
    assert_eq!(nimbra.read_with(cx, |nimbra, _| nimbra.picked.len()), 5);
}

#[test]
fn picked_conversations_stay_listed_past_the_four() {
    let fake = Fake::new("me@example.com");
    for n in 1..=6i64 {
        let id = format!("s{n}");
        fake.add(Fake::thread(&id, &["INBOX"], 10_000 - n * 100));
    }
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = starred_first(&mut app, &fake, true);
    cx.simulate_keystrokes("secondary-a");
    cx.run_until_parked();
    cx.simulate_keystrokes("s");
    cx.run_until_parked();
    // Every one starred is still there for the next action on the pick.
    nimbra.read_with(cx, |nimbra, _| assert_eq!(nimbra.targets().len(), 6));
    assert_eq!(listed(&nimbra, cx), "s1+ s2+ s3+ s4+ s5+ s6+");
}

#[test]
fn a_rows_menu_on_another_row_does_not_scroll_to_the_open_one() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    nimbra.update(cx, |nimbra, cx| {
        nimbra.reveal_row.set(false);
        nimbra.row_action(2, RowAction::StarSender(0), cx);
        assert!(!nimbra.reveal_row.get());
    });
}

#[test]
fn each_sender_of_a_conversation_is_offered_by_name() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    nimbra.update(cx, |n, _| {
        n.mails[0].cast.senders.push(mail::Person {
            name: "Ben Ode".into(),
            address: "ben@example.com".into(),
        });
    });
    let named = nimbra.read_with(cx, |n, _| {
        n.starrables(0)
            .iter()
            .map(|p| n.star_sender_label(p).to_string())
            .collect::<Vec<_>>()
    });
    assert_eq!(named, ["Star t1@example.com", "Star ben@example.com"]);
    nimbra.update(cx, |n, cx| n.row_action(0, RowAction::StarSender(1), cx));
    cx.run_until_parked();
    assert_eq!(senders(&nimbra, cx), ["ben@example.com"]);
}

#[test]
fn a_groups_menu_offers_to_star_its_sender() {
    use crate::app::sender_groups_tests::{group, inbox_of};
    let fake = inbox_of(
        "me@example.com",
        &[("a", "ana@x.test"), ("b", "ana@x.test")],
    );
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    group(&nimbra, cx, true);
    let actions = nimbra.read_with(cx, |n, _| n.group_menu(&[0, 1]));
    assert!(actions.contains(&RowAction::StarSender(0)), "offered");
    nimbra.update(cx, |n, cx| {
        let meant = MeantFor {
            mailbox: n.mailbox,
            threads: [0, 1].map(|i| n.thread_key(&n.mails[i])).into(),
            group: true,
        };
        n.group_action(RowAction::StarSender(0), &meant, cx);
    });
    cx.run_until_parked();
    assert_eq!(senders(&nimbra, cx), ["ana@x.test"]);
}

#[test]
fn unread_past_the_newest_starred_is_still_counted() {
    let fake = six_starred();
    let mut old = Fake::thread("old", &["INBOX", "STARRED", "UNREAD"], 100);
    old.sender_address = "old@example.com".into();
    fake.add(old);
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = starred_first(&mut app, &fake, true);
    nimbra.read_with(cx, |n, _| assert_eq!(n.inbox_unread(), 1));
}

#[test]
fn a_block_refused_after_the_account_changed_keeps_the_sender() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    toggle(&nimbra, cx);
    fake.offline
        .store(true, std::sync::atomic::Ordering::SeqCst);
    nimbra.update(cx, |n, cx| {
        n.toggle_block_from(None, cx);
        n.account_gen += 1;
    });
    cx.run_until_parked();
    assert_eq!(senders(&nimbra, cx), ["t1@example.com"]);
}

#[test]
fn an_arrival_starred_after_the_list_was_read_is_listed_with_its_star() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    nimbra.update(cx, |n, cx| {
        let account = n.account_id.clone();
        let mut row = n.mails[0].clone();
        assert!(!row.starred);
        row.starred = true;
        row.labels.push("STARRED".into());
        n.arrived(&account, vec![row.clone()], cx);
        let listed = n.mails.iter().find(|m| m.id == row.id);
        assert!(listed.expect("listed").starred);
    });
}

#[test]
fn done_at_the_end_of_the_section_opens_the_starred_one_that_moves_up() {
    let fake = six_starred();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = starred_first(&mut app, &fake, true);
    cx.simulate_keystrokes("j j j");
    cx.run_until_parked();
    let open = |cx: &mut VisualTestContext| {
        nimbra.read_with(cx, |n, _| {
            n.mails[n.selected].id.clone().unwrap_or_default()
        })
    };
    assert_eq!(open(cx), "s4");
    cx.simulate_keystrokes("e");
    cx.run_until_parked();
    assert_eq!(open(cx), "s5");
}

#[test]
fn a_messages_menu_offers_star_sender_after_filter_like_this() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    let actions: Vec<MessageAction> = nimbra.read_with(cx, |n, _| {
        n.message_menu(0).iter().map(|item| item.0).collect()
    });
    let at = |wanted| actions.iter().position(|a| *a == wanted).expect("offered");
    assert_eq!(at(MessageAction::StarSender), at(MessageAction::Filter) + 1);
}

#[test]
fn show_all_is_in_the_middle_of_the_section() {
    let fake = six_starred();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = starred_first(&mut app, &fake, true);
    nimbra.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let row = cx.debug_bounds("list-starred-show-all").expect("the row");
    let words = cx.debug_bounds("list-starred-show-all-button");
    let words = words.expect("its button");
    let off = (words.center().x - row.center().x).abs();
    assert!(off < px(1.), "{words:?} in {row:?}");
}

#[test]
fn collapsing_the_section_does_not_ask_for_starred_senders() {
    let fake = six_starred();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = starred_first(&mut app, &fake, false);
    nimbra.update(cx, |nimbra, _| nimbra.settings.collapse_starred = true);
    assert_eq!(listed(&nimbra, cx), "s1+ s2+ s3+ s4+ t1");
    assert!(has_show_all(&nimbra, cx));
    nimbra.update(cx, |nimbra, _| {
        nimbra.settings.collapse_starred = false;
        nimbra.settings.starred_senders_on = true;
    });
    assert_eq!(listed(&nimbra, cx), "s1+ s2+ s3+ s4+ s5+ s6+ t1");
    assert!(!has_show_all(&nimbra, cx));
}

#[test]
fn under_unread_the_section_stays_collapsed_and_show_all_keeps_the_filter() {
    let fake = Fake::new("me@example.com");
    for n in 1..=6i64 {
        fake.add(Fake::thread(
            &format!("s{n}"),
            &["INBOX", "STARRED", "UNREAD"],
            10_000 - n * 100,
        ));
    }
    fake.add(Fake::thread("s7", &["INBOX", "STARRED"], 100));
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = starred_first(&mut app, &fake, true);
    nimbra.update(cx, |nimbra, cx| nimbra.set_unread_only(true, cx));
    cx.run_until_parked();
    assert!(has_show_all(&nimbra, cx));
    nimbra.update(cx, |nimbra, cx| nimbra.go_to(View::Starred, cx));
    cx.run_until_parked();
    assert!(nimbra.read_with(cx, |nimbra, _| nimbra.unread_only));
    // s1 was read on the way in; s7 is read.
    assert_eq!(listed(&nimbra, cx), "s2*+ s3*+ s4*+ s5*+ s6*+");
}

#[test]
fn space_reaches_the_unread_starred_ones_past_the_newest() {
    let fake = Fake::new("me@example.com");
    for n in 1..=6i64 {
        fake.add(Fake::thread(
            &format!("s{n}"),
            &["INBOX", "STARRED", "UNREAD"],
            10_000 - n * 100,
        ));
    }
    fake.add(Fake::thread("t1", &["INBOX", "UNREAD"], 1_000));
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = starred_first(&mut app, &fake, true);
    let mut opened = Vec::new();
    for _ in 0..8 {
        nimbra.update(cx, |nimbra, cx| nimbra.open_next_unread(cx));
        cx.run_until_parked();
        let id = nimbra.read_with(cx, |nimbra, _| nimbra.mails[nimbra.selected].id.clone());
        if opened.last() != Some(&id) {
            opened.push(id);
        }
    }
    let opened: Vec<String> = opened.into_iter().flatten().collect();
    assert!(
        ["s5", "s6", "t1"]
            .iter()
            .all(|id| opened.iter().any(|o| o == id)),
        "{opened:?}"
    );
}

#[test]
fn with_conversations_off_a_snooze_takes_the_messages_past_the_newest_too() {
    let now = chrono::Utc::now().timestamp_millis();
    let fake = Fake::new("me@example.com");
    for n in 1..=6i64 {
        fake.add_message(
            "t",
            &format!("m{n}"),
            &["INBOX", "STARRED"],
            now - n * 1_000,
        );
    }
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = starred_first(&mut app, &fake, true);
    nimbra.update(cx, |nimbra, cx| nimbra.set_conversations(false, cx));
    cx.run_until_parked();
    nimbra.read_with(cx, |nimbra, _| {
        let rows = nimbra.visible();
        assert_eq!(nimbra.with_their_conversations(vec![rows[0]]).len(), 6);
    });
}

#[test]
fn space_with_nothing_open_starts_at_an_unread_starred_one_past_the_newest() {
    let fake = Fake::new("me@example.com");
    for n in 1..=6i64 {
        let labels: &[&str] = if n > 4 {
            &["INBOX", "STARRED", "UNREAD"]
        } else {
            &["INBOX", "STARRED"]
        };
        fake.add(Fake::thread(&format!("s{n}"), labels, 10_000 - n * 100));
    }
    fake.add(Fake::thread("t1", &["INBOX", "UNREAD"], 1_000));
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    nimbra.update(cx, |nimbra, cx| {
        nimbra.settings.collapse_starred = true;
        nimbra.settings.space_next_unread = true;
        nimbra.look.starred_first = true;
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    let opened = nimbra.read_with(cx, |nimbra, _| nimbra.mails[nimbra.selected].id.clone());
    assert_eq!(opened.as_deref(), Some("s5"));
}
