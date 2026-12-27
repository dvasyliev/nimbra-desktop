//! Templates (`templates.rs`): saved from the composer, put into another message, asked for
//! a name with Return and Escape, in GPUI's test app with a server in memory, as
//! `app_tests`.

use super::app_tests::{sent, signed_in, undo_time, wait, write_new};
use super::templates::TemplateChoice;
use super::*;
use nimbra_core::testing::Fake;

fn asking(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) -> bool {
    nimbra.read_with(cx, |n, _| {
        n.compose.as_ref().is_some_and(|c| c.template_ask.is_some())
    })
}

/// (name, subject, text) of each template kept.
fn kept(
    nimbra: &Entity<Nimbra>,
    cx: &mut gpui::VisualTestContext,
) -> Vec<(String, String, String)> {
    nimbra.read_with(cx, |n, _| {
        n.settings
            .templates
            .iter()
            .map(|t| {
                let text = nimbra_core::signature::to_text(&t.html);
                (t.name.clone(), t.subject.clone(), text.trim().to_string())
            })
            .collect()
    })
}

fn body(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) -> String {
    nimbra.read_with(cx, |n, cx| {
        let c = n.compose.as_ref().expect("a composer");
        c.lines
            .iter()
            .map(|l| l.read(cx).text())
            .collect::<Vec<_>>()
            .join("\n")
    })
}

fn subject(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) -> String {
    nimbra.read_with(cx, |n, cx| {
        n.compose
            .as_ref()
            .expect("a composer")
            .subject
            .read(cx)
            .text()
    })
}

fn ask_name(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) {
    nimbra.update(cx, |n, cx| n.ask_template_name(cx));
    cx.run_until_parked();
}

fn save_lunch(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) {
    write_new(cx, "mira@example.com", "Lunch", "See you at noon");
    ask_name(nimbra, cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

/// The menu's choices, as it lists them.
fn choices(nimbra: &Entity<Nimbra>, cx: &mut gpui::VisualTestContext) -> Vec<TemplateChoice> {
    nimbra.update(cx, |n, cx| {
        let t = n.theme();
        n.template_items(&t, cx);
        n.template_choices.clone()
    })
}

#[test]
fn a_message_is_saved_under_its_subject_with_return() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake);
    save_lunch(&nimbra, cx);
    assert!(!asking(&nimbra, cx));
    assert_eq!(
        kept(&nimbra, cx),
        vec![("Lunch".into(), "Lunch".into(), "See you at noon".into())]
    );
    assert!(
        nimbra.read_with(cx, |n, _| n.compose.is_some()),
        "still writing"
    );
    let notice = nimbra
        .read_with(cx, |n, _| n.notice.clone())
        .unwrap_or_default();
    assert!(notice.contains("Lunch"), "{notice}");
}

#[test]
fn escape_lets_the_question_go_and_keeps_writing() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake);
    write_new(cx, "mira@example.com", "Lunch", "See you at noon");
    ask_name(&nimbra, cx);
    assert!(asking(&nimbra, cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!asking(&nimbra, cx));
    assert!(
        nimbra.read_with(cx, |n, _| n.compose.is_some()),
        "not closed"
    );
    assert!(kept(&nimbra, cx).is_empty());
}

#[test]
fn the_send_key_does_not_send_from_the_question() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake);
    write_new(cx, "mira@example.com", "Lunch", "See you at noon");
    ask_name(&nimbra, cx);
    cx.simulate_keystrokes("ctrl-enter cmd-enter");
    nimbra.update(cx, |n, cx| n.send_mail(cx));
    cx.run_until_parked();
    assert!(asking(&nimbra, cx));
    nimbra.read_with(cx, |n, _| {
        assert!(!n.compose.as_ref().unwrap().sending, "nothing is sent");
    });
}

#[test]
fn with_no_name_it_says_untitled_is_replaced() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake);
    nimbra.update(cx, |n, _| {
        n.settings
            .save_template("", "Untitled", "", "<p>First</p>")
            .unwrap();
    });
    write_new(cx, "mira@example.com", "Lunch", "See you at noon");
    ask_name(&nimbra, cx);
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    crate::app::a11y_tests::screen_reader_on(cx);
    let tree = crate::app::a11y_tests::A11yTree::of(cx);
    tree.expect("Status", &t!("compose-templates-replaces"));
    tree.expect("Button", &t!("compose-templates-replace"));
}

#[test]
fn a_name_typed_replaces_the_one_offered() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake);
    write_new(cx, "mira@example.com", "", "Hi, thanks for writing");
    ask_name(&nimbra, cx);
    // No subject: the first line is offered, all of it picked.
    let offered = nimbra.read_with(cx, |n, cx| {
        n.compose
            .as_ref()
            .unwrap()
            .template_ask
            .as_ref()
            .unwrap()
            .name
            .read(cx)
            .text()
    });
    assert_eq!(offered, "Hi, thanks for writing");
    cx.simulate_input("Thanks");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(kept(&nimbra, cx)[0].0, "Thanks");
}

#[test]
fn nothing_written_is_not_asked_for_a_name() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake);
    // A subject alone is no template.
    write_new(cx, "mira@example.com", "Lunch", "");
    ask_name(&nimbra, cx);
    assert!(!asking(&nimbra, cx));
    assert!(kept(&nimbra, cx).is_empty());
    assert!(nimbra.read_with(cx, |n, _| n.notice.is_some()));
}

#[test]
fn saved_again_under_its_name_it_is_changed_not_doubled() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake);
    save_lunch(&nimbra, cx);
    nimbra.update(cx, |n, cx| n.replace_plain_lines("See you at one", cx));
    ask_name(&nimbra, cx);
    cx.simulate_input("lunch");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        kept(&nimbra, cx),
        vec![("lunch".into(), "Lunch".into(), "See you at one".into())],
        "the one named so, under the name typed"
    );
}

#[test]
fn put_into_a_new_message_it_fills_the_subject_and_is_sent() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    save_lunch(&nimbra, cx);
    nimbra.update(cx, |n, cx| n.discard_compose(cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("c");
    cx.simulate_input("sam@example.com");
    cx.run_until_parked();
    assert_eq!(
        choices(&nimbra, cx),
        vec![
            TemplateChoice::Insert(nimbra.read_with(cx, |n, _| n.settings.templates[0].id.clone())),
            TemplateChoice::Save,
            TemplateChoice::Manage,
        ]
    );
    nimbra.update(cx, |n, cx| n.template_chosen(0, cx));
    cx.run_until_parked();
    assert_eq!(subject(&nimbra, cx), "Lunch");
    assert_eq!(body(&nimbra, cx), "See you at noon");
    cx.simulate_keystrokes("secondary-enter");
    let undo = undo_time(&nimbra, cx);
    wait(cx, undo + Duration::from_secs(2));
    // Mira is the recipient the template was saved with.
    assert_eq!(
        sent(&fake),
        vec![(
            "mira@example.com, sam@example.com".into(),
            "Lunch".into(),
            "See you at noon".into()
        )]
    );
}

#[test]
fn put_after_what_is_written_it_keeps_the_subject_and_the_text() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake);
    save_lunch(&nimbra, cx);
    nimbra.update(cx, |n, cx| n.discard_compose(cx));
    cx.run_until_parked();
    write_new(cx, "sam@example.com", "Re: Friday", "Hi Sam,");
    choices(&nimbra, cx);
    nimbra.update(cx, |n, cx| n.template_chosen(0, cx));
    cx.run_until_parked();
    assert_eq!(subject(&nimbra, cx), "Re: Friday");
    assert_eq!(body(&nimbra, cx), "Hi Sam,\n\nSee you at noon");
}

#[test]
fn with_none_saved_the_menu_says_so_and_the_pick_does_nothing() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake);
    cx.simulate_keystrokes("c");
    cx.run_until_parked();
    assert_eq!(
        choices(&nimbra, cx),
        vec![
            TemplateChoice::None,
            TemplateChoice::Save,
            TemplateChoice::Manage
        ]
    );
    nimbra.update(cx, |n, cx| n.template_chosen(0, cx));
    cx.run_until_parked();
    assert_eq!(body(&nimbra, cx), "");
    assert!(!asking(&nimbra, cx));
}

/// A template with its fields, kept in the settings.
fn keep(
    nimbra: &Entity<Nimbra>,
    cx: &mut gpui::VisualTestContext,
    name: &str,
    subject: &str,
    html: &str,
    fields: crate::template_fields::Fields,
) -> String {
    let id = nimbra.update(cx, |n, _| {
        n.settings.save_template(name, name, subject, html).unwrap()
    });
    crate::template_fields::set(&id, fields);
    id
}

#[test]
fn its_recipients_are_added_and_its_variables_filled() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake);
    let id = keep(
        &nimbra,
        cx,
        "Intro",
        "For {email}",
        "<p>Hi {first_name|there}, about {project}.{cursor}</p>",
        crate::template_fields::Fields {
            to: vec!["ana@example.com".into()],
            cc: vec!["leo@example.com".into()],
            ..Default::default()
        },
    );
    nimbra.update(cx, |n, cx| n.new_from_template(&id, cx));
    cx.run_until_parked();
    assert_eq!(subject(&nimbra, cx), "For ana@example.com");
    assert_eq!(body(&nimbra, cx), "Hi there, about {project}.");
    // Put in again, nobody is there twice.
    nimbra.update(cx, |n, cx| n.insert_template(&id, cx));
    cx.run_until_parked();
    nimbra.read_with(cx, |n, _| {
        let c = n.compose.as_ref().unwrap();
        assert_eq!(c.chips[0], ["ana@example.com"]);
        assert_eq!(c.chips[1], ["leo@example.com"]);
        assert!(c.show_cc);
    });
}

#[test]
fn send_asks_about_variables_left_and_sends_anyway() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake.clone());
    let id = keep(
        &nimbra,
        cx,
        "Intro",
        "Hello",
        "<p>About {project}</p>",
        crate::template_fields::Fields {
            to: vec!["ana@example.com".into()],
            ..Default::default()
        },
    );
    nimbra.update(cx, |n, cx| n.new_from_template(&id, cx));
    cx.run_until_parked();
    nimbra.update(cx, |n, cx| n.send_mail(cx));
    cx.run_until_parked();
    let asked = nimbra.read_with(cx, |n, _| {
        n.compose.as_ref().and_then(|c| c.unfilled.clone())
    });
    assert_eq!(asked, Some(("{project}".into(), None)));
    crate::app::a11y_tests::screen_reader_on(cx);
    crate::app::a11y_tests::A11yTree::of(cx).expect("Button", &t!("compose-template-fill"));
}

#[test]
fn one_of_another_account_is_not_offered() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake);
    for (name, account) in [
        ("Everywhere", None),
        ("Elsewhere", Some("other".to_string())),
    ] {
        let fields = crate::template_fields::Fields {
            account,
            ..Default::default()
        };
        keep(&nimbra, cx, name, "", "<p>Hi</p>", fields);
    }
    write_new(cx, "mira@example.com", "", "");
    let offered = nimbra.update(cx, |n, cx| {
        let t = n.theme();
        n.template_items(&t, cx);
        n.template_choices.len()
    });
    // The one offered, then Save as template and Manage templates.
    assert_eq!(offered, 3);
}

#[test]
fn saved_from_a_message_it_keeps_the_recipients_and_from() {
    let fake = Fake::new("me@example.com");
    let mut app = gpui::TestAppContext::single();
    let (_one, nimbra, cx) = signed_in(&mut app, fake);
    save_lunch(&nimbra, cx);
    let id = nimbra.read_with(cx, |n, _| n.settings.templates[0].id.clone());
    let fields = crate::template_fields::fields(&id);
    assert_eq!(fields.to, ["mira@example.com"]);
    assert_eq!(fields.from.as_deref(), Some("me@example.com"));
}
