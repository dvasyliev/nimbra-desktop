//! Keeps Priority and Gmail's labels the same (the rules are in `priority_sync.rs`). One
//! account does one thing at a time: its senders' labels, or its conversations'.

use super::*;
use crate::priority_senders::{How, Kept};
use crate::priority_sync::{self as sync, BASE, SenderPlan, Step};
use std::collections::{BTreeMap, BTreeSet};

/// What was on the server last time, for each account.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Seen {
    /// The id of the `Priority` label.
    base: Option<String>,
    senders: BTreeSet<String>,
}

#[derive(Default)]
pub(super) struct State {
    seen: Option<BTreeMap<String, Seen>>,
    /// The accounts whose senders were synced since the app opened.
    synced: HashSet<String>,
    /// The accounts whose labels were listed since the last look at the rows.
    listed: HashSet<String>,
    busy: HashSet<String>,
    /// Asked for while busy.
    again: HashSet<String>,
    /// Conversations whose label could not be changed: tried again with the next labels.
    failed: HashSet<ThreadKey>,
}

impl State {
    pub(super) fn forget(&mut self, account: &str) {
        self.synced.remove(account);
        self.listed.remove(account);
        self.busy.remove(account);
        self.again.remove(account);
    }
}

fn path() -> Option<std::path::PathBuf> {
    crate::window_frame::kept()
        .then(|| crate::folders::data_file("priority_sync.json"))
        .flatten()
}

/// The sender whose label this is.
fn sender_of(name: &str) -> Option<String> {
    let (base, address) = name.split_once('/')?;
    let address = nimbra_core::remote_images::entry(address, false)?;
    (base.eq_ignore_ascii_case(BASE) && address.contains('@')).then_some(address)
}

/// Whether it is `Priority` or a sender's label.
pub(super) fn is_priority(name: &str) -> bool {
    name.eq_ignore_ascii_case(BASE) || sender_of(name).is_some()
}

fn base_of(labels: &[mail::Label]) -> Option<String> {
    let base = labels.iter().find(|l| l.name.eq_ignore_ascii_case(BASE));
    base.map(|l| l.id.clone())
}

struct Synced {
    /// No `Priority` label was on the server: one made now is on no conversation, even
    /// with the id the last one had (over IMAP it comes of the name).
    gone: bool,
    base: Option<String>,
    plan: SenderPlan,
    /// The senders that have a label now.
    server: BTreeSet<String>,
    made: Vec<mail::Label>,
    deleted: Vec<String>,
}

/// Whether the account is known to have no mail from `address`.
fn no_mail_from(client: &mail::Client, address: &str) -> anyhow::Result<bool> {
    let count = client.search_count(&format!("from:{address}"))?;
    Ok(count.is_some_and(|count| count.results == 0))
}

/// Labels only the senders with mail in the account, and takes away the others' labels;
/// `Priority` goes with the last of them unless `held` says a conversation is in it.
fn sync_labels(
    client: &mail::Client,
    here: &BTreeSet<String>,
    seen: &BTreeSet<String>,
    held: bool,
) -> anyhow::Result<Synced> {
    let labels = client.fresh_labels()?;
    let mut base = base_of(&labels);
    let gone = base.is_none();
    let subs: BTreeMap<String, String> = labels
        .iter()
        .filter_map(|l| Some((sender_of(&l.name)?, l.id.clone())))
        .collect();
    let mut server: BTreeSet<String> = subs.keys().cloned().collect();
    let mut absent = BTreeSet::new();
    for address in here.union(&server) {
        if no_mail_from(client, address)? {
            absent.insert(address.clone());
        }
    }
    let (mut made, mut deleted) = (Vec::new(), Vec::new());
    let mut delete = |id: &String| match client.delete_label(id) {
        Err(error) if !mail::is_gone(&error) => Err(error),
        _ => {
            deleted.push(id.clone());
            Ok(())
        }
    };
    let mut dropped = false;
    for address in &absent {
        if server.remove(address) {
            delete(&subs[address])?;
            dropped = true;
        }
    }
    let present = |all: &BTreeSet<String>| all.difference(&absent).cloned().collect();
    let plan = sync::senders_plan(
        &present(here),
        base.is_some().then_some(&server),
        &present(seen),
    );
    if base.is_none() && !plan.create.is_empty() {
        let label = client.create_label(BASE)?;
        base = Some(label.id.clone());
        made.push(label);
    }
    for address in &plan.create {
        // Kept by Gmail when `Priority` alone was deleted.
        if !subs.contains_key(address) {
            made.push(client.create_label(&format!("{BASE}/{address}"))?);
        }
        server.insert(address.clone());
    }
    for address in &plan.delete {
        if let Some(id) = subs.get(address) {
            delete(id)?;
        }
        server.remove(address);
    }
    // A user's own label inside `Priority` keeps it too.
    let inside = format!("{}/", BASE.to_lowercase());
    let others = (labels.iter())
        .any(|l| l.name.to_lowercase().starts_with(&inside) && sender_of(&l.name).is_none());
    if let Some(id) = base.clone()
        && dropped
        && !held
        && !others
        && server.is_empty()
        && client
            .counts(std::slice::from_ref(&id))
            .get(&id)
            .map(|c| c.1)
            == Some(0)
    {
        delete(&id)?;
        base = None;
    }
    if base.is_none() {
        server.clear();
    }
    Ok(Synced {
        gone,
        base,
        plan,
        server,
        made,
        deleted,
    })
}

/// A conversation whose label is to be put on, or taken off.
struct Push {
    key: ThreadKey,
    id: String,
    add: bool,
    latest: i64,
}

impl Nimbra {
    pub(super) fn syncs_priority(&self, account: &str) -> bool {
        self.kind_of(account) == Some(AccountKind::Gmail) || self.gmail_imap(account)
    }

    fn seen_priority(&mut self) -> &mut BTreeMap<String, Seen> {
        self.priority.sync.seen.get_or_insert_with(|| {
            let read = path().and_then(|path| std::fs::read(path).ok());
            read.and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default()
        })
    }

    fn save_seen_priority(&self) {
        let Some((path, seen)) = path().zip(self.priority.sync.seen.as_ref()) else {
            return;
        };
        if let Ok(bytes) = serde_json::to_vec(seen)
            && let Err(error) = crate::folders::write_whole(&path, &bytes)
        {
            eprintln!("nimbra: could not save the Priority sync record: {error}");
        }
    }

    pub(super) fn sync_all_priority(&mut self, cx: &mut Context<Self>) {
        self.priority.sync.failed.clear();
        self.sync_every_priority(cx);
    }

    pub(super) fn sync_every_priority(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .settings
            .accounts
            .iter()
            .map(|a| a.id.clone())
            .collect();
        for id in ids {
            self.sync_priority_senders(id, cx);
        }
    }

    /// Merges the priority senders with `account`'s labels.
    pub(super) fn sync_priority_senders(&mut self, account: String, cx: &mut Context<Self>) {
        if !self.syncs_priority(&account) {
            return;
        }
        let Some(client) = self.client_for(Some(&account)) else {
            return;
        };
        // The records say what is labeled: read first, and synced then.
        if !self.priority.has_read(&account) {
            self.read_priority(account, cx);
            return;
        }
        if !self.priority.sync.busy.insert(account.clone()) {
            self.priority.sync.again.insert(account);
            return;
        }
        let here: BTreeSet<String> = self.priority.senders.addresses().map(Into::into).collect();
        let seen = self.seen_priority().get(&account).cloned();
        let seen = seen.unwrap_or_default().senders;
        let held = self.priority.any_held(&account);
        let working = self.writes.begin();
        cx.spawn(async move |this, cx| {
            let synced = cx
                .background_executor()
                .spawn(async move {
                    let _working = working;
                    sync_labels(&*client, &here, &seen, held)
                })
                .await;
            this.update(cx, |this, cx| {
                // Signed out meanwhile.
                if !this.priority.sync.busy.remove(&account) {
                    return;
                }
                match synced {
                    Ok(synced) => this.apply_priority_senders(&account, synced, cx),
                    Err(error) => eprintln!("nimbra: could not sync Priority's labels: {error:#}"),
                }
                if this.priority.sync.again.remove(&account) {
                    this.sync_priority_senders(account, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn apply_priority_senders(&mut self, account: &str, synced: Synced, cx: &mut Context<Self>) {
        let Synced {
            gone,
            base,
            plan,
            mut server,
            made,
            deleted,
        } = synced;
        self.priority.sync.synced.insert(account.to_string());
        self.priority.sync.listed.insert(account.to_string());
        if gone {
            self.forget_priority_base(account);
        }
        self.learn_priority_base(account, base);
        let now = chrono::Utc::now().timestamp_millis();
        let mut changed = false;
        for address in &plan.add_here {
            if self.priority.senders.add(address, now) {
                changed = true;
            } else if self.priority.senders.since(address).is_none() {
                // No room here: not seen, so its label is left alone.
                server.remove(address);
            }
        }
        for address in &plan.remove_here {
            self.priority.senders.remove(address);
            changed = true;
        }
        let seen = self.seen_priority().entry(account.to_string()).or_default();
        seen.senders = server;
        self.save_seen_priority();
        self.learn_priority_labels(account, made, deleted, cx);
        if changed {
            self.save_priority_senders(cx);
        }
    }

    /// The `Priority` label was deleted: the listed conversations are off it too.
    fn forget_priority_base(&mut self, account: &str) {
        let last = self.seen_priority().get(account);
        if let Some(last) = last.and_then(|seen| seen.base.clone()) {
            for mail in &mut self.mails {
                if mail.account.as_deref().is_none_or(|a| a == account) {
                    mail.labels.retain(|l| *l != last);
                }
            }
        }
        self.learn_priority_base(account, None);
    }

    /// A `Priority` label other than last time's is on none of the conversations, so no
    /// record of one is a removal: they are labeled again.
    fn learn_priority_base(&mut self, account: &str, base: Option<String>) {
        let seen = self.seen_priority().entry(account.to_string()).or_default();
        if seen.base != base {
            seen.base = base;
            self.save_seen_priority();
            self.unlabel_priority(account);
        }
    }

    fn learn_priority_labels(
        &mut self,
        account: &str,
        made: Vec<mail::Label>,
        deleted: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        if made.is_empty() && deleted.is_empty() {
            return;
        }
        if account == self.account_id {
            self.change_labels(
                |labels| {
                    labels.retain(|l| !deleted.contains(&l.id));
                    for label in made {
                        if !labels.iter().any(|l| l.id == label.id) {
                            labels.push(label);
                        }
                    }
                    nimbra_core::listing::sort_labels(labels);
                },
                cx,
            );
            self.persist(cx);
        } else {
            for label in made {
                self.learn_label(account, label);
            }
            if let Some(labels) = self.account_labels.get_mut(account) {
                labels.retain(|l| !deleted.contains(&l.id));
            }
            self.change_kept_labels(account, move |labels| {
                labels.retain(|l| !deleted.contains(&l.id));
            });
        }
        self.merge_every_labels();
    }

    /// Takes the listed conversations' labels into their records, and the records that
    /// changed here to their labels.
    pub(super) fn sync_priority_rows(&mut self, cx: &mut Context<Self>) {
        let mut adopted: Vec<(ThreadKey, Option<Kept>)> = Vec::new();
        let mut pushes: HashMap<String, Vec<Push>> = HashMap::new();
        let listed = std::mem::take(&mut self.priority.sync.listed);
        // A label off a conversation may be `Priority` itself deleted, which removes
        // nothing: the labels are listed first.
        let mut unsure: HashSet<String> = HashSet::new();
        for mail in &self.mails {
            let account = self.account_of(mail);
            let sync = &self.priority.sync;
            if !sync.synced.contains(account) || sync.busy.contains(account) {
                continue;
            }
            let Some(id) =
                (mail.id.as_deref()).filter(|id| !composer::made_up(id) && !scheduled_row(id))
            else {
                continue;
            };
            let base = (sync.seen.as_ref())
                .and_then(|seen| seen.get(account))
                .and_then(|seen| seen.base.as_ref());
            let has_label = base.is_some_and(|base| mail.labels.contains(base));
            let kept = self.priority.of(account, message_window::key(mail));
            let latest = mail.timestamp_ms;
            let came_off = !has_label && kept.is_some_and(|kept| kept.labeled);
            if came_off && !listed.contains(account) {
                unsure.insert(account.to_string());
                continue;
            }
            match sync::conversation_step(kept, has_label, latest, &self.priority.senders) {
                Step::Nothing => {}
                Step::Adopt(record) => adopted.push((self.thread_key(mail), Some(record))),
                Step::Push { add } => {
                    let key = self.thread_key(mail);
                    if !sync.failed.contains(&key) {
                        pushes.entry(account.to_string()).or_default().push(Push {
                            key,
                            id: id.to_string(),
                            add,
                            latest,
                        });
                    }
                }
            }
        }
        if !adopted.is_empty() {
            self.put_priority(adopted);
            cx.notify();
        }
        for (account, pushes) in pushes {
            if !unsure.contains(&account) {
                self.push_priority(account, pushes, cx);
            }
        }
        for account in unsure {
            // Its rows wait for a sync that works.
            self.priority.sync.synced.remove(&account);
            self.sync_priority_senders(account, cx);
        }
    }

    fn push_priority(&mut self, account: String, pushes: Vec<Push>, cx: &mut Context<Self>) {
        let Some(client) = self.client_for(Some(&account)) else {
            return;
        };
        let base = self
            .seen_priority()
            .get(&account)
            .and_then(|s| s.base.clone());
        self.priority.sync.busy.insert(account.clone());
        let working = self.writes.begin();
        cx.spawn(async move |this, cx| {
            let (base, made, done) = cx
                .background_executor()
                .spawn(async move {
                    let _working = working;
                    let mut base = base;
                    let mut made = Vec::new();
                    if base.is_none() && pushes.iter().any(|push| push.add) {
                        match client.create_label(BASE) {
                            Ok(label) => {
                                base = Some(label.id.clone());
                                made.push(label);
                            }
                            Err(error) => {
                                eprintln!("nimbra: could not make the Priority label: {error:#}");
                            }
                        }
                    }
                    let done: Vec<(Push, bool)> = pushes
                        .into_iter()
                        .map(|push| {
                            let ok = base.as_deref().is_some_and(|base| {
                                let (add, remove): (&[&str], &[&str]) = if push.add {
                                    (&[base], &[])
                                } else {
                                    (&[], &[base])
                                };
                                client.relabel(&push.id, add, remove).is_ok()
                            });
                            (push, ok)
                        })
                        .collect();
                    (base, made, done)
                })
                .await;
            this.update(cx, |this, cx| {
                if !this.priority.sync.busy.remove(&account) {
                    return;
                }
                this.learn_priority_base(&account, base.clone());
                this.learn_priority_labels(&account, made, Vec::new(), cx);
                let mut records = Vec::new();
                for (push, ok) in done {
                    if !ok {
                        this.priority.sync.failed.insert(push.key);
                        continue;
                    }
                    let Some(base) = base.as_ref() else {
                        continue;
                    };
                    let listed = this.mails.iter_mut().find(|mail| {
                        mail.id.as_deref() == Some(push.id.as_str())
                            && mail.account.as_deref().is_none_or(|a| a == account)
                    });
                    if let Some(mail) = listed {
                        mail.labels.retain(|l| l != base);
                        if push.add {
                            mail.labels.push(base.clone());
                        }
                    }
                    let kept = this.priority.of(&account, &push.key.0).cloned();
                    let record = kept.or_else(|| {
                        push.add.then_some(Kept {
                            how: How::Out,
                            at: push.latest,
                            labeled: false,
                        })
                    });
                    if let Some(record) = record {
                        let labeled = push.add;
                        records.push((push.key, Some(Kept { labeled, ..record })));
                    }
                }
                this.put_priority(records);
                this.persist(cx);
                if this.priority.sync.again.remove(&account) {
                    this.sync_priority_senders(account, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
