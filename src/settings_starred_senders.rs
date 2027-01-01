//! Settings › Appearance › Starred senders: the switch and Starred first where it is off, and a
//! page of its own for the senders, with Remove and its Undo.

use super::*;
use nimbra_core::settings::StarredSender;

/// The stop of the row on Appearance that opens the page.
const ROW: &str = "starred-senders-list";

/// What the page holds besides the senders.
#[derive(Default)]
pub(super) struct Pane {
    /// Its page is open, from its row on Appearance.
    page: bool,
    /// The sender just removed, for Undo.
    removed: Option<StarredSender>,
}

impl SettingsWindow {
    /// Appearance's switch; while on, the row that opens the page (how many senders there are
    /// as its value) and what Starred first being off means for them.
    pub(super) fn starred_senders_rows(
        &self,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let n = self.owner.read(cx);
        let on = n.settings.starred_senders_on;
        let starred_first = n.look.starred_first;
        let count = n.settings.starred_senders.len();
        let switch = self.toggle(
            t,
            setting!(
                Appearance,
                "starred-senders",
                "settings-starred-senders",
                "settings-starred-senders-what",
                keywords = ["vip", "star", "important", "people"]
            ),
            on,
            cx,
            |n| {
                let on = !n.settings.starred_senders_on;
                n.settings.set_starred_senders_on(on, crate::when::now_ms());
            },
        );
        let mut out = vec![group(t, None, vec![switch])];
        if !on {
            return out;
        }
        let list = setting!(
            Appearance,
            "starred-senders-list",
            "settings-starred-senders-list",
            "settings-starred-senders-list-what",
            keywords = ["vip", "remove"],
            available = |n| n.settings.starred_senders_on
        );
        out.push(self.page_row(t, ROW, list, count, Self::open_starred_senders, cx));

        if !starred_first {
            let turn_on = t!("starred-senders-turn-on");
            let button = button(t, ButtonKind::Secondary, &turn_on, None)
                .id("starred-senders-first")
                .a11y_button(turn_on.clone())
                .stop(self.stops.get("starred-senders-first", cx).round(9.), t)
                .press_soft()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.owner.update(cx, |n, cx| {
                        let look = crate::list_look::ListLook {
                            starred_first: true,
                            ..n.look
                        };
                        n.set_look(look, cx);
                    })
                }));
            let off = row(
                t,
                &t!("starred-senders-first-off"),
                &t!("starred-senders-first-off-what"),
                button,
            );
            out.push(group(t, None, vec![off]));
        }
        out
    }

    pub(super) fn open_starred_senders(&mut self, cx: &mut Context<Self>) {
        self.starred_senders.page = true;
        self.focus_on_page("settings-back", cx);
    }

    /// Whether the page is what Settings shows.
    pub(super) fn on_starred_senders(&self) -> bool {
        self.tab == Tab::Appearance && self.starred_senders.page
    }

    /// Back from the page, the keys on the row it was opened from; whether it was open.
    pub(super) fn close_starred_senders(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.on_starred_senders();
        self.starred_senders = Pane::default();
        if open {
            self.focus_on_page(ROW, cx);
        }
        open
    }

    pub(super) fn starred_senders_page(
        &mut self,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let senders = self.owner.read(cx).settings.starred_senders.clone();
        let mut out = Vec::new();

        let mut rows = Vec::new();
        if let Some(gone) = &self.starred_senders.removed {
            let undo = t!("settings-templates-undo");
            let said = t!("starred-senders-removed", name = gone.address.clone());
            rows.push(row_with(
                t,
                spoken_text("starred-sender-removed", said.clone(), div().child(said))
                    .into_any_element(),
                "",
                button(t, ButtonKind::Secondary, &undo, None)
                    .id("starred-sender-undo")
                    .a11y_button(undo.clone())
                    .stop(self.stops.get("starred-sender-undo", cx), t)
                    .press_soft()
                    .on_click(cx.listener(|this, _, _, cx| this.undo_remove_starred(cx))),
            ));
        }
        for (i, sender) in senders.iter().enumerate() {
            let remove = t!("settings-images-from-remove");
            let address = sender.address.clone();
            rows.push(row(
                t,
                &sender.address,
                "",
                button(t, ButtonKind::Secondary, &remove, None)
                    .id(("starred-sender-remove", i))
                    .a11y_button(remove.clone())
                    .aria_description(address.clone())
                    .stop(self.stops.get(("starred-sender-remove", i), cx), t)
                    .press_soft()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.remove_starred(&address, cx);
                    })),
            ));
        }
        if rows.is_empty() {
            let action = t!("actions-menu-star-sender", name = "name@example.com");
            rows.push(note_row(
                t,
                &t!("starred-senders-none"),
                &t!("starred-senders-how", action = action.as_ref()),
            ));
        }
        out.push(group(t, None, rows));
        out
    }

    fn remove_starred(&mut self, address: &str, cx: &mut Context<Self>) {
        self.starred_senders.removed = self.owner.update(cx, |n, cx| n.drop_starred(address, cx));
        cx.notify();
    }

    fn undo_remove_starred(&mut self, cx: &mut Context<Self>) {
        let gone = self.starred_senders.removed.take();
        self.owner.update(cx, |n, cx| {
            n.restore_starred(gone, cx);
            cx.notify();
        });
        cx.notify();
    }
}
