//! Starred senders (Settings › Appearance): Star sender and Stop starring sender, their
//! Undo, and what Block does to the list. New mail is starred by the engine.

use super::*;
use nimbra_core::settings::StarredSender;

/// The Starred section's newest conversations listed, collapsed.
const SHOWN: usize = 4;

/// What Z takes back after Star sender or Stop starring sender.
pub(super) enum SenderPut {
    /// Added, with the conversation as it was where it had no star yet.
    Added {
        address: String,
        unstarred: Option<Box<Mail>>,
    },
    Removed(StarredSender),
}

impl Nimbra {
    /// The Starred section shows on its own ground, as Starred senders has it.
    pub(super) fn starred_marked(&self) -> bool {
        self.settings.starred_senders_on && self.has_starred_section()
    }

    /// The Starred section lists its newest only (Collapse starred emails).
    fn starred_collapsed(&self) -> bool {
        self.settings.collapse_starred && self.has_starred_section()
    }

    /// The Starred section's rows, newest first.
    fn starred_rows(&self) -> impl Iterator<Item = usize> {
        let query = self.demo_query();
        (0..self.mails.len()).filter(move |&i| {
            self.section_at(i) == list::Section::Starred
                && self.shows(i, &query)
                && !self.is_beyond_the_list(i)
        })
    }

    /// Takes the Starred section's older rows out of `rows`; the open and picked ones stay.
    pub(super) fn keep_newest_starred(&self, rows: &mut Vec<usize>) {
        if !self.starred_collapsed() {
            return;
        }
        let mut listed = 0;
        rows.retain(|&i| {
            if self.section_at(i) != list::Section::Starred {
                return true;
            }
            listed += 1;
            listed <= SHOWN || i == self.selected || self.picked.contains(&i)
        });
    }

    /// Row `i` is one `keep_newest_starred` takes out.
    pub(super) fn past_newest_starred(&self, i: usize) -> bool {
        i != self.selected
            && !self.picked.contains(&i)
            && self.section_at(i) == list::Section::Starred
            && self.starred_collapsed()
            && self.starred_rows().take_while(|&row| row != i).count() >= SHOWN
    }

    /// What opens after row `index` leaves: `next`, or, past the end of the section, the
    /// starred row that moves up into it.
    pub(super) fn starred_moving_up(&self, index: usize, next: Option<usize>) -> Option<usize> {
        let starred = |i| self.section_at(i) == list::Section::Starred;
        if !starred(index) || next.is_some_and(starred) {
            return next;
        }
        self.starred_rows()
            .find(|&i| self.past_newest_starred(i))
            .or(next)
    }

    /// The section has more than it lists: Show all under it.
    pub(super) fn starred_has_more(&self) -> bool {
        self.starred_collapsed()
            && !self.folded_away(list::Section::Starred)
            && self.starred_rows().nth(SHOWN).is_some()
    }

    /// Whether entry `k` is on the Starred section's ground, and whether the ground starts
    /// and ends with it. A row's note is part of its row.
    pub(super) fn starred_ground_at(&self, slots: &[list::Slot], k: usize) -> Option<(bool, bool)> {
        if !self.starred_marked() {
            return None;
        }
        let within = |slot: &list::Slot| match *slot {
            list::Slot::Row(i) => self.section_at(i) == list::Section::Starred,
            list::Slot::ShowStarred => true,
            _ => false,
        };
        let next_within = slots[k + 1..]
            .iter()
            .find(|slot| !matches!(slot, list::Slot::Note(..)))
            .is_some_and(within);
        if slots[k] == list::Slot::Section(list::Section::Starred) {
            return next_within.then_some((true, false));
        }
        within(&slots[k]).then_some((false, !next_within))
    }

    /// Every address any account sends from, and the shown one's.
    fn all_own_addresses(&self) -> Vec<String> {
        self.settings
            .accounts
            .iter()
            .flat_map(|a| self.own_addresses(&a.id))
            .chain([self.account.to_string()])
            .collect()
    }

    /// Who can be starred from the conversation in row `index`: each sender who is not you,
    /// the latest first, three at most.
    pub(super) fn starrables(&self, index: usize) -> Vec<mail::Person> {
        let Some(mail) = self.mails.get(index) else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        Some(&mail.header.from)
            .into_iter()
            .chain(&mail.cast.senders)
            .filter(|person| seen.insert(person.address.trim().to_lowercase()))
            .filter_map(|person| self.starrable(index, Some(person)))
            .take(3)
            .collect()
    }

    /// "Star ana@x.test", or "Stop starring ana@x.test" when they are on the list.
    pub(super) fn star_sender_label(&self, person: &mail::Person) -> SharedString {
        let name = super::finder::shown_address(&person.address);
        if self.settings.is_starred_sender(&person.address) {
            t!("actions-menu-unstar-sender", name = name)
        } else {
            t!("actions-menu-star-sender", name = name)
        }
    }

    /// Whom Star sender is about for the conversation in row `index`: `from` (one message's
    /// sender, from its ⋯), else the latest who is not you. `None` where it is not offered.
    pub(super) fn starrable(
        &self,
        index: usize,
        from: Option<&mail::Person>,
    ) -> Option<mail::Person> {
        if !self.settings.starred_senders_on
            || self.in_drafts()
            || self.in_scheduled()
            || self.in_screener()
            || self.picked.len() >= 2
        {
            return None;
        }
        let mail = self.mails.get(index)?;
        let account = self.account_of(mail);
        if mail.id.as_deref().is_some_and(|id| self.waits(account, id)) {
            return None;
        }
        let own = self.all_own_addresses();
        let theirs = |person: &&mail::Person| {
            mail::is_address(person.address.trim())
                && !nimbra_core::grouping::is_own(&person.address, &own)
        };
        match from {
            Some(from) => Some(from).filter(theirs).cloned(),
            None => self.starrables(index).into_iter().next(),
        }
    }

    /// Star sender, or Stop starring sender, for the selected conversation (`from`: one of
    /// its messages' sender).
    pub(super) fn toggle_star_sender(
        &mut self,
        from: Option<mail::Person>,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let index = self.selected;
        // A lit group's row is no conversation's.
        if self.group_cursor.is_some() || !self.visible().contains(&index) {
            return;
        }
        self.star_sender_at(index, from, cx);
    }

    /// The same for the conversation in row `index`, as its row's menu does.
    pub(super) fn star_sender_at(
        &mut self,
        index: usize,
        from: Option<mail::Person>,
        cx: &mut Context<Self>,
    ) {
        let Some(person) = self.starrable(index, from.as_ref()) else {
            return;
        };
        let name = super::finder::shown_address(&person.address);
        if let Some(removed) = self.settings.forget_starred_sender(&person.address) {
            self.save_settings(cx);
            self.offer_undo(t!("starred-senders-removed", name = name), cx);
            // After the pill: offering it forgets what Z did before.
            self.undo_star_sender = Some(SenderPut::Removed(removed));
            cx.notify();
            return;
        }
        let own = self.all_own_addresses();
        let now = crate::when::now_ms();
        if self
            .settings
            .star_sender(&person.address, now, &own)
            .is_err()
        {
            // Its address was checked (`starrable`): only a full list is refused.
            self.notice = Some(t!("starred-senders-full"));
            cx.notify();
            return;
        }
        self.save_settings(cx);
        let mail = &self.mails[index];
        let unstarred = (!mail.starred).then(|| {
            let mut before = mail.clone();
            before.account = Some(self.account_of(mail).to_string());
            Box::new(before)
        });
        self.offer_undo(t!("starred-senders-added", name = name), cx);
        self.undo_star_sender = Some(SenderPut::Added {
            address: person.address,
            unstarred,
        });
        self.set_row_starred(index, true, cx);
        // Another row's menu leaves the list where it is scrolled.
        if index == self.selected {
            self.reveal_row.set(true);
        }
        cx.notify();
    }

    /// Z after Star sender or Stop starring sender.
    pub(super) fn undo_star_sender_put(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(put) = self.undo_star_sender.take() else {
            return false;
        };
        match put {
            SenderPut::Removed(sender) => self.restore_starred(Some(sender), cx),
            SenderPut::Added { address, unstarred } => {
                self.drop_starred(&address, cx);
                if let Some(before) = unstarred {
                    let (key, account) = self.thread_key(&before);
                    match self.row_of(&key, &account) {
                        Some(row) => self.set_row_starred(row, false, cx),
                        // Another mailbox is open by now: told by its id.
                        None => {
                            for copy in std::iter::once(&*before).chain(&before.duplicates) {
                                self.change_copy(copy, mail::Change::Unstar, cx);
                            }
                        }
                    }
                }
            }
        }
        cx.notify();
        true
    }

    /// Takes `address` off the starred senders (Block does too): what was there, to put
    /// back with `restore_starred`.
    pub(super) fn drop_starred(
        &mut self,
        address: &str,
        cx: &mut Context<Self>,
    ) -> Option<StarredSender> {
        let sender = self.settings.forget_starred_sender(address)?;
        self.save_settings(cx);
        Some(sender)
    }

    /// Unblocked in `account`: the sender the block took off is on the list again.
    pub(super) fn restar(&mut self, account: &str, address: &str, cx: &mut Context<Self>) {
        let before = self.settings.starred_senders.len();
        self.settings.restar_unblocked(account, address);
        if self.settings.starred_senders.len() != before {
            self.save_settings(cx);
        }
    }

    /// The list may have been read before new mail got its sender's star: the rows already
    /// listed take it from `arrivals`.
    pub(super) fn star_listed(&mut self, arrivals: &[Mail]) {
        if !self.settings.starred_senders_on {
            return;
        }
        for new in arrivals.iter().filter(|m| m.starred) {
            let account = new.account.as_deref().unwrap_or_default();
            for i in 0..self.mails.len() {
                if self.mails[i].id == new.id && self.account_of(&self.mails[i]) == account {
                    self.mails[i].set_primary_starred(true);
                    self.mails[i].labels.clone_from(&new.labels);
                }
            }
        }
    }

    pub(super) fn restore_starred(
        &mut self,
        sender: Option<StarredSender>,
        cx: &mut Context<Self>,
    ) {
        if let Some(sender) = sender {
            self.settings.restore_starred_sender(sender);
            self.save_settings(cx);
        }
    }
}
