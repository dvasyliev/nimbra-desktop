//! Settings › Appearance › Grouped senders: the addresses and domains whose conversations
//! share a row in the inbox (`sender_groups`), each with Remove. They are added from the
//! mail itself ("Group mail from", `grouping_menu`).

use super::*;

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

    /// The page: a card with everyone grouped, and how to group someone; a line saying so
    /// when no one is.
    pub(super) fn grouped_senders(&mut self, t: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let how = t!("settings-grouped-how");
        let entries = self.owner.read(cx).grouped.clone();
        if entries.is_empty() {
            let none = note_row(t, &t!("settings-grouped-none"), &how);
            return vec![group(t, None, vec![none])];
        }
        let rows = entries
            .into_iter()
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
        vec![
            group(t, None, rows),
            div()
                .id("grouped-what")
                .role(Role::Label)
                .aria_label(what.clone())
                .px(dp(4.))
                .mt(dp(-4.))
                .child(meta(what, t.text3))
                .into_any_element(),
        ]
    }
}
