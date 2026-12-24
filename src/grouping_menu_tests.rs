//! "Group mail from", as a user does it: from a row's menu, a group's, a message's ⋯, the
//! command palette, and back with Undo (in GPUI's test app, as `menus_tests`).

use super::app_tests::{launched_with, open_the_top};
use super::menus::{Menu, RowAction};
use super::sender_groups_tests::{answered, from, group, inbox_of, mixed, shown};
use super::*;
use gpui::VisualTestContext;
use nimbra_core::testing::Fake;

type Popup = (Menu, Option<String>, Vec<String>);

/// The menu open, the one beside a row's menu before that: its heading, and its items, the
/// ticked one with a ✓.
fn popup(nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext) -> Option<Popup> {
    cx.update(|_, cx| {
        let nimbra = nimbra.read(cx);
        let window = nimbra.sub_window.map(|(_, w)| w).or(nimbra.menu_window);
        let beside = nimbra.sub_inline.as_ref().map(|(_, view, ..)| view);
        let inline = beside.or(nimbra.menu_inline.as_ref().map(|(view, ..)| view));
        let popup = match (window, inline) {
            (Some(handle), _) => handle.read(cx).ok(),
            (None, inline) => inline.map(|view| view.read(cx)),
        }?;
        let items = popup.items.iter().map(|(icon, label, tint)| {
            let ticked = *icon == "done" && tint.a > 0.;
            format!("{}{label}", if ticked { "✓ " } else { "" })
        });
        let heading = popup.heading.as_ref().map(|h| h.to_string());
        Some((popup.menu, heading, items.collect()))
    })
}

fn items(nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext) -> Vec<String> {
    popup(nimbra, cx).expect("a menu").2
}

/// Keys pressed in the open menu.
fn keys(nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext, keys: &str) {
    let menu = nimbra
        .read_with(cx, |n, _| {
            n.sub_window
                .map(|(_, window)| window.into())
                .or(n.menu_window.map(Into::into))
                .or(n.menu_inline.as_ref().map(|m| m.2))
        })
        .expect("the menu opens");
    cx.cx.simulate_keystrokes(menu, keys);
    cx.run_until_parked();
}

/// ↓ to the item `label` of the open menu, whose keys are on none yet, and Return.
fn pick(nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext, label: &str) {
    let items = items(nimbra, cx);
    let at = items
        .iter()
        .position(|item| item.trim_start_matches("✓ ") == label)
        .unwrap_or_else(|| panic!("no {label:?} in {items:?}"));
    keys(nimbra, cx, &format!("{}enter", "down ".repeat(at + 1)));
}

/// A right-click on a conversation's row.
fn right_click(nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext, id: &str) {
    cx.update(|window, cx| {
        nimbra.update(cx, |n, cx| {
            let row = n.mails.iter().position(|m| m.id.as_deref() == Some(id));
            let at = gpui::point(px(40.), px(80.));
            n.open_row_menu(row.expect("its row"), at, window, cx)
        })
    });
    cx.run_until_parked();
}

/// A right-click on the first group's row.
fn right_click_group(nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        nimbra.update(cx, |n, cx| {
            let newest = n.sender_groups_in(&n.shown_rows())[0].rows[0];
            n.open_sender_group_menu(newest, gpui::point(px(40.), px(80.)), window, cx)
        })
    });
    cx.run_until_parked();
}

/// "Group mail from" opened beside the row's menu, and its item `choice` picked.
fn regroup(nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext, id: &str, choice: usize) {
    right_click(nimbra, cx, id);
    let at = nimbra
        .read_with(cx, |n, _| {
            n.row_actions.iter().position(|a| *a == RowAction::Group)
        })
        .expect("the row's menu offers it");
    keys(nimbra, cx, &format!("{}enter", "down ".repeat(at + 1)));
    nimbra.update(cx, |n, cx| n.menu_choice(Menu::Grouping, choice, cx));
    cx.run_until_parked();
}

fn grouped(nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext) -> Vec<String> {
    nimbra.read_with(cx, |n, _| n.grouped.clone())
}

fn offers_group(nimbra: &Entity<Nimbra>, cx: &mut VisualTestContext) -> bool {
    nimbra.read_with(cx, |n, _| n.row_actions.contains(&RowAction::Group))
}

#[test]
fn a_rows_menu_groups_its_sender_and_undo_puts_them_back() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[mixed()]);
    right_click(&nimbra, cx, "n1");
    let labels = items(&nimbra, cx);
    let at = labels.iter().position(|l| l.starts_with("Group mail from"));
    let find = labels.iter().position(|l| l.starts_with("Mail from"));
    assert_eq!(
        at.map(|at| at + 1),
        find,
        "right before what finds their mail"
    );
    pick(&nimbra, cx, &labels[at.expect("the item")]);
    let (menu, heading, choices) = popup(&nimbra, cx).expect("the menu beside it");
    assert!(menu == Menu::Grouping);
    assert_eq!(heading, None, "the item beside it says so");
    assert_eq!(
        choices,
        ["✓ Off", "Only this address", "Everyone at linear.app"]
    );
    pick(&nimbra, cx, "Only this address");
    assert_eq!(shown(&nimbra, cx), ["news@linear.app ×2", "ann", "bob"]);
    assert!(nimbra.read_with(cx, |n, _| n.can_undo()));
    cx.simulate_keystrokes("z");
    cx.run_until_parked();
    assert_eq!(shown(&nimbra, cx), ["n1", "ann", "n2", "bob"]);
    assert!(!nimbra.read_with(cx, |n, _| n.can_undo()));
}

#[test]
fn a_new_choice_takes_the_place_of_the_last_both_ways() {
    let mut app = gpui::TestAppContext::single();
    let fake = inbox_of(
        "me@example.com",
        &[
            ("a", "a@stripe.com"),
            ("b", "b@stripe.com"),
            ("c", "c@x.example"),
        ],
    );
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[fake]);
    regroup(&nimbra, cx, "a", 1);
    assert_eq!(grouped(&nimbra, cx), ["a@stripe.com"]);
    regroup(&nimbra, cx, "a", 2);
    assert_eq!(grouped(&nimbra, cx), ["stripe.com"]);
    assert_eq!(shown(&nimbra, cx), ["stripe.com ×2", "c"]);
    regroup(&nimbra, cx, "a", 1);
    assert_eq!(grouped(&nimbra, cx), ["a@stripe.com"]);
    regroup(&nimbra, cx, "a", 0);
    assert!(grouped(&nimbra, cx).is_empty());
}

#[test]
fn the_choice_that_holds_already_changes_nothing_and_offers_no_undo() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[mixed()]);
    regroup(&nimbra, cx, "n1", 0);
    assert!(grouped(&nimbra, cx).is_empty());
    assert!(!nimbra.read_with(cx, |n, _| n.can_undo()));
}

#[test]
fn a_personal_mail_service_is_no_domain_to_group() {
    let mut app = gpui::TestAppContext::single();
    let fake = inbox_of("me@example.com", &[("a", "ann@gmail.com")]);
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[fake]);
    right_click(&nimbra, cx, "a");
    pick(&nimbra, cx, "Group mail from Sender a");
    assert_eq!(items(&nimbra, cx), ["✓ Off", "Only this address"]);
}

#[test]
fn mail_with_yourself_alone_or_several_picked_have_no_grouping() {
    let mut app = gpui::TestAppContext::single();
    let fake = inbox_of(
        "me@example.com",
        &[
            ("me", "me@example.com"),
            ("a", "a@x.example"),
            ("b", "b@x.example"),
        ],
    );
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[fake]);
    right_click(&nimbra, cx, "me");
    assert!(!offers_group(&nimbra, cx));
    nimbra.update(cx, |n, cx| n.close_menu_window(cx));
    right_click(&nimbra, cx, "a");
    assert!(offers_group(&nimbra, cx));
    nimbra.update(cx, |n, cx| {
        n.close_menu_window(cx);
        for row in [1, 2] {
            n.toggle_pick(row, cx);
        }
    });
    cx.run_until_parked();
    right_click(&nimbra, cx, "a");
    assert!(!offers_group(&nimbra, cx));
}

#[test]
fn a_conversation_i_answered_last_is_grouped_by_whom_i_wrote_to() {
    let mut app = gpui::TestAppContext::single();
    let fake = Fake::new("me@example.com");
    let mine = from("t", "me@example.com", &["INBOX"], 60_000);
    fake.add(answered(mine, "ann@x.example"));
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[fake]);
    regroup(&nimbra, cx, "t", 1);
    assert_eq!(grouped(&nimbra, cx), ["ann@x.example"]);
}

#[test]
fn a_groups_row_has_a_rows_actions_and_a_domain_no_single_address() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[mixed()]);
    group(&nimbra, cx, &["linear.app"]);
    right_click_group(&nimbra, cx);
    assert_eq!(
        items(&nimbra, cx),
        [
            "Mark as unread",
            "Mark as priority",
            "Star",
            "✓ Mark done",
            "Move to",
            "Prioritize Sender n2",
            "Group mail from linear.app",
            "Report spam",
            "Move to trash",
        ]
    );
    pick(&nimbra, cx, "Group mail from linear.app");
    assert_eq!(items(&nimbra, cx), ["Off", "✓ Everyone at linear.app"]);
    pick(&nimbra, cx, "Off");
    assert_eq!(shown(&nimbra, cx), ["n1", "ann", "n2", "bob"]);
}

#[test]
fn shift_f10_on_a_groups_row_opens_its_menu() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[mixed()]);
    group(&nimbra, cx, &["news@linear.app"]);
    cx.simulate_keystrokes("j");
    cx.run_until_parked();
    assert_eq!(shown(&nimbra, cx)[0], "[news@linear.app ×2]");
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    let (menu, _, labels) = popup(&nimbra, cx).expect("its menu");
    assert!(matches!(menu, Menu::SenderGroup(_)));
    assert!(labels.iter().any(|l| l == "Move to trash"), "{labels:?}");
}

#[test]
fn a_domains_row_prioritizes_each_of_its_senders_on_its_own() {
    let mut app = gpui::TestAppContext::single();
    let fake = inbox_of(
        "me@example.com",
        &[
            ("top", "top@example.com"),
            ("a", "one@linear.app"),
            ("b", "two@linear.app"),
        ],
    );
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[fake]);
    group(&nimbra, cx, &["linear.app"]);
    right_click_group(&nimbra, cx);
    let labels = items(&nimbra, cx);
    let offered: Vec<&String> = labels
        .iter()
        .filter(|l| l.starts_with("Prioritize "))
        .collect();
    assert_eq!(offered.len(), 2, "{labels:?}");
    let second = offered[1].clone();
    pick(&nimbra, cx, &second);
    nimbra.read_with(cx, |n, _| {
        assert!(n.is_priority_sender("two@linear.app"));
        assert!(!n.is_priority_sender("one@linear.app"));
    });
}

#[test]
fn a_messages_menu_groups_its_own_sender_in_its_place() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[mixed()]);
    open_the_top(cx);
    let from = nimbra.read_with(cx, |n, _| n.message_header_at(0).expect("it").from);
    cx.update(|window, cx| nimbra.update(cx, |n, cx| n.toggle_menu(Menu::Message(0), window, cx)));
    cx.run_until_parked();
    let title = format!("Group mail from {}", from.label());
    let labels = items(&nimbra, cx);
    let at = labels.iter().position(|l| *l == title).expect("the item");
    assert!(labels[at + 1].starts_with("Block "), "{labels:?}");
    pick(&nimbra, cx, &title);
    let (menu, heading, _) = popup(&nimbra, cx).expect("the choices");
    assert!(menu == Menu::Grouping);
    assert_eq!(heading, Some(title));
    pick(&nimbra, cx, "Only this address");
    assert_eq!(grouped(&nimbra, cx), [from.address.to_lowercase()]);
}

#[test]
fn the_palette_opens_the_menu_for_the_open_conversation() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[mixed()]);
    open_the_top(cx);
    cx.simulate_keystrokes("secondary-k");
    cx.simulate_input("group mail");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let (menu, heading, _) = popup(&nimbra, cx).expect("the choices");
    assert!(menu == Menu::Grouping);
    assert!(heading.is_some());
    // The keys are on Off already.
    keys(&nimbra, cx, "down enter");
    assert_eq!(grouped(&nimbra, cx), ["news@linear.app"]);
}

#[test]
fn undo_takes_back_a_newer_mail_action_and_not_the_grouping() {
    let mut app = gpui::TestAppContext::single();
    let (_one, _, nimbra, cx) = launched_with(&mut app, &[mixed()]);
    regroup(&nimbra, cx, "n1", 1);
    right_click(&nimbra, cx, "bob");
    pick(&nimbra, cx, "Move to trash");
    assert_eq!(shown(&nimbra, cx).len(), 2);
    cx.simulate_keystrokes("z");
    cx.run_until_parked();
    assert_eq!(shown(&nimbra, cx).len(), 3, "bob's is back");
    assert_eq!(grouped(&nimbra, cx), ["news@linear.app"]);
}
