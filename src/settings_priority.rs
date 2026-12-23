//! Settings › Appearance › Priority senders: whose new mail goes to the Priority section,
//! each with Remove. They are added from the mail itself (its ⋯ and the row's menu).

use super::*;

impl SettingsWindow {
    /// Appearance's row that opens the page: how many there are, and a chevron.
    pub(super) fn priority_row(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let shown = match self.owner.read(cx).priority.senders.addresses().count() {
            0 => t!("settings-priority-count-none").to_string(),
            n => n.to_string(),
        };
        let hover = t.hover;
        div()
            .id("priority-senders")
            // Opens its page: a button named by its row, the count its value.
            .role(Role::Button)
            .spoken(t!("settings-priority"), t!("settings-priority-what"))
            .aria_value(shown.clone())
            .stop(self.stops.get("priority-senders", cx), t)
            .rounded(dp(14.))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(row(
                t,
                &setting!(
                    Appearance,
                    "priority-senders",
                    "settings-priority",
                    "settings-priority-what",
                    keywords = ["priority", "sender", "important", "vip"]
                )
                .label(),
                &t!("settings-priority-what"),
                div()
                    .flex()
                    .items_center()
                    .gap(dp(6.))
                    .text_color(t.text3)
                    .child(shown)
                    .child(icon("next", 14., t.text3)),
            ))
            .on_click(cx.listener(|this, _, _, cx| {
                this.priority_page = true;
                cx.notify();
            }))
            .into_any_element()
    }

    /// The page: a card with every priority sender, and how to add one; a line saying so
    /// when there is none.
    pub(super) fn priority_senders(
        &mut self,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let how = t!("settings-priority-how");
        let addresses: Vec<String> = (self.owner.read(cx).priority.senders.addresses())
            .map(str::to_string)
            .collect();
        if addresses.is_empty() {
            let none = note_row(t, &t!("settings-priority-none"), &how);
            return vec![group(t, None, vec![none])];
        }
        let rows = addresses
            .into_iter()
            .enumerate()
            .map(|(i, address)| {
                let removed = mail::Person {
                    name: String::new(),
                    address: address.clone(),
                };
                let remove = t!("settings-priority-remove");
                row(
                    t,
                    &address,
                    "",
                    button(t, ButtonKind::Secondary, &remove, None)
                        .id(("remove-priority-sender", i))
                        .a11y_button(remove.clone())
                        .aria_description(address.clone())
                        .stop(self.stops.get(("remove-priority-sender", i), cx), t)
                        .press_soft()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.owner.update(cx, |n, cx| {
                                n.set_priority_sender(&removed, None, false, cx)
                            })
                        })),
                )
            })
            .collect();
        let what = format!("{} {how}", t!("settings-priority-what"));
        vec![
            group(t, None, rows),
            div()
                .id("priority-what")
                .role(Role::Label)
                .aria_label(what.clone())
                .px(dp(4.))
                .mt(dp(-4.))
                .child(meta(what, t.text3))
                .into_any_element(),
        ]
    }
}
