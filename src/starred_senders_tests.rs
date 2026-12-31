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
    let at = actions.iter().position(|a| *a == RowAction::StarSender);
    let at = at.expect("offered");
    nimbra.update(cx, |n, cx| {
        n.close_menu_window(cx);
        n.row_action(0, actions[at], cx);
    });
    cx.run_until_parked();
    assert_eq!(senders(&nimbra, cx), ["t1@example.com"]);
    assert!(menu(&nimbra, cx).contains(&RowAction::UnstarSender));
}

#[test]
fn a_rows_menu_acts_on_its_own_row() {
    let fake = inbox();
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = on(&mut app, &fake);
    nimbra.update(cx, |n, cx| n.row_action(2, RowAction::StarSender, cx));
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
            n.command_rows("starring sender")
                .into_iter()
                .chain(n.command_rows("star sender"))
                .map(|row| row.label)
                .collect::<Vec<_>>()
        })
    };
    assert!(named(&nimbra, cx).contains(&"Star sender".to_string()));
    toggle(&nimbra, cx);
    assert!(named(&nimbra, cx).contains(&"Stop starring sender".to_string()));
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
