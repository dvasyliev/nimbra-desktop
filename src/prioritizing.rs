//! Priority: the inbox's first section, with the new mail of the senders picked for it and
//! the conversations marked by hand. The rules are in `priority_senders.rs`; here is what
//! the app keeps of them, and the actions.

use super::*;
use crate::priority_senders::{self as rules, Conversations, How, Kept, Senders};

/// What the app knows of Priority.
#[derive(Default)]
pub(super) struct Priority {
    pub(super) senders: Senders,
    /// By account id, each one's conversations.
    kept: HashMap<String, Conversations>,
    /// The accounts whose record is read, or being read: no mail goes in by itself before
    /// that, as it may have been taken out.
    read: HashSet<String>,
    reading: HashSet<String>,
    pub(super) sync: super::priority_labels::State,
}

impl Priority {
    /// `NIMBRA_SCREEN=priority`: two of the sample's senders, their mail let in by the rule.
    pub(super) fn load(screen: &str) -> Self {
        let senders = if screen == "priority" {
            let mut sample = Senders::default();
            // The sample's mail has no timestamps (0), so "since" is before them.
            sample.add("jonah@northwind.studio", -1);
            sample.add("ana@example.com", -1);
            sample
        } else {
            rules::load()
        };
        Priority {
            senders,
            ..Default::default()
        }
    }

    /// As after a restart: nothing of the conversations in memory.
    #[cfg(test)]
    pub(super) fn forget_read(&mut self) {
        self.kept.clear();
        self.read.clear();
    }

    pub(super) fn has_read(&self, account: &str) -> bool {
        self.read.contains(account)
    }

    pub(super) fn of(&self, account: &str, key: &str) -> Option<&Kept> {
        self.kept.get(account)?.get(key)
    }

    /// Whether a conversation of `account` is in Priority, or was labeled so.
    pub(super) fn any_held(&self, account: &str) -> bool {
        let kept = self.kept.get(account).into_iter().flatten();
        kept.into_iter()
            .any(|(_, kept)| kept.labeled || kept.holds(&self.senders))
    }

    /// The conversations of `account` in Priority, by their key.
    pub(super) fn held(&self, account: &str) -> HashSet<String> {
        let kept = self.kept.get(account).into_iter().flatten();
        kept.filter(|(_, kept)| kept.holds(&self.senders))
            .map(|(key, _)| key.clone())
            .collect()
    }
}

/// What Undo puts back after an action of Priority's.
pub(super) struct Before {
    /// The sender, and since when they were one, if they were.
    sender: Option<(String, Option<i64>)>,
    conversations: Vec<(ThreadKey, Option<Kept>)>,
}

impl Nimbra {
    /// Whether the open mailbox's conversations can be marked as priority: any but one of
    /// mail still to be sent. The section itself is in the inboxes, labels and folders.
    pub(super) fn marks_priority(&self) -> bool {
        !matches!(self.mailbox.base(), View::Drafts | View::Scheduled)
    }

    /// Whether a conversation is in Priority.
    pub(super) fn is_priority(&self, mail: &Mail) -> bool {
        self.priority
            .of(self.account_of(mail), message_window::key(mail))
            .is_some_and(|kept| kept.holds(&self.priority.senders))
    }

    pub(super) fn all_priority(&self, rows: &[usize]) -> bool {
        !rows.is_empty() && rows.iter().all(|&i| self.is_priority(&self.mails[i]))
    }

    /// The sender a conversation is prioritized by (who else wrote last), and whether they
    /// are a priority sender.
    pub(super) fn priority_sender_at(&self, row: usize) -> Option<(mail::Person, bool)> {
        let mail = self.mails.get(row)?;
        let own = self.own_addresses(self.account_of(mail));
        let from = rules::writer(&mail.row, &own)?.clone();
        let on = self.is_priority_sender(&from.address);
        Some((from, on))
    }

    pub(super) fn is_priority_sender(&self, address: &str) -> bool {
        self.priority.senders.since(address).is_some()
    }

    /// Prioritizes the sender of the conversation in `row`, or stops.
    pub(super) fn toggle_priority_sender(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some((from, on)) = self.priority_sender_at(row) {
            self.set_priority_sender(&from, Some(row), !on, cx);
        }
    }

    /// The conversations the keys and the palette act on: the picked, else the open one.
    fn priority_targets(&self) -> Vec<usize> {
        if self.picked.len() >= 2 {
            self.targets()
        } else {
            (self.visible().contains(&self.selected))
                .then_some(self.selected)
                .into_iter()
                .collect()
        }
    }

    /// Whether `toggle_priority` would take out of Priority.
    pub(super) fn marking_removes(&self) -> bool {
        self.all_priority(&self.priority_targets())
    }

    /// Marks these conversations as priority, or takes them all out when all are in it.
    pub(super) fn toggle_priority(&mut self, cx: &mut Context<Self>) {
        if !self.marks_priority() {
            return;
        }
        let rows = self.priority_targets();
        let on = !self.all_priority(&rows);
        self.mark_priority(&rows, on, cx);
    }

    /// Reads the listed accounts' records, and lets the new mail of priority senders in.
    /// Called each frame, so mail is in its section however it came to the list.
    pub(super) fn tend_priority(&mut self, cx: &mut Context<Self>) {
        if !self.marks_priority() || self.mails.is_empty() {
            return;
        }
        // A priority sender's mail in Trash or Spam does not go in by itself.
        let lets_in = !matches!(self.mailbox.base(), View::Trash | View::Spam);
        let mut waiting: Vec<String> = Vec::new();
        let mut came: Vec<(ThreadKey, Option<Kept>)> = Vec::new();
        for mail in &self.mails {
            let account = self.account_of(mail);
            if !self.priority.read.contains(account) {
                if !waiting.iter().any(|known| known == account) {
                    waiting.push(account.to_string());
                }
                continue;
            }
            let arrival = lets_in.then(|| rules::arrival(mail, &self.priority.senders));
            let Some(arrival) = arrival.flatten() else {
                continue;
            };
            let kept = self.priority.of(account, message_window::key(mail));
            let latest = mail.timestamp_ms;
            if let Some(kept) = rules::noted(kept, Some(arrival), latest, &self.priority.senders) {
                came.push((self.thread_key(mail), Some(kept)));
            }
        }
        for account in waiting {
            self.read_priority(account, cx);
        }
        self.keep_priority(came);
        self.sync_priority_rows(cx);
    }

    pub(super) fn read_priority(&mut self, account: String, cx: &mut Context<Self>) {
        let Some(store) = self.store_of(&account) else {
            // The sample has none, nor does a mailbox listed without one. Else it opens
            // with its mail, and is asked again then.
            let none_to_come = matches!(self.status, Status::Demo)
                || (account == self.account_id && matches!(self.status, Status::Ready));
            if none_to_come {
                self.priority.read.insert(account);
                cx.notify();
            }
            return;
        };
        if !self.priority.reading.insert(account.clone()) {
            return;
        }
        let reading = store.read_soon::<Conversations>(rules::RECORD);
        cx.spawn(async move |this, cx| {
            let read = reading.await.ok().flatten().unwrap_or_default();
            this.update(cx, |this, cx| {
                // Signed out meanwhile.
                if !this.priority.reading.remove(&account) {
                    return;
                }
                // What was done here while it was read is newer.
                let kept = this.priority.kept.entry(account.clone()).or_default();
                for (key, record) in read {
                    kept.entry(key).or_insert(record);
                }
                this.priority.read.insert(account.clone());
                this.groups_due = true;
                this.sync_priority_senders(account, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Keeps these conversations' records (none: forgotten), here and in their accounts'
    /// stores, with what is known of their labels. What they were.
    fn keep_priority(
        &mut self,
        mut records: Vec<(ThreadKey, Option<Kept>)>,
    ) -> Vec<(ThreadKey, Option<Kept>)> {
        for ((key, account), record) in &mut records {
            let kept = self.priority.of(account, key);
            *record = crate::priority_sync::carried(kept, record.take());
        }
        self.put_priority(records)
    }

    /// The accounts' records are of no label: none of them is on one now.
    pub(super) fn unlabel_priority(&mut self, account: &str) {
        fn unlabel(kept: &mut Conversations) {
            kept.values_mut().for_each(|kept| kept.labeled = false);
        }
        if let Some(kept) = self.priority.kept.get_mut(account) {
            unlabel(kept);
        }
        if let Some(store) = self.store_of(account) {
            drop(store.update_soon(rules::RECORD, unlabel));
        }
    }

    /// `keep_priority`, with the records as they are.
    pub(super) fn put_priority(
        &mut self,
        records: Vec<(ThreadKey, Option<Kept>)>,
    ) -> Vec<(ThreadKey, Option<Kept>)> {
        fn put(kept: &mut Conversations, key: String, record: Option<Kept>) -> Option<Kept> {
            match record {
                Some(record) => kept.insert(key, record),
                None => kept.remove(&key),
            }
        }
        // Those further down than the list has loaded are read with the groups' mail.
        self.groups_due |= !records.is_empty();
        let mut before = Vec::with_capacity(records.len());
        let mut by_account: HashMap<String, Vec<(String, Option<Kept>)>> = HashMap::new();
        for ((key, account), record) in records {
            let kept = self.priority.kept.entry(account.clone()).or_default();
            let was = put(kept, key.clone(), record.clone());
            before.push(((key.clone(), account.clone()), was));
            by_account.entry(account).or_default().push((key, record));
        }
        for (account, records) in by_account {
            if let Some(kept) = self.priority.kept.get_mut(&account) {
                rules::trim(kept);
            }
            if let Some(store) = self.store_of(&account) {
                // Handed to the store's writer, which says itself what it could not save.
                drop(
                    store.update_soon(rules::RECORD, move |kept: &mut Conversations| {
                        for (key, record) in records {
                            put(kept, key, record);
                        }
                        rules::trim(kept);
                    }),
                );
            }
        }
        before
    }

    pub(super) fn save_priority_senders(&mut self, cx: &mut Context<Self>) {
        self.groups_due = true;
        self.sync_every_priority(cx);
        rules::changed(&self.priority.senders);
        cx.background_executor()
            .spawn(async { rules::save() })
            .detach();
    }

    /// Makes `from` a priority sender, or no longer one. Their new mail goes to Priority
    /// from now on, and the conversation in `row`, where they were picked, at once.
    pub(super) fn set_priority_sender(
        &mut self,
        from: &mail::Person,
        row: Option<usize>,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        cx.notify();
        let address = from.address.trim().to_lowercase();
        let now = chrono::Utc::now().timestamp_millis();
        let was = self.priority.senders.since(&address);
        if on == was.is_some() {
            return;
        }
        if !on {
            self.priority.senders.remove(&address);
        } else if !self.priority.senders.add(&address, now) {
            self.notice = Some(t!("actions-priority-full"));
            return;
        }
        self.save_priority_senders(cx);
        let marked = |mail: &Mail| {
            let kept = self
                .priority
                .of(self.account_of(mail), message_window::key(mail));
            kept.is_some_and(|kept| kept.how == How::Marked)
        };
        let here = row
            .and_then(|row| self.mails.get(row))
            .filter(|mail| on && !marked(mail))
            .map(|mail| {
                let how = How::Came {
                    by: address.clone(),
                    since: now,
                };
                let at = mail.timestamp_ms;
                (
                    self.thread_key(mail),
                    Some(Kept {
                        how,
                        at,
                        labeled: false,
                    }),
                )
            });
        let conversations = self.keep_priority(here.into_iter().collect());
        let name = short(from.label(), 40);
        let said = if on {
            t!("actions-priority-added", name = name)
        } else {
            t!("actions-priority-stopped", name = name)
        };
        self.offer_priority_undo(
            said,
            Before {
                sender: Some((address, was)),
                conversations,
            },
            cx,
        );
    }

    /// Puts these conversations in Priority by hand, or takes them out. Their senders stay
    /// as they are.
    pub(super) fn mark_priority(&mut self, rows: &[usize], on: bool, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
        let how = if on { How::Marked } else { How::Out };
        let records: Vec<_> = rows
            .iter()
            .filter_map(|&i| self.mails.get(i))
            .filter(|mail| self.is_priority(mail) != on)
            .map(|mail| {
                let (how, at) = (how.clone(), mail.timestamp_ms);
                (
                    self.thread_key(mail),
                    Some(Kept {
                        how,
                        at,
                        labeled: false,
                    }),
                )
            })
            .collect();
        if records.is_empty() {
            return;
        }
        let conversations = self.keep_priority(records);
        let said = if on {
            t!("actions-priority-marked")
        } else {
            t!("actions-priority-taken-out")
        };
        self.offer_priority_undo(
            said,
            Before {
                sender: None,
                conversations,
            },
            cx,
        );
    }

    fn offer_priority_undo(&mut self, said: SharedString, before: Before, cx: &mut Context<Self>) {
        self.offer_undo(said, cx);
        self.undo_in_place = None;
        self.undo_nested = None;
        self.undo_priority = Some(before);
    }

    pub(super) fn undo_prioritizing(&mut self, before: Before, cx: &mut Context<Self>) {
        if let Some((address, since)) = before.sender {
            self.priority.senders.remove(&address);
            if let Some(since) = since {
                self.priority.senders.add(&address, since);
            }
            self.save_priority_senders(cx);
        }
        self.keep_priority(before.conversations);
        cx.notify();
    }

    /// The senders as Settings and a backup have them now.
    pub(super) fn replace_priority_senders(&mut self, senders: Senders, cx: &mut Context<Self>) {
        self.priority.senders = senders;
        self.undo_priority = None;
        self.save_priority_senders(cx);
        cx.notify();
    }

    /// An account signed out of or removed: its store is deleted with its mail.
    pub(super) fn forget_priority_of(&mut self, account: &str) {
        self.priority.kept.remove(account);
        self.priority.read.remove(account);
        self.priority.reading.remove(account);
        self.priority.sync.forget(account);
    }
}
