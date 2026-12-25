//! The inbox's rows once senders are grouped (`sender_groups`): which conversations share a
//! row, which keep one of their own, and where the keys go among them. `visible` goes on
//! being every conversation the mailbox lists.

use super::list::Slot;
use super::*;
use nimbra_core::mailstore::MailStore;
use std::collections::HashSet;

/// A grouped sender's conversations in the list, two or more, in its order (newest first).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SenderGroup {
    /// The address or domain they are grouped under (`Nimbra::grouped`).
    pub entry: String,
    pub rows: Vec<usize>,
}

/// What the groups' kept mail was read for: the account session and the entries.
pub(super) type ReadFor = (u64, Vec<String>);

/// How many conversations of a mailbox are looked through for its groups, and at a time.
const LOOK_THROUGH: usize = 20_000;
const LOOK_PAGE: usize = 500;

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
    /// conversation keeps its plain row; one in Priority stands there, and with Starred first
    /// a starred one in Starred, out of its group.
    ///
    /// None while one is open: the list is its conversations, each with its row.
    pub(super) fn sender_groups_in(&self, visible: &[usize]) -> Vec<SenderGroup> {
        if self.open_entry().is_some() {
            return Vec::new();
        }
        self.groups_among(visible)
    }

    /// `sender_groups_in`, whether or not a group is open.
    fn groups_among(&self, rows: &[usize]) -> Vec<SenderGroup> {
        let mut groups: Vec<SenderGroup> = Vec::new();
        let mut at: HashMap<&str, usize> = HashMap::new();
        for (i, entry) in self.entries_among(rows) {
            let at = *at.entry(entry).or_insert_with(|| {
                groups.push(SenderGroup {
                    entry: entry.to_string(),
                    rows: Vec::new(),
                });
                groups.len() - 1
            });
            groups[at].rows.push(i);
        }
        groups.retain(|g| g.rows.len() >= 2);
        groups
    }

    /// Those of `rows` grouped under `entry` (or all in Priority), in their order.
    pub(super) fn rows_of(&self, entry: &str, rows: &[usize]) -> Vec<usize> {
        if entry == list::PRIORITY_ENTRY {
            let priority = rows.iter().copied();
            return priority
                .filter(|&i| self.is_priority(&self.mails[i]))
                .collect();
        }
        let of_entry = self.entries_among(rows).into_iter();
        of_entry
            .filter(|(_, e)| *e == entry)
            .map(|(i, _)| i)
            .collect()
    }

    /// Those of `rows` whose sender is grouped, each with its entry.
    fn entries_among(&self, rows: &[usize]) -> Vec<(usize, &str)> {
        let mut found = Vec::new();
        if self.grouped.is_empty() || !groups_senders(self.mailbox) {
            return found;
        }
        let mut own: HashMap<&str, Vec<String>> = HashMap::new();
        let grouped = set_of(&self.grouped);
        for &i in rows {
            let mail = &self.mails[i];
            // Only an inbox and a label have sections to stand in.
            if has_sections(self.mailbox) && self.section_at(i) != list::Section::Rest {
                continue;
            }
            let account = self.account_of(mail);
            let own = own
                .entry(account)
                .or_insert_with(|| self.own_addresses(account));
            if let Some(entry) = entry_of(&grouped, &mail.row, own) {
                found.push((i, entry));
            }
        }
        found
    }

    /// The conversations with a row of their own: `shown_rows` without those in a group. Only
    /// these are selected by themselves, picked, or read ahead.
    pub(super) fn own_rows(&self) -> Vec<usize> {
        let visible = self.shown_rows();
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
        let visible = self.shown_rows();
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

    /// The conversation the reader shows has no row here to go on from: a group was opened
    /// beside it, or it is further down than the list is loaded. The keys start at the top.
    pub(super) fn off_the_list(&self) -> bool {
        self.open_entry().is_some() || self.mails.get(self.selected).is_some_and(|m| m.beyond)
    }

    /// The next stop below the keys with unread mail, in the list's order: a conversation,
    /// or a group with any. None at the end of the list: it does not wrap.
    pub(super) fn next_unread_in(&self, stops: &Stops) -> Option<Slot> {
        let from = match self.cursor_in(stops) {
            Some(at) => at + 1,
            None if self.off_the_list() => 0,
            None => return None,
        };
        stops.slots[from..]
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
        let visible = self.shown_rows();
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
        let visible = self.shown_rows();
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
    pub(super) fn tend_groups(&mut self, cx: &mut Context<Self>) {
        self.read_group_mail(cx);
        self.leave_gone_group();
        if self.grouped.is_empty() && self.group_cursor.is_none() {
            return;
        }
        let groups = self.sender_groups_in(&self.shown_rows());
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

    /// Adds to a listing the groups' and Priority's conversations it has not come to yet,
    /// each at its date (`Mail::beyond`), so that a group and Priority are whole however
    /// little of the mailbox is loaded.
    pub(super) fn add_whole_groups(&self, list: &mut Vec<Mail>) {
        for mail in list.iter_mut() {
            mail.beyond = false;
        }
        let read = self.group_mail_for.as_ref() == Some(&(self.account_gen, self.grouped.clone()));
        let kept = self.group_mail.get(&self.mailbox).filter(|_| read);
        let mut late = kept.cloned().unwrap_or_default();
        // One open in the reader that has left its group stays open.
        if let Some(open) = self.mails.get(self.selected).filter(|m| m.beyond)
            && self.done.get(self.selected) == Some(&false)
            && !self.reader_waits()
            && (!read || self.entries_among(&[self.selected]).is_empty())
        {
            late.push(open.clone());
        }
        // Where copies of one email are combined, a copy a row already stands for gets no row.
        let mut copies: HashSet<(String, String)> = list
            .iter()
            .flat_map(|mail| mail.all_copy_keys(&self.account_id))
            .collect();
        let combined = self.should_dedup(self.mailbox);
        let mut emails: HashSet<crate::dedup::EmailKey> = list
            .iter()
            .filter(|_| combined)
            .filter_map(|mail| crate::dedup::EmailKey::of_row(mail))
            .collect();
        late.retain(|mail| {
            let email = combined
                .then(|| crate::dedup::EmailKey::of_row(mail))
                .flatten();
            copies.insert(self.thread_key(mail)) && email.is_none_or(|e| emails.insert(e))
        });
        let key = |mail: &Mail| self.thread_key(mail);
        crate::listing::insert_by_date(list, late, key, |mail| mail.timestamp_ms);
    }

    /// `add_whole_groups` for a list just put on screen.
    pub(super) fn list_whole_groups(&mut self) {
        let mut mails = std::mem::take(&mut self.mails);
        self.add_whole_groups(&mut mails);
        self.mails = mails;
    }

    /// A row there for its group alone whose group has no row yet: none of it is loaded, and
    /// a row there would leave out all the mail between. One in Priority has its place.
    pub(super) fn is_beyond_the_list(&self, i: usize) -> bool {
        if !self.mails[i].beyond {
            return false;
        }
        let query = self.demo_query();
        let mut rows: Vec<usize> = (0..self.mails.len())
            .filter(|&i| self.shows(i, &query))
            .collect();
        self.drop_unshown_beyond(&mut rows, true);
        !rows.contains(&i)
    }

    /// Leaves out of `rows` those `is_beyond_the_list` says are. `open`: the open group's
    /// stay, and so does the conversation in the reader.
    pub(super) fn drop_unshown_beyond(&self, rows: &mut Vec<usize>, open: bool) {
        if !rows.iter().any(|&i| self.mails[i].beyond) {
            return;
        }
        let mut shown: HashSet<usize> = self
            .groups_among(rows)
            .into_iter()
            .filter(|g| g.rows.iter().any(|&i| !self.mails[i].beyond))
            .flat_map(|g| g.rows)
            .collect();
        if has_sections(self.mailbox) {
            shown.extend(rows.iter().filter(|&&i| self.is_priority(&self.mails[i])));
        }
        if open {
            if let Some(entry) = self.open_entry() {
                shown.extend(self.rows_of(entry, rows));
            }
            if !self.reader_waits() {
                shown.insert(self.selected);
            }
        }
        rows.retain(|i| !self.mails[*i].beyond || shown.contains(i));
    }

    /// Reads the groups' and Priority's conversations from the mail kept on this Mac, when it
    /// may have changed since: never the network. What is not kept, or not downloaded yet, is
    /// not in.
    fn read_group_mail(&mut self, cx: &mut Context<Self>) {
        let read_for = (self.account_gen, self.grouped.clone());
        if self.group_mail_for.as_ref() != Some(&read_for) {
            self.group_mail_for = Some(read_for.clone());
            self.group_mail.clear();
            self.groups_due = true;
        }
        let view = self.mailbox;
        if self.reading_groups
            || !groups_senders(view)
            || self.status != Status::Ready
            || !(self.groups_due || !self.group_mail.contains_key(&view))
        {
            return;
        }
        self.groups_due = false;
        let accounts: Vec<KeptMailbox> = if view.is_every() {
            let every = self.every_accounts(view).into_iter();
            every
                .filter_map(|(id, _, label)| self.kept_mailbox(id, label, true))
                .collect()
        } else {
            self.kept_label(view)
                .and_then(|label| self.kept_mailbox(self.account_id.clone(), label, false))
                .into_iter()
                .collect()
        };
        let none_in_priority = accounts.iter().all(|kept| kept.priority.is_empty());
        if accounts.is_empty() || (self.grouped.is_empty() && none_in_priority) {
            self.group_mail.insert(view, Vec::new());
            return;
        }
        self.reading_groups = true;
        let messages = self.messages_in(view);
        let grouped = self.grouped.clone();
        let known = self.group_mail.get(&view).cloned().unwrap_or_default();
        cx.spawn(async move |this, cx| {
            let read = cx.background_executor().spawn(async move {
                let accounts = accounts.iter();
                let mut mails: Vec<Mail> = accounts
                    .flat_map(|kept| kept.grouped(view.base(), messages, &grouped, &known))
                    .collect();
                mails.sort_by_key(|mail| std::cmp::Reverse(mail.timestamp_ms));
                mails
            });
            let mails = read.await;
            this.update(cx, |this, cx| {
                this.reading_groups = false;
                cx.notify(); // drawing it reads again what changed meanwhile
                if (this.account_gen, &this.grouped) != (read_for.0, &read_for.1) {
                    return;
                }
                let before = this.group_mail.get(&view).map(Vec::as_slice);
                let same = as_listed(before.unwrap_or_default()).eq(as_listed(&mails));
                this.group_mail.insert(view, mails);
                if !same && this.mailbox == view && this.status == Status::Ready {
                    let due = this.groups_due;
                    this.install(this.listed(), cx);
                    this.groups_due = due;
                }
            })
            .ok();
        })
        .detach();
    }

    /// Where an account keeps the open mailbox. `None` until its database is open.
    fn kept_mailbox(
        &self,
        account: String,
        label: Option<String>,
        mixed: bool,
    ) -> Option<KeptMailbox> {
        Some(KeptMailbox {
            db: self.db_of(&account)?,
            store: self.store_of(&account),
            own: self.own_addresses(&account),
            priority: self.priority.held(&account),
            account: mixed.then_some(account),
            label,
        })
    }
}

/// How many senders "Frequent senders" offers.
const TOP_SENDERS: usize = 50;

impl Nimbra {
    /// The senders with the most conversations in the inbox's kept mail who are not grouped
    /// yet, with how many each has: two or more, as one alone makes no group.
    pub(super) fn count_senders(&self, cx: &App) -> gpui::Task<Vec<(String, usize)>> {
        let view = if inbox_like(self.mailbox) {
            self.mailbox.base()
        } else {
            View::Inbox
        };
        let accounts: Vec<KeptMailbox> = self
            .settings
            .space_accounts()
            .filter_map(|a| self.kept_mailbox(a.id.clone(), None, false))
            .collect();
        let messages = self.messages_in(view);
        let grouped = self.grouped.clone();
        // The sample mail is kept nowhere: what is listed is all of it.
        let sample: Vec<crate::data::Row> = if self.is_demo() {
            let listed = self.mails.iter().map(|m| {
                let row: &crate::data::Row = m;
                row.clone()
            });
            listed.collect()
        } else {
            Vec::new()
        };
        let own = self.own_addresses(&self.account_id);
        cx.background_executor().spawn(async move {
            let grouped = set_of(&grouped);
            let mut counts: HashMap<String, usize> = HashMap::new();
            let mut count = |rows: &[crate::data::Row], own: &[String]| {
                for row in rows {
                    let Some(address) = finder::related_person(row, own) else {
                        continue;
                    };
                    if crate::sender_groups::group_in(&grouped, address).is_none() {
                        *counts.entry(address.to_lowercase()).or_default() += 1;
                    }
                }
            };
            count(&sample, &own);
            for kept in &accounts {
                kept.look_through(view, messages, |mut rows| {
                    super::mailbox::screened(kept.store.as_deref(), view, &mut rows);
                    count(&rows, &kept.own);
                });
            }
            let mut top: Vec<(String, usize)> = counts.into_iter().filter(|c| c.1 >= 2).collect();
            top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            top.truncate(TOP_SENDERS);
            top
        })
    }
}

/// The mailboxes with Priority and Starred sections: an inbox, and a label or folder.
pub(super) fn has_sections(view: View) -> bool {
    inbox_like(view) || matches!(view.base(), View::Label(_))
}

/// The mailboxes whose senders are grouped: those with sections, All Mail, Done, Trash and
/// Spam.
fn groups_senders(view: View) -> bool {
    let rest = [View::AllMail, View::Done, View::Trash, View::Spam];
    has_sections(view) || rest.contains(&view.base())
}

fn set_of(entries: &[String]) -> HashSet<&str> {
    entries.iter().map(String::as_str).collect()
}

/// A mailbox as one account keeps it on this Mac.
struct KeptMailbox {
    db: Arc<MailStore>,
    store: Option<Arc<crate::store::Store>>,
    own: Vec<String>,
    /// Its conversations in Priority, by their row's id.
    priority: HashSet<String>,
    /// Said on its rows where the list mixes accounts.
    account: Option<String>,
    label: Option<String>,
}

impl KeptMailbox {
    /// Whether a row is listed however far down it is: in a group, or in Priority.
    fn wants(&self, grouped: &HashSet<&str>, row: &crate::data::Row) -> bool {
        (row.id.as_ref()).is_some_and(|id| self.priority.contains(id))
            || entry_of(grouped, row, &self.own).is_some()
    }

    /// Its conversations that fall in a group or in Priority, down to where it is kept. While
    /// the mailbox is checked against the server again, the store lists it only as far as the check is:
    /// those of `known` further down stay, as long as they are still in it, so a group's
    /// number does not drop and climb again. Blocking (disk).
    fn grouped(&self, view: View, messages: bool, grouped: &[String], known: &[Mail]) -> Vec<Mail> {
        let grouped = set_of(grouped);
        let mut found = Vec::new();
        let unlisted = self.look_through(view, messages, |mut rows| {
            rows.retain(|row| self.wants(&grouped, row));
            super::mailbox::screened(self.store.as_deref(), view, &mut rows);
            found.extend(rows.into_iter().map(|row| {
                let mut mail = kept::kept_mail(row, self.account.as_deref());
                mail.beyond = true;
                mail
            }));
        });
        if unlisted {
            found.extend(self.still_there(view, &grouped, known, &found));
        }
        found
    }

    /// Gives `take` the mailbox's kept rows, a page at a time, newest first. Whether the
    /// store lists them only part of the way. Blocking (disk).
    fn look_through(
        &self,
        view: View,
        messages: bool,
        mut take: impl FnMut(Vec<crate::data::Row>),
    ) -> bool {
        let mut cursor: Option<String> = None;
        for _ in 0..LOOK_THROUGH / LOOK_PAGE {
            let label = self.label.as_deref();
            let page = self
                .db
                .page_of(view, label, cursor.as_deref(), LOOK_PAGE, messages);
            // One that cannot be read leaves the group with what is loaded.
            let Ok(page) = page else { break };
            cursor = page.cursor;
            take(page.rows);
            if page.at_edge || cursor.is_none() {
                return !page.end;
            }
        }
        false
    }

    /// Those of `known` not `found` that the store still has in the mailbox, as it has them.
    fn still_there(
        &self,
        view: View,
        grouped: &HashSet<&str>,
        known: &[Mail],
        found: &[Mail],
    ) -> Vec<Mail> {
        let listed: HashSet<&str> = found.iter().filter_map(|m| m.id.as_deref()).collect();
        let mut rows: Vec<crate::data::Row> = known
            .iter()
            .filter(|mail| mail.account == self.account)
            .filter_map(|mail| mail.id.as_deref())
            .filter(|id| !listed.contains(id))
            .filter_map(|id| self.db.thread(id).ok().flatten())
            .filter(|row| view.holds(&row.labels, self.label.as_deref()) == Some(true))
            .filter(|row| self.wants(grouped, row))
            .collect();
        super::mailbox::screened(self.store.as_deref(), view, &mut rows);
        let rows = rows.into_iter().map(|row| {
            let mut mail = kept::kept_mail(row, self.account.as_deref());
            mail.beyond = true;
            mail
        });
        rows.collect()
    }
}

/// What tells one reading of the groups' mail from another: which threads, and what their
/// rows show.
fn as_listed(
    mails: &[Mail],
) -> impl Iterator<
    Item = (
        &Option<String>,
        &Option<String>,
        i64,
        &str,
        &[String],
        bool,
        bool,
    ),
> {
    mails.iter().map(|m| {
        let row: &crate::data::Row = m;
        let (at, labels) = (row.timestamp_ms, row.labels.as_slice());
        (
            &row.id,
            &row.account,
            at,
            &*row.snippet,
            labels,
            row.unread,
            row.starred,
        )
    })
}

/// The entry a conversation is grouped under: whom it is with, `own` being the account's
/// addresses.
fn entry_of<'a>(
    grouped: &HashSet<&'a str>,
    row: &crate::data::Row,
    own: &[String],
) -> Option<&'a str> {
    let address = finder::related_person(row, own)?;
    crate::sender_groups::group_in(grouped, address)
}

/// The `visible` rows with each group's drawn as one, where its newest conversation is.
pub(super) fn stops_of(visible: &[usize], groups: &[SenderGroup]) -> Vec<Slot> {
    let grouped: HashSet<usize> = groups.iter().flat_map(|g| g.rows.iter().copied()).collect();
    let newest: HashSet<usize> = groups.iter().map(|g| g.rows[0]).collect();
    visible
        .iter()
        .filter_map(|&i| {
            if newest.contains(&i) {
                Some(Slot::Group(i))
            } else {
                (!grouped.contains(&i)).then_some(Slot::Row(i))
            }
        })
        .collect()
}
