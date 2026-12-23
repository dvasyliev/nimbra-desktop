//! "Group mail from": the menu that puts a sender's conversations in one row of the inbox,
//! or takes them out again (`sender_groups`), and its Undo. It opens beside the menu of a
//! conversation's or a group's row, in the place of a message's ⋯ menu, or at the open
//! conversation's row from the command palette or its key.

use super::grouped_list::SenderGroup;
use super::menus::Menu;
use super::*;
use crate::sender_groups::{Choice, choose, domain_of, group_of};

/// Whose mail the menu groups, and what it offers for them.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Grouping {
    address: String,
    /// The person, or for a domain's group the domain.
    name: SharedString,
    pub choices: Vec<Choice>,
}

impl Grouping {
    fn of(address: &str, name: &str) -> Self {
        let domain = domain_of(address).map(|_| Choice::Domain);
        Self {
            address: address.to_string(),
            name: short(name, 32),
            choices: [Choice::Off, Choice::Address]
                .into_iter()
                .chain(domain)
                .collect(),
        }
    }

    /// What opens it, and its heading where nothing beside it says so.
    pub fn title(&self) -> SharedString {
        t!("actions-menu-group-from", name = self.name.clone())
    }

    fn domain(&self) -> String {
        domain_of(&self.address).unwrap_or_default()
    }
}

/// What the screenshot states open beside the grouped list (`NIMBRA_SCREEN`).
#[derive(Clone, Copy)]
pub(super) enum OnStart {
    /// The first group, as its own list.
    Group,
    /// The first group's right-click menu.
    GroupMenu,
    /// The open conversation's right-click menu.
    RowMenu,
    /// The open message's ⋯ menu.
    MessageMenu,
    /// Whom to group, by itself.
    Choices,
}

impl OnStart {
    pub(super) fn of(screen: &str) -> Option<Self> {
        Some(match screen {
            "grouped-open" => Self::Group,
            "grouped-menu" => Self::GroupMenu,
            "grouped-row" => Self::RowMenu,
            "grouped-message" => Self::MessageMenu,
            "grouped-choices" => Self::Choices,
            _ => return None,
        })
    }
}

impl Nimbra {
    pub(super) fn open_on_start(
        &mut self,
        opens: OnStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let groups = self.sender_groups_in(&self.shown_rows());
        let Some(first) = groups.first() else {
            return;
        };
        match opens {
            OnStart::Group => self.open_group(&first.entry, false, cx),
            OnStart::GroupMenu => self.open_sender_group_menu_by_keys(first.rows[0], window, cx),
            OnStart::RowMenu => self.open_row_menu_by_keys(self.selected, window, cx),
            OnStart::MessageMenu => self.toggle_menu(Menu::Message(0), window, cx),
            OnStart::Choices => self.open_grouping_here(window, cx),
        }
    }

    /// The menu for the person the conversation in `row` is with: none when it is only
    /// with yourself.
    pub(super) fn grouping_of_row(&self, row: usize) -> Option<Grouping> {
        let address = self.sender_address_at(row)?;
        let person = self.row_person(&self.mails[row]);
        Some(Grouping::of(&address, person.label()))
    }

    /// The menu for whoever sent the open conversation's message at `at`: none for yours.
    pub(super) fn grouping_of_message(&self, at: usize) -> Option<Grouping> {
        let from = self.message_header_at(at)?.from;
        let address = from.address.trim();
        let own = self.own_addresses(self.account_of(self.mails.get(self.selected)?));
        let mine = own.iter().any(|own| own.eq_ignore_ascii_case(address));
        (mail::is_address(address) && !mine).then(|| Grouping::of(address, from.label()))
    }

    /// The menu for a group's row, by its newest conversation: a domain's offers no single
    /// address, as it stands for no one person.
    pub(super) fn grouping_of_group(&self, newest: usize) -> Option<Grouping> {
        let groups = self.sender_groups_in(&self.shown_rows());
        let group: &SenderGroup = groups.iter().find(|g| g.rows[0] == newest)?;
        let mut grouping = self.grouping_of_row(newest)?;
        if !group.entry.contains('@') {
            grouping.name = group.entry.clone().into();
            grouping.choices.retain(|c| *c != Choice::Address);
        }
        Some(grouping)
    }

    /// The menu for the open conversation, as the command palette and its key ask for it:
    /// none with several picked.
    pub(super) fn grouping_here(&self) -> Option<Grouping> {
        (self.picked.len() < 2)
            .then(|| self.grouping_of_row(self.selected))
            .flatten()
    }

    /// The menu's items: the choice that holds now has a tick, the others none.
    pub(super) fn grouping_items(
        &self,
        grouping: &Grouping,
        t: &Theme,
    ) -> Vec<(&'static str, SharedString, Hsla)> {
        let held = self.grouping_held(grouping);
        grouping
            .choices
            .iter()
            .map(|choice| {
                let label = match choice {
                    Choice::Off => t!("actions-menu-group-off"),
                    Choice::Address => t!("actions-menu-group-address"),
                    Choice::Domain => t!("actions-menu-group-domain", domain = grouping.domain()),
                };
                let tick = if *choice == held {
                    t.text
                } else {
                    gpui::transparent_black()
                };
                ("done", label, tick)
            })
            .collect()
    }

    fn grouping_held(&self, grouping: &Grouping) -> Choice {
        match group_of(&self.grouped, &grouping.address) {
            None => Choice::Off,
            Some(entry) if entry.contains('@') => Choice::Address,
            Some(_) => Choice::Domain,
        }
    }

    /// Opens the menu by itself, at `at` (design points).
    pub(super) fn open_grouping(
        &mut self,
        grouping: Grouping,
        at: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.grouping = Some(grouping);
        self.menu_at = at;
        self.menu_dismissed = None;
        self.toggle_menu(Menu::Grouping, window, cx);
    }

    /// The menu's item `index` was chosen.
    pub(super) fn grouping_chosen(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(grouping) = self.grouping.take() else {
            return;
        };
        if let Some(choice) = grouping.choices.get(index) {
            self.set_grouping(&grouping, *choice, cx);
        }
    }

    /// Groups a sender's mail as chosen, or no longer, with an Undo.
    fn set_grouping(&mut self, grouping: &Grouping, choice: Choice, cx: &mut Context<Self>) {
        let held = self.grouping_held(grouping);
        let entries = choose(&self.grouped, &grouping.address, choice);
        if choice == held || entries == self.grouped {
            return;
        }
        let name = if Choice::Domain == (if choice == Choice::Off { held } else { choice }) {
            grouping.domain().into()
        } else {
            grouping.name.clone()
        };
        let said = if choice == Choice::Off {
            t!("actions-ungrouped-name", name = name)
        } else {
            t!("actions-grouped-name", name = name)
        };
        let before = self.grouped.clone();
        self.set_grouped(entries, cx);
        self.offer_undo(said, cx);
        self.undo_grouping = Some(before);
    }

    /// Settings › Appearance › Grouped senders › Remove.
    pub(super) fn ungroup(&mut self, entry: &str, cx: &mut Context<Self>) {
        let mut entries = self.grouped.clone();
        entries.retain(|kept| kept != entry);
        self.set_grouped(entries, cx);
    }

    /// Settings › Appearance › Grouped senders › Group selected.
    pub(super) fn group_addresses(&mut self, addresses: &[String], cx: &mut Context<Self>) {
        let mut entries = self.grouped.clone();
        for address in addresses {
            entries = choose(&entries, address, Choice::Address);
        }
        self.set_grouped(entries, cx);
    }

    /// The addresses and domains grouped from now on, kept. An Undo still offered for the
    /// change before goes: it would bring back the list as it was then.
    pub(super) fn set_grouped(&mut self, entries: Vec<String>, cx: &mut Context<Self>) {
        if self.undo_grouping.take().is_some() {
            self.close_undo(cx);
        }
        crate::sender_groups::changed(&entries);
        self.grouped = entries;
        cx.background_spawn(async { crate::sender_groups::save() })
            .detach();
        cx.notify();
    }

    /// `Z` after a sender was grouped or ungrouped: as it was before. Whether there was one.
    pub(super) fn undo_grouped(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(before) = self.undo_grouping.take() else {
            return false;
        };
        self.close_undo(cx);
        self.set_grouped(before, cx);
        true
    }
}
