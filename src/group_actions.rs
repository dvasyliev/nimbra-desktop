//! A grouped sender's row takes the actions an ordinary row does, on every conversation
//! it holds. While the row is lit (by the keys, its menu, a quick action, a swipe or a
//! drag) its conversations are what an action applies to (`targets`).

use super::grouped_list::SenderGroup;
use super::*;
use nimbra_core::mail::Person;

/// The most senders of one group its menu offers to prioritize.
const MENU_SENDERS: usize = 10;

impl Nimbra {
    /// The group whose row is lit.
    pub(super) fn lit_group(&self) -> Option<SenderGroup> {
        let lit = self.group_cursor.as_ref()?;
        let groups = self.sender_groups_in(&self.shown_rows());
        groups.into_iter().find(|group| group.entry == *lit)
    }

    /// The group whose row stands for the conversation in `row`, its newest.
    pub(super) fn group_led_by(&self, row: usize) -> Option<SenderGroup> {
        if self.grouped.is_empty() {
            return None;
        }
        let groups = self.sender_groups_in(&self.shown_rows());
        groups.into_iter().find(|group| group.rows[0] == row)
    }

    /// Whether an action applies to several conversations at once: the picked ones, or a
    /// lit group's.
    pub(super) fn acts_on_many(&self) -> bool {
        self.picked.len() >= 2 || self.group_cursor.is_some()
    }

    /// Lights the group led by `row`, so that the next action is for all of it.
    pub(super) fn light_group_of(&mut self, row: usize, cx: &mut Context<Self>) -> bool {
        let Some(group) = self.group_led_by(row) else {
            return false;
        };
        self.group_cursor = Some(group.entry);
        self.picked.clear();
        self.pick_end = None;
        self.list_cursor = true;
        self.open_when_listed = None;
        cx.notify();
        true
    }

    /// `aim`, for the actions a group's row takes too.
    pub(super) fn aim_many(&mut self, cx: &mut Context<Self>) -> bool {
        self.group_cursor.is_some() || self.aim(cx)
    }

    /// Who wrote a group's conversations, the newest first, each with one of theirs: an
    /// address's group has its one sender, a domain's each address of it.
    pub(super) fn group_senders(&self, group: &SenderGroup) -> Vec<(Person, usize)> {
        let mut senders: Vec<(Person, usize)> = Vec::new();
        for &row in &group.rows {
            let Some((from, _)) = self.priority_sender_at(row) else {
                continue;
            };
            let address = from.address.trim().to_lowercase();
            let of_group = match address.split_once('@') {
                Some((_, domain)) if !group.entry.contains('@') => domain == group.entry,
                _ => address == group.entry,
            };
            let listed = |(p, _): &(Person, usize)| p.address.trim().eq_ignore_ascii_case(&address);
            if of_group && !senders.iter().any(listed) {
                senders.push((from, row));
            }
            if senders.len() == MENU_SENDERS {
                break;
            }
        }
        senders
    }

    /// Prioritizes the `n`th sender of the lit group, or stops.
    pub(super) fn toggle_group_sender(&mut self, n: usize, cx: &mut Context<Self>) {
        let Some(group) = self.lit_group() else {
            return;
        };
        if let Some((from, row)) = self.group_senders(&group).into_iter().nth(n) {
            let on = !self.is_priority_sender(&from.address);
            self.set_priority_sender(&from, Some(row), on, cx);
        }
    }

    /// The sender the keys and the palette prioritize: the lit group's, where it has just
    /// the one, else the open conversation's.
    pub(super) fn sender_to_prioritize(&self) -> Option<(Person, usize)> {
        match self.lit_group() {
            Some(group) => {
                let mut senders = self.group_senders(&group);
                (senders.len() == 1).then(|| senders.remove(0))
            }
            None => (self.priority_sender_at(self.selected)).map(|(from, _)| (from, self.selected)),
        }
    }
}
