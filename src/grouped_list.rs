//! The inbox's rows once senders are grouped (`sender_groups`): which conversations share a
//! row, which keep one of their own, and where the keys go among them. `visible` goes on
//! being every conversation the mailbox lists.

use super::list::Slot;
use super::*;
use std::collections::HashSet;

/// A grouped sender's conversations in the list, two or more, in its order (newest first).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SenderGroup {
    /// The address or domain they are grouped under (`Nimbra::grouped`).
    pub entry: String,
    pub rows: Vec<usize>,
}

/// The rows the keys move along, in the list's order, and the groups among them.
pub(super) struct Stops {
    /// Each a `Slot::Row`, or a `Slot::Group` by its newest conversation.
    pub slots: Vec<Slot>,
    pub groups: Vec<SenderGroup>,
}

impl Stops {
    fn group_at(&self, slot: Slot) -> Option<&SenderGroup> {
        match slot {
            Slot::Group(newest) => self.groups.iter().find(|g| g.rows[0] == newest),
            _ => None,
        }
    }

    fn of_group(&self, entry: &str) -> Option<usize> {
        let group = self.groups.iter().find(|g| g.entry == entry)?;
        self.slots
            .iter()
            .position(|s| *s == Slot::Group(group.rows[0]))
    }
}

impl Nimbra {
    /// The groups among the `visible` rows, in the list's order. A sender with a single
    /// conversation keeps its plain row; with Starred first, a starred one stands in
    /// Starred, out of its group.
    pub(super) fn sender_groups_in(&self, visible: &[usize]) -> Vec<SenderGroup> {
        let mut groups: Vec<SenderGroup> = Vec::new();
        if self.grouped.is_empty() || !inbox_like(self.mailbox) {
            return groups;
        }
        let mut own: HashMap<&str, Vec<String>> = HashMap::new();
        for &i in visible {
            let mail = &self.mails[i];
            if self.look.starred_first && mail.starred {
                continue;
            }
            let account = self.account_of(mail);
            let own = own
                .entry(account)
                .or_insert_with(|| self.own_addresses(account));
            let Some(entry) = finder::related_person(&mail.row, own)
                .and_then(|address| crate::sender_groups::group_of(&self.grouped, address))
            else {
                continue;
            };
            match groups.iter_mut().find(|g| g.entry == entry) {
                Some(group) => group.rows.push(i),
                None => groups.push(SenderGroup {
                    entry: entry.to_string(),
                    rows: vec![i],
                }),
            }
        }
        groups.retain(|g| g.rows.len() >= 2);
        groups
    }

    /// The conversations with a row of their own: `visible` without those in a group. Only
    /// these are selected by themselves, picked, or read ahead.
    pub(super) fn own_rows(&self) -> Vec<usize> {
        let visible = self.visible();
        let grouped: HashSet<usize> = self
            .sender_groups_in(&visible)
            .into_iter()
            .flat_map(|g| g.rows)
            .collect();
        visible
            .into_iter()
            .filter(|i| !grouped.contains(i))
            .collect()
    }

    pub(super) fn stops(&self) -> Stops {
        let visible = self.visible();
        let groups = self.sender_groups_in(&visible);
        Stops {
            slots: stops_of(&visible, &groups),
            groups,
        }
    }

    /// Where the keys are among `stops`: on the group lit, else on the selected row, or the
    /// group it is in.
    pub(super) fn cursor_in(&self, stops: &Stops) -> Option<usize> {
        if let Some(at) = self
            .group_cursor
            .as_ref()
            .and_then(|entry| stops.of_group(entry))
        {
            return Some(at);
        }
        let row = stops
            .slots
            .iter()
            .position(|s| *s == Slot::Row(self.selected));
        row.or_else(|| {
            let holds = |g: &&SenderGroup| g.rows.contains(&self.selected);
            stops.of_group(&stops.groups.iter().find(holds)?.entry)
        })
    }

    /// Lights the group's row `slot`, as the keys come to it: nothing opens, and the reader
    /// keeps what it shows. Whether it is a group's.
    pub(super) fn light_group(&mut self, slot: Slot, stops: &Stops) -> bool {
        let Some(group) = stops.group_at(slot) else {
            return false;
        };
        self.group_cursor = Some(group.entry.clone());
        self.picked.clear();
        self.pick_end = None;
        self.list_cursor = true;
        self.open_when_listed = None;
        self.reveal_row.set(true);
        true
    }

    /// The first key with nothing open: lights a group when it is what the key would come to
    /// first (the first unread one with Space for the next unread on, else the top one).
    /// Whether it did.
    pub(super) fn aim_at_group(&mut self) -> bool {
        let stops = self.stops();
        let first = self
            .space_lights()
            .then(|| self.first_unread_in(&stops))
            .flatten()
            .or_else(|| {
                // With no split the row under the keys stays the one selected.
                let at = if self.list_fills() {
                    self.cursor_in(&stops)?
                } else {
                    0
                };
                stops.slots.get(at).copied()
            });
        first.is_some_and(|slot| self.light_group(slot, &stops))
    }

    /// The newest conversation of the group the keys are on.
    pub(super) fn lit_group(&self) -> Option<usize> {
        let entry = self.group_cursor.as_ref()?;
        let groups = self.sender_groups_in(&self.visible());
        groups.iter().find(|g| g.entry == *entry).map(|g| g.rows[0])
    }

    /// The next stop below the keys with unread mail, in the list's order: a conversation,
    /// or a group with any. None at the end of the list: it does not wrap.
    pub(super) fn next_unread_in(&self, stops: &Stops) -> Option<Slot> {
        let at = self.cursor_in(stops)?;
        stops.slots[at + 1..]
            .iter()
            .copied()
            .find(|&slot| self.unread_at(slot, stops))
    }

    /// The first stop with unread mail, for Space with nothing open.
    pub(super) fn first_unread_in(&self, stops: &Stops) -> Option<Slot> {
        let mut slots = stops.slots.iter().copied();
        slots.find(|&slot| self.unread_at(slot, stops))
    }

    fn unread_at(&self, slot: Slot, stops: &Stops) -> bool {
        match slot {
            Slot::Row(i) => self.mails[i].unread,
            slot => stops
                .group_at(slot)
                .is_some_and(|g| g.rows.iter().any(|&i| self.mails[i].unread)),
        }
    }

    /// The selection on the first row of its own. With only groups listed the reader waits:
    /// nothing of a group opens by itself. Whether the selected one may open.
    pub(super) fn select_first(&mut self) -> bool {
        if let Some(&first) = self.own_rows().first() {
            self.selected = first;
            return true;
        }
        let visible = self.visible();
        self.selected = visible.first().copied().unwrap_or(0);
        if visible.is_empty() {
            return true;
        }
        self.reader_idle = true;
        false
    }

    /// The row that takes the place of `index` once it leaves the list: the next one of its
    /// own, else the one before. None when only groups are left.
    pub(super) fn row_after(&self, index: usize) -> Option<usize> {
        let visible = self.visible();
        let own: HashSet<usize> = self.own_rows().into_iter().collect();
        let at = visible.iter().position(|i| *i == index)?;
        let is_own = |i: &&usize| own.contains(i);
        visible[at + 1..]
            .iter()
            .find(is_own)
            .or_else(|| visible[..at].iter().rev().find(is_own))
            .copied()
    }

    /// Before each frame, as mail comes and goes: a group no longer listed is not lit, and a
    /// conversation that joined a group is not picked, nor under the keys by itself.
    pub(super) fn tend_groups(&mut self) {
        if self.grouped.is_empty() && self.group_cursor.is_none() {
            return;
        }
        let groups = self.sender_groups_in(&self.visible());
        self.group_cursor
            .take_if(|lit| !groups.iter().any(|g| g.entry == *lit));
        let picked = self.picked.len();
        self.picked
            .retain(|i| !groups.iter().any(|g| g.rows.contains(i)));
        if self.picked.len() < picked && self.picked.len() < 2 {
            self.picked.clear();
        }
        if self.list_fills() && self.list_cursor && self.group_cursor.is_none() {
            let holds = |g: &&SenderGroup| g.rows.contains(&self.selected);
            self.group_cursor = groups.iter().find(holds).map(|g| g.entry.clone());
        }
    }

    /// A group's row in the list, `newest` its newest conversation.
    pub(super) fn group_row(&self, t: &Theme, newest: usize) -> Div {
        div()
            .h(dp(self.row_text().height()))
            .text_color(t.text)
            .child(self.mails[newest].sender.clone())
    }
}

/// The `visible` rows with each group's drawn as one, where its newest conversation is.
pub(super) fn stops_of(visible: &[usize], groups: &[SenderGroup]) -> Vec<Slot> {
    let grouped: HashSet<usize> = groups.iter().flat_map(|g| g.rows.iter().copied()).collect();
    visible
        .iter()
        .filter_map(|&i| {
            if groups.iter().any(|g| g.rows[0] == i) {
                Some(Slot::Group(i))
            } else {
                (!grouped.contains(&i)).then_some(Slot::Row(i))
            }
        })
        .collect()
}
