//! Settings › Appearance › Grouped senders: the addresses and domains whose conversations
//! share a row in the inbox (`sender_groups`), each with Remove. They are added from the
//! mail itself ("Group mail from", `grouping_menu`), or several at once from the frequent
//! senders under them.

use super::*;
use std::collections::HashSet;

/// Who was grouped when the senders were counted, and each sender with their conversations.
type Counted = (Vec<String>, Vec<(String, usize)>);

/// How many of the grouped are shown before "Show more", so the frequent senders under them
/// stay near.
const SHOWN: usize = 5;

/// The frequent senders the page offers.
#[derive(Default)]
pub(super) struct Frequent {
    /// `None` until counted.
    counted: Option<Counted>,
    counting: bool,
    picked: HashSet<String>,
    /// All the grouped are shown.
    all_grouped: bool,
}

impl SettingsWindow {
    /// Appearance's row that opens the page: how many there are, and a chevron.
    pub(super) fn grouped_row(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let shown = match self.owner.read(cx).grouped.len() {
            0 => t!("settings-grouped-count-none").to_string(),
            n => n.to_string(),
        };
        let hover = t.hover;
        div()
            .id("grouped-senders")
            // Opens its page: a button named by its row, the count its value.
            .role(Role::Button)
            .spoken(t!("settings-grouped"), t!("settings-grouped-what"))
            .aria_value(shown.clone())
            .stop(self.stops.get("grouped-senders", cx), t)
            .rounded(dp(14.))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(row(
                t,
                &setting!(
                    Appearance,
                    "grouped-senders",
                    "settings-grouped",
                    "settings-grouped-what",
                    keywords = ["group", "sender", "domain", "bundle"]
                )
                .label(),
                &t!("settings-grouped-what"),
                div()
                    .flex()
                    .items_center()
                    .gap(dp(6.))
                    .text_color(t.text3)
                    .child(shown)
                    .child(icon("next", 14., t.text3)),
            ))
            .on_click(cx.listener(|this, _, _, cx| {
                this.grouped_page = true;
                cx.notify();
            }))
            .into_any_element()
    }

    /// The page: everyone grouped, then the frequent senders who could be.
    pub(super) fn grouped_senders(&mut self, t: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let entries = self.owner.read(cx).grouped.clone();
        self.count_frequent(&entries, cx);
        let mut page = self.grouped_list(t, entries, cx);
        page.extend(self.frequent_senders(t, cx));
        page
    }

    /// A card with everyone grouped, and how to group someone; a line saying so when no one
    /// is.
    fn grouped_list(
        &mut self,
        t: &Theme,
        entries: Vec<String>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let how = t!("settings-grouped-how");
        if entries.is_empty() {
            let none = note_row(t, &t!("settings-grouped-none"), &how);
            return vec![group(t, None, vec![none])];
        }
        // One alone is not worth hiding: its button would take as much room.
        let more = entries.len().saturating_sub(SHOWN);
        let folds = more > 1;
        let shown = if folds && !self.frequent.all_grouped {
            SHOWN
        } else {
            entries.len()
        };
        let rows = entries
            .into_iter()
            .take(shown)
            .enumerate()
            .map(|(i, entry)| {
                let removed = entry.clone();
                let remove = t!("settings-grouped-remove");
                row(
                    t,
                    &entry,
                    "",
                    button(t, ButtonKind::Secondary, &remove, None)
                        .id(("ungroup-sender", i))
                        .a11y_button(remove.clone())
                        .aria_description(entry.clone())
                        .stop(self.stops.get(("ungroup-sender", i), cx), t)
                        .press_soft()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.owner.update(cx, |n, cx| n.ungroup(&removed, cx))
                        })),
                )
            })
            .collect();
        let what = format!("{} {how}", t!("settings-grouped-what"));
        let fold = folds.then(|| {
            let said = if self.frequent.all_grouped {
                t!("settings-grouped-less")
            } else {
                t!("settings-grouped-more", n = more)
            };
            div()
                .flex()
                .justify_end()
                .child(
                    button(t, ButtonKind::Secondary, &said, None)
                        .id("fold-grouped")
                        .a11y_button(said.clone())
                        .stop(self.stops.get("fold-grouped", cx), t)
                        .press_soft()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.frequent.all_grouped = !this.frequent.all_grouped;
                            cx.notify();
                        })),
                )
                .into_any_element()
        });
        let mut list = vec![group(t, None, rows)];
        list.extend(fold);
        list.push(
            div()
                .id("grouped-what")
                .role(Role::Label)
                .aria_label(what.clone())
                .px(dp(4.))
                .mt(dp(-4.))
                .child(meta(what, t.text3))
                .into_any_element(),
        );
        list
    }

    /// Counts the frequent senders, in the background, unless they were counted with
    /// `grouped` as it is.
    fn count_frequent(&mut self, grouped: &[String], cx: &mut Context<Self>) {
        let counted = self.frequent.counted.as_ref();
        if self.frequent.counting || counted.is_some_and(|(for_, _)| for_ == grouped) {
            return;
        }
        self.frequent.counting = true;
        let grouped = grouped.to_vec();
        let count = self.owner.read(cx).count_senders(cx);
        cx.spawn(async move |this, cx| {
            let top = count.await;
            this.update(cx, |this, cx| {
                this.frequent.counting = false;
                this.frequent
                    .picked
                    .retain(|picked| top.iter().any(|(address, _)| address == picked));
                this.frequent.counted = Some((grouped, top));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A card of the frequent senders, each with a box to tick, and the buttons that tick
    /// them all and group the ticked. Nothing while there is no one to offer.
    fn frequent_senders(&mut self, t: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some((_, top)) = self.frequent.counted.clone() else {
            return Vec::new();
        };
        if top.is_empty() {
            return Vec::new();
        }
        let rows = top
            .iter()
            .enumerate()
            .map(|(i, (address, n))| {
                let on = self.frequent.picked.contains(address);
                let picked = address.clone();
                let detail = t!("settings-grouped-frequent-count", n = *n);
                row(
                    t,
                    address,
                    &detail,
                    div()
                        .id(("pick-sender", i))
                        .role(Role::CheckBox)
                        .aria_label(address.clone())
                        .aria_description(detail.clone())
                        .aria_toggled(on.into())
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(dp(18.))
                        .rounded(dp(5.))
                        .border_1()
                        .border_color(if on { t.violet } else { t.border_strong })
                        .when(on, |d| {
                            d.bg(t.violet).child(icon("done", 12., gpui::white()))
                        })
                        .cursor_pointer()
                        .stop(self.stops.get(("pick-sender", i), cx), t)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.frequent.picked.remove(&picked) {
                                this.frequent.picked.insert(picked.clone());
                            }
                            cx.notify();
                        })),
                )
            })
            .collect();
        let all = t!("settings-grouped-frequent-all");
        let selected = t!("settings-grouped-frequent-group");
        let every: Vec<String> = top.into_iter().map(|(address, _)| address).collect();
        let buttons = div()
            .flex()
            .justify_end()
            .gap(dp(8.))
            .child(
                button(t, ButtonKind::Secondary, &all, None)
                    .id("pick-all-senders")
                    .a11y_button(all.clone())
                    .stop(self.stops.get("pick-all-senders", cx), t)
                    .press_soft()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.frequent.picked = every.iter().cloned().collect();
                        cx.notify();
                    })),
            )
            .child(
                button(t, ButtonKind::Primary, &selected, None)
                    .id("group-picked")
                    .a11y_button(selected.clone())
                    .stop(self.stops.get("group-picked", cx), t)
                    .press_soft()
                    .on_click(cx.listener(|this, _, _, cx| this.group_picked(cx))),
            );
        let heading = t!("settings-grouped-frequent");
        vec![
            div()
                .id("frequent-senders")
                .role(Role::Label)
                .aria_label(heading.clone())
                .px(dp(4.))
                .child(meta(heading, t.text3))
                .into_any_element(),
            group(t, None, rows),
            buttons.into_any_element(),
        ]
    }

    /// Groups the ticked senders, the most frequent first.
    fn group_picked(&mut self, cx: &mut Context<Self>) {
        let Some((_, top)) = &self.frequent.counted else {
            return;
        };
        let picked: Vec<String> = top
            .iter()
            .map(|(address, _)| address)
            .filter(|address| self.frequent.picked.contains(*address))
            .cloned()
            .collect();
        if picked.is_empty() {
            return;
        }
        self.frequent.picked.clear();
        self.owner
            .update(cx, |n, cx| n.group_addresses(&picked, cx));
        cx.notify();
    }
}
