//! A setting declares its searchable text at the row, even on an unopened page.
//! The declaration is static. Rendering the row never adds a second entry.

use std::sync::LazyLock;

use super::{Nimbra, Tab, keys_stop};
use crate::app::labels::search_fold;
use crate::i18n::{self, Language};
use gpui::{ElementId, SharedString};

/// One searchable setting: where it is, what it is called, and the control search goes to.
pub(super) struct SettingMeta {
    /// The control's focus stop, unless `target_id` names another.
    pub(super) id: &'static str,
    pub(super) tab: Tab,
    /// The title's and the explanation's message keys, searched in the language shown and
    /// in English.
    pub(super) label: &'static str,
    pub(super) detail: Option<&'static str>,
    /// English synonyms, matched in every language (English is always searched too).
    pub(super) keywords: &'static [&'static str],
    pub(super) target_id: Option<fn(&Nimbra) -> ElementId>,
    pub(super) available: Option<fn(&Nimbra) -> bool>,
}

impl SettingMeta {
    pub(super) fn target(&self, n: &Nimbra) -> ElementId {
        self.target_id
            .map_or_else(|| self.id.into(), |target| target(n))
    }

    pub(super) fn is_available(&self, n: &Nimbra) -> bool {
        // An account form owns its page until it is completed or dismissed.
        if self.tab == Tab::Accounts
            && n.account_sheet
                .as_ref()
                .is_some_and(|sheet| sheet.in_settings)
        {
            return false;
        }
        self.available.is_none_or(|check| check(n))
    }

    // The language can change while Settings is open.
    pub(super) fn label(&self) -> SharedString {
        i18n::lookup(self.label, None)
    }

    pub(super) fn detail(&self) -> SharedString {
        self.detail
            .map(|key| i18n::lookup(key, None))
            .unwrap_or_default()
    }
}

inventory::collect!(&'static SettingMeta);

/// Shortcuts already have a table. Keep the generated IDs and translation
/// keys for the life of the app, and resolve the language just like other rows.
static SHORTCUT_KEYS: LazyLock<Vec<(SharedString, String)>> = LazyLock::new(|| {
    crate::shortcuts::TABLE
        .iter()
        .map(|action| (keys_stop(action.id), action.name_key()))
        .collect()
});
static SHORTCUTS: LazyLock<Vec<SettingMeta>> = LazyLock::new(|| {
    SHORTCUT_KEYS
        .iter()
        .map(|(id, label)| SettingMeta {
            id,
            tab: Tab::Shortcuts,
            label,
            detail: None,
            keywords: &["keyboard", "keybinding"],
            target_id: None,
            available: None,
        })
        .collect()
});

pub(super) fn all() -> impl Iterator<Item = &'static SettingMeta> {
    inventory::iter::<&'static SettingMeta>
        .into_iter()
        .copied()
        .chain(SHORTCUTS.iter())
}

/// The row and search share one definition: `setting!(Section, "control-id",
/// "title-key", "detail-key", keywords = ["english", "synonyms"], target_id = …,
/// available = …)`, everything after the title optional. The title and the explanation
/// are found in the language shown and in English; the keywords are English synonyms,
/// matched in every language, so no translation needs keywords of its own. `target_id`
/// can point to a parent control that stays visible. `available` excludes unsupported
/// settings.
macro_rules! setting {
    (@optional) => { None };
    (@optional $value:expr) => { Some($value) };
    ($tab:ident, $id:literal, $label:literal $(, $detail:literal)?
        $(, keywords = [$($keyword:literal),*])?
        $(, target_id = $target:expr)?
        $(, available = $available:expr)? $(,)?
    ) => {{
        static SETTING: SettingMeta = SettingMeta {
            tab: Tab::$tab,
            id: $id,
            label: $label,
            detail: setting!(@optional $($detail)?),
            keywords: &[$($($keyword),*)?],
            target_id: setting!(@optional $($target)?),
            available: setting!(@optional $($available)?),
        };
        inventory::submit!(&SETTING);
        &SETTING
    }};
}
pub(super) use setting;

/// How well `setting` matches the folded `query` in `language`, best first: its title
/// exactly (0), the title's start (1), every word in the title (2), or every word in the
/// title, section, explanation or keywords (3). `None` when a word matches nothing, or
/// when the language has no title for it (English, searched too, has one).
fn rank_in(setting: &SettingMeta, language: Language, query: &str) -> Option<u8> {
    let text = |key: &str| i18n::lookup_in(language, key).unwrap_or_default();
    let title = search_fold(&i18n::lookup_in(language, setting.label)?);
    if title == query {
        return Some(0);
    }
    if title.starts_with(query) {
        return Some(1);
    }
    if query.split_whitespace().all(|word| title.contains(word)) {
        return Some(2);
    }
    let other = search_fold(&format!(
        "{} {} {}",
        text(setting.tab.key()),
        setting.detail.map(text).unwrap_or_default(),
        setting.keywords.join(" ")
    ));
    query
        .split_whitespace()
        .all(|word| title.contains(word) || other.contains(word))
        .then_some(3)
}

/// All words must match, in any order, in the language shown or in English, so an English
/// name finds a setting in every language. The keywords are English synonyms, matched in
/// both. Prefer the title, then a match in the language shown over one only in English,
/// breaking ties by sidebar order and id because inventory has no defined order.
pub(super) fn search(query: &str) -> Vec<&'static SettingMeta> {
    search_in(query, i18n::language())
}

/// `search` with `shown` as the language shown.
fn search_in(query: &str, shown: Language) -> Vec<&'static SettingMeta> {
    let query = search_fold(query);
    if query.is_empty() {
        return Vec::new();
    }
    // In English, English once.
    let languages: &[Language] = if shown == Language::English {
        &[Language::English]
    } else {
        &[shown, Language::English]
    };
    let mut hits = Vec::new();
    for setting in all() {
        // Each setting once, at its best: the language shown wins a tie.
        let best = languages
            .iter()
            .enumerate()
            .filter_map(|(order, &language)| Some((rank_in(setting, language, &query)?, order)))
            .min();
        if let Some(rank) = best {
            hits.push((rank, setting));
        }
    }
    hits.sort_by_key(|&(rank, setting)| {
        (
            rank,
            Tab::DRAWN.iter().position(|&tab| tab == setting.tab),
            setting.id,
        )
    });
    hits.into_iter().map(|(_, setting)| setting).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn setting_ids_are_unique_and_english_text_needs_no_row_data() {
        let english = i18n::tests::entries(i18n::Language::English, i18n::Os::CURRENT);
        let mut ids = HashSet::new();
        for setting in all() {
            assert!(
                ids.insert(setting.id),
                "duplicate setting id: {}",
                setting.id
            );
            for key in [Some(setting.label), setting.detail].into_iter().flatten() {
                let Some(variables) = english.get(key) else {
                    panic!("{} has no English message for {key}", setting.id);
                };
                // lookup supplies $os, but search has none of the row's runtime values.
                assert!(
                    variables.iter().all(|v| v == "os"),
                    "{} cannot search {key} with variables {variables:?}",
                    setting.id
                );
            }
        }
    }

    #[test]
    fn every_title_is_searchable_before_opening_a_window() {
        for entry in all() {
            assert!(
                search(&entry.label()).iter().any(|hit| hit.id == entry.id),
                "{}",
                entry.id
            );
        }
    }

    #[test]
    fn the_starred_settings_are_found_by_flag_too() {
        for id in [
            "starred-senders",
            "starred-senders-list",
            "collapse-starred",
        ] {
            assert!(search("flagged").iter().any(|hit| hit.id == id), "{id}");
        }
    }

    #[test]
    fn words_can_span_the_title_detail_section_and_keywords() {
        let query = format!(
            "  THRÉADS  {} {} {}",
            t!("settings-conversations-detail"),
            Tab::Appearance.label(),
            t!("settings-conversations")
        );
        assert_eq!(search(&query)[0].id, "conversations");
        assert_eq!(search("audio")[0].id, "sound");
        assert!(search("   ").is_empty());
        assert!(search("threads nowhere-xyz").is_empty());
    }

    fn found(query: &str, shown: Language) -> Vec<&'static str> {
        search_in(query, shown).iter().map(|hit| hit.id).collect()
    }

    #[test]
    fn a_setting_is_found_in_the_language_shown_and_in_english() {
        let title = |language| i18n::lookup_in(language, "settings-conversations").unwrap();
        for language in [Language::German, Language::Russian, Language::Japanese] {
            assert_ne!(title(language), title(Language::English));
            for query in [
                title(language).to_string(),
                // Capitals fold too, in every script.
                title(language).to_uppercase(),
                title(Language::English).to_string(),
                // An English keyword, in every language.
                "threads".to_string(),
            ] {
                let hits = found(&query, language);
                assert!(hits.contains(&"conversations"), "{query} in {language:?}");
                // Once, though both languages match.
                assert_eq!(hits.iter().filter(|&&id| id == "conversations").count(), 1);
            }
            assert!(found("nowhere-xyz", language).is_empty());
        }
        // Without its accents: "Aparência" by "aparencia".
        let section = i18n::lookup_in(Language::PortugueseBrazil, "settings-tab-appearance")
            .unwrap()
            .to_string();
        assert!(section.contains('ê'));
        let plain = search_fold(&section);
        assert!(
            found(&format!("{plain} conversas"), Language::PortugueseBrazil)
                .contains(&"conversations")
        );
        // A German word finds nothing in English, which searches English alone.
        assert!(!found(&title(Language::German), Language::English).contains(&"conversations"));
    }

    #[test]
    fn a_title_in_the_language_shown_comes_before_the_same_match_in_english() {
        let at = |hits: &[&str], id: &str| hits.iter().position(|&hit| hit == id).unwrap();
        // "send" starts the German "Senden widerrufen" (Undo send) and the English "Send
        // new messages from": in German, the German title first; in English, the English.
        let german = found("send", Language::German);
        assert!(at(&german, "undo") < at(&german, "send-from-account"));
        let english = found("send", Language::English);
        assert!(at(&english, "send-from-account") < at(&english, "undo"));
    }
}
