//! The row that stands for a grouped sender's conversations in the inbox: an ordinary
//! row's look, with how many conversations it holds and the second one's subject where the
//! start of the email goes. It opens as a list (`open_group.rs`), so it has no pick box; its
//! quick actions, swipe and drag act on every conversation it holds (`group_actions.rs`).

use super::grouped_list::SenderGroup;
use super::*;
use crate::list_look::Separation;
use nimbra_core::mail::Person;

/// What a group's row says.
pub(super) struct GroupRow {
    /// Who its newest conversation is with; for a domain, the domain.
    pub name: SharedString,
    /// Whose faces it shows, each with a conversation of theirs: the newest's, and for a
    /// domain the next other person's.
    pub faces: Vec<(usize, Person)>,
    pub count: usize,
    pub subject: SharedString,
    pub newest_unread: bool,
    /// The second conversation's subject.
    pub second: SharedString,
    /// Any of its conversations is.
    pub unread: bool,
}

/// How a group's row stands in the list.
#[derive(Clone, Copy)]
pub(super) struct GroupLook {
    pub striped: bool,
    /// The keys are on it.
    pub lit: bool,
}

impl Nimbra {
    pub(super) fn group_said(&self, group: &SenderGroup) -> GroupRow {
        let whole_domain = !group.entry.contains('@');
        let mut faces: Vec<(usize, Person)> = Vec::new();
        for &i in &group.rows {
            let person = self.row_person(&self.mails[i]);
            let shown = |(_, p): &(usize, Person)| p.address.eq_ignore_ascii_case(&person.address);
            if !faces.iter().any(shown) {
                faces.push((i, person));
            }
            if faces.len() == if whole_domain { 2 } else { 1 } {
                break;
            }
        }
        let newest = &self.mails[group.rows[0]];
        GroupRow {
            name: if whole_domain {
                group.entry.clone().into()
            } else {
                faces[0].1.label().to_string().into()
            },
            faces,
            count: group.rows.len(),
            subject: newest.shown_subject(),
            newest_unread: newest.unread,
            second: self.mails[group.rows[1]].shown_subject(),
            unread: group.rows.iter().any(|&i| self.mails[i].unread),
        }
    }

    /// `group`'s row in the list. `spoken` only while a screen reader listens.
    pub(super) fn group_row(
        &self,
        t: &Theme,
        group: &SenderGroup,
        look: GroupLook,
        spoken: Option<RowSpoken>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let GroupLook { striped, lit } = look;
        let said = self.group_said(group);
        let time = self.mails[group.rows[0]].time.clone();
        let stand_out = self.look.unread_stand_out;
        let hover = if self.look.separation == Separation::Stripes {
            t.hover_striped()
        } else {
            t.hover
        };
        let text = self.row_text();
        let width = self.list_w();
        let sender_w = sender_column(width);
        // Cut by character count, as `row` does.
        let line = ((width - 120.) / text.char_w()).max(8.) as usize;
        let line = if text.one_line {
            line.saturating_sub((sender_w / text.char_w()) as usize + 13)
                .max(8)
        } else {
            line
        };
        let subject = short(&said.subject, line);
        let left = if text.own_lines {
            line
        } else {
            line.saturating_sub(subject.chars().count() + 2)
        };
        let second = if left >= 8 {
            short(&said.second, left)
        } else {
            SharedString::default()
        };

        let subject = div()
            .debug_selector(|| "group-subject".into())
            .min_w(dp(0.))
            .truncate()
            .font_weight(match (said.newest_unread, stand_out) {
                (true, true) => FontWeight::BOLD,
                (true, false) => FontWeight::SEMIBOLD,
                (false, _) => FontWeight::NORMAL,
            })
            .text_color(if lit || said.newest_unread {
                t.text
            } else if stand_out {
                t.text3
            } else {
                t.text2
            })
            .child(subject);
        let dash = (text.one_line && !second.is_empty())
            .then(|| div().flex_none().text_color(t.faint).child("–"));
        let second = div()
            .debug_selector(|| "group-second".into())
            .flex_1()
            .min_w(dp(0.))
            .truncate()
            .text_color(t.text3)
            .child(second);
        let line_of = |height: f32| div().flex().items_center().h(dp(height)).gap(dp(6.));
        let (beside, under) = if text.one_line {
            let words = line_of(text.first).flex_1().min_w(dp(0.));
            (
                Some(words.child(subject).children(dash).child(second)),
                vec![],
            )
        } else if text.own_lines {
            // Of a preview's two lines it has the first.
            let preview = if text.two_line_preview {
                line_of(text.preview_line()).mt(dp(PREVIEW_GAP - LINE_GAP))
            } else {
                line_of(text.second)
            };
            (
                None,
                vec![line_of(text.second).child(subject), preview.child(second)],
            )
        } else {
            (
                None,
                vec![line_of(text.second).child(subject).child(second)],
            )
        };

        let name = div()
            .flex()
            .items_center()
            .gap(dp(8.))
            .min_w(dp(0.))
            .child(
                div()
                    .debug_selector(|| "group-name".into())
                    .min_w(dp(0.))
                    .truncate()
                    .font_weight(match (said.unread, stand_out) {
                        (true, true) => FontWeight::BOLD,
                        (true, false) => FontWeight::SEMIBOLD,
                        (false, true) => FontWeight::NORMAL,
                        (false, false) => FontWeight::MEDIUM,
                    })
                    .when(stand_out && !said.unread && !lit, |d| d.text_color(t.text3))
                    .child(said.name.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(dp(4.))
                    .child(count_pill(t, said.count.to_string()))
                    .child(icon("next", 12., t.text3)),
            )
            .when(text.one_line, |d| d.flex_none().w(dp(sender_w)));
        // The row's own colour, solid: what parts two stacked faces.
        let ring = if lit {
            t.surface.blend(t.selected)
        } else if striped {
            t.surface.blend(t.stripe())
        } else {
            t.surface
        };
        let entry = group.entry.clone();
        let newest = group.rows[0];
        // The quick actions a row has, for all of the group's.
        let quick = (lit || self.picked.len() < 2)
            && !self.in_scheduled()
            && !self.settings.row_buttons.is_empty();
        let listening = spoken.is_some();
        let strip = if lit { ring } else { ring.blend(hover) };
        let buttons = quick.then(|| {
            let all = |is: fn(&Mail) -> bool| group.rows.iter().all(|&i| is(&self.mails[i]));
            self.row_buttons(newest, all(|m| m.unread), all(|m| m.starred))
        });
        let quick_strip =
            buttons.map(|buttons| self.quick_strip(t, newest, true, buttons, strip, listening, cx));
        div()
            .id(SharedString::from(format!("group-{}", group.entry)))
            .debug_selector(|| "group-row".into())
            .when_some(spoken, |d, set| {
                d.role(gpui::Role::ListBoxOption)
                    .aria_label(group_words(&said, &time))
                    .aria_selected(lit)
                    .aria_position_in_set(set.position)
                    .aria_size_of_set(set.size)
                    .when(set.active, |d| d.aria_active_descendant())
            })
            .press(t)
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                // The release of a press that swiped it (Swipe with the mouse).
                if this.swiping.swiped_by_mouse() {
                    return;
                }
                // Not the second click of the two that went back to the inbox.
                if event.click_count() < 2 || !this.list_swapped {
                    this.open_group(&entry, false, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    this.open_sender_group_menu(newest, event.position, window, cx)
                }),
            )
            // The same menu from a screen reader, or Shift+F10 with the keys on the row.
            // Dragged onto the sidebar as a row is, with every conversation it holds.
            .when_some(
                (!self.swipes.mouse)
                    .then(|| self.dragged_group(group, t.dark))
                    .flatten(),
                |d, dragged| {
                    d.on_drag(dragged, |dragged, grab, window, cx| {
                        crate::glide::start(dragged, grab, window, cx)
                    })
                },
            )
            .child(crate::glide::measure(
                super::drag_threads::ROWS,
                super::list::row_id(&self.mails[newest], self.account_of(&self.mails[newest]))
                    as u64,
            ))
            .map(|d| {
                super::keyboard_menus::on_show_menu(d, cx, move |this, window, cx| {
                    this.open_sender_group_menu_by_keys(newest, window, cx)
                })
            })
            .when(lit, |d| {
                d.child(super::keyboard_menus::keyed_place(
                    super::keyboard_menus::Keyed::Row(newest),
                ))
            })
            .group("row")
            .relative()
            .flex()
            .flex_none()
            .h(dp(text.height()))
            .text_size(dp(text.size))
            .line_height(dp(text.line))
            .gap(dp(ROW_PAD))
            .px(dp(ROW_PAD))
            .py(dp(text.pad))
            .rounded(dp(ROW_RADIUS))
            .cursor_pointer()
            .when(striped && !lit, |d| d.bg(t.stripe()))
            .when(lit, |d| d.bg(t.selected))
            .when(!lit, |d| d.hover(move |s| s.bg(hover)))
            .when(said.unread, |d| {
                let dot = if stand_out {
                    UNREAD_DOT_LARGE
                } else {
                    UNREAD_DOT
                };
                d.child(
                    div()
                        .absolute()
                        .left(dp((ROW_PAD - dot) / 2.))
                        .top(dp(text.pad + text.beside() / 2. - dot / 2.))
                        .size(dp(dot))
                        .rounded_full()
                        .bg(t.violet),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(dp(text.beside()))
                    .child(self.people_faces(&said.faces, text.avatar, ring)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(dp(0.))
                    .gap(dp(LINE_GAP))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(dp(8.))
                            .h(dp(text.first))
                            .child(name)
                            .child(beside.unwrap_or_else(|| div().flex_1()))
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .when(text.one_line || self.no_split(), |d| {
                                        d.justify_end().min_w(dp(42.))
                                    })
                                    .when(quick, |d| d.group_hover("row", |s| s.invisible()))
                                    .child(mono(
                                        time,
                                        if stand_out && said.newest_unread {
                                            t.text2
                                        } else {
                                            t.text3
                                        },
                                    )),
                            )
                            .map(|d| match quick_strip {
                                Some(strip) => d.relative().child(strip),
                                None => d,
                            }),
                    )
                    .children(under),
            )
    }
}

/// A group's row in words, as a screen reader says it.
fn group_words(said: &GroupRow, time: &str) -> SharedString {
    let mut parts: Vec<String> = Vec::new();
    if said.unread {
        parts.push(t!("list-row-unread-a11y").to_string());
    }
    parts.push(
        t!(
            "list-row-a11y",
            sender = said.name.to_string(),
            subject = said.subject.to_string(),
            time = time.to_string()
        )
        .to_string(),
    );
    parts.push(t!("list-row-group-a11y").to_string());
    parts.push(t!("count-conversations", n = said.count).to_string());
    crate::a11y::spoken_join(&parts).into()
}
