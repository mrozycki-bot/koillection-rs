use crate::logic::format::format_count;

/// Supported Koillection community locale codes and human-readable names.
pub const SUPPORTED_LOCALES: [(&str, &str); 14] = [
    ("en", "English"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("it", "Italiano"),
    ("nl", "Nederlands"),
    ("pt-BR", "Português (Brasil)"),
    ("pl", "Polski"),
    ("ru", "Русский"),
    ("uk", "Українська"),
    ("zh-CN", "简体中文"),
    ("zh-TW", "繁體中文"),
    ("ja", "日本語"),
    ("ko", "한국어"),
];

/// What a number on a page counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Counted {
    Items,
    Collections,
    Subcollections,
    Copies,
    Wishes,
    Photos,
    Tags,
}

/// A number with its noun, e.g. `1 item` or `1,240 items`.
pub fn count_text(locale: &str, counted: Counted, count: i64) -> String {
    let count = usize::try_from(count).unwrap_or(0);
    // French also uses the singular for 0
    let is_one = count == 1 || (count == 0 && is_french(locale));
    let key = match (counted, is_one) {
        (Counted::Items, true) => "counter.item",
        (Counted::Items, false) => "counter.items",
        (Counted::Collections, true) => "counter.collection",
        (Counted::Collections, false) => "counter.collections",
        (Counted::Subcollections, true) => "counter.subcollection",
        (Counted::Subcollections, false) => "counter.subcollections",
        (Counted::Copies, true) => "counter.copy",
        (Counted::Copies, false) => "counter.copies",
        (Counted::Wishes, true) => "counter.wish",
        (Counted::Wishes, false) => "counter.wishes",
        (Counted::Photos, true) => "counter.photo",
        (Counted::Photos, false) => "counter.photos",
        (Counted::Tags, true) => "counter.tag",
        (Counted::Tags, false) => "counter.tags",
    };
    format!("{} {}", format_count(count), t(locale, key))
}

fn is_french(locale: &str) -> bool {
    let lang = locale.split(['-', '_']).next().unwrap_or("en");
    lang.eq_ignore_ascii_case("fr")
}

/// Lightweight i18n translator supporting English (`en`), French (`fr`), and fallback to English.
pub fn t(locale: &str, key: &'static str) -> &'static str {
    if is_french(locale) {
        if let Some(val) = translate_fr(key) {
            return val;
        }
    }
    translate_en(key)
}

fn translate_fr(key: &str) -> Option<&'static str> {
    Some(match key {
        "nav.collections" => "Collections",
        "nav.tags" => "Étiquettes",
        "nav.tag_categories" => "Catégories d'étiquettes",
        "nav.templates" => "Modèles",
        "nav.choice_lists" => "Listes de choix",
        "nav.signatures" => "Signatures",
        "nav.wishlists" => "Listes de souhaits",
        "nav.albums" => "Albums",
        "nav.loans" => "Prêts",
        "nav.inventories" => "Inventaires",
        "nav.history" => "Historique",
        "nav.search" => "Recherche",
        "nav.advanced_search" => "Recherche avancée",
        "nav.statistics" => "Statistiques",
        "nav.tools" => "Import et export",
        "nav.lists" => "Modèles et listes",
        "nav.more" => "Plus",
        "nav.add" => "Ajouter",
        "nav.imports" => "Imports",
        "nav.scrapers" => "Scrapers",
        "nav.profile" => "Profil",
        "nav.settings" => "Paramètres",
        "nav.admin" => "Administration",
        "nav.logout" => "Déconnexion",
        "profile.title" => "Profil",
        "settings.title" => "Paramètres",
        "admin.title" => "Administration",
        "admin.dashboard" => "Tableau de bord",
        "admin.users" => "Utilisateurs",
        "admin.configuration" => "Configuration",
        "admin.errors" => "Erreurs",
        "common.save" => "Enregistrer",
        "common.cancel" => "Annuler",
        "common.delete" => "Supprimer",
        "common.edit" => "Modifier",
        "counter.item" => "objet",
        "counter.items" => "objets",
        "counter.subcollection" => "sous-collection",
        "counter.subcollections" => "sous-collections",
        "counter.copy" => "exemplaire",
        "counter.copies" => "exemplaires",
        "counter.wish" => "souhait",
        "counter.wishes" => "souhaits",
        "counter.photo" => "photo",
        "counter.photos" => "photos",
        "counter.tag" => "étiquette",
        "counter.tags" => "étiquettes",
        "counter.collection" => "collection",
        "counter.collections" => "collections",
        _ => return None,
    })
}

fn translate_en(key: &'static str) -> &'static str {
    match key {
        "nav.collections" => "Collections",
        "nav.tags" => "Tags",
        "nav.tag_categories" => "Tag categories",
        "nav.templates" => "Templates",
        "nav.choice_lists" => "Choice lists",
        "nav.signatures" => "Signatures",
        "nav.wishlists" => "Wishlists",
        "nav.albums" => "Albums",
        "nav.loans" => "Loans",
        "nav.inventories" => "Inventories",
        "nav.history" => "History",
        "nav.search" => "Search",
        "nav.advanced_search" => "Advanced search",
        "nav.statistics" => "Statistics",
        "nav.tools" => "Import and export",
        "nav.lists" => "Templates and lists",
        "nav.more" => "More",
        "nav.add" => "Add",
        "nav.imports" => "Imports",
        "nav.scrapers" => "Scrapers",
        "nav.profile" => "Profile",
        "nav.settings" => "Settings",
        "nav.admin" => "Administration",
        "nav.logout" => "Sign out",
        "profile.title" => "Profile",
        "settings.title" => "Settings",
        "admin.title" => "Administration",
        "admin.dashboard" => "Dashboard",
        "admin.users" => "Users",
        "admin.configuration" => "Configuration",
        "admin.errors" => "Errors",
        "common.save" => "Save",
        "common.cancel" => "Cancel",
        "common.delete" => "Delete",
        "common.edit" => "Edit",
        "counter.item" => "item",
        "counter.items" => "items",
        "counter.subcollection" => "subcollection",
        "counter.subcollections" => "subcollections",
        "counter.copy" => "copy",
        "counter.copies" => "copies",
        "counter.wish" => "wish",
        "counter.wishes" => "wishes",
        "counter.photo" => "photo",
        "counter.photos" => "photos",
        "counter.tag" => "tag",
        "counter.tags" => "tags",
        "counter.collection" => "collection",
        "counter.collections" => "collections",
        _ => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regional_french_locales_use_french() {
        for locale in ["fr", "FR", "fr-CA", "fr_FR"] {
            assert_eq!(t(locale, "common.save"), "Enregistrer");
        }
    }

    #[test]
    fn locales_without_translations_fall_back_to_english() {
        for locale in ["en", "de", "pt-BR", ""] {
            assert_eq!(t(locale, "common.save"), "Save");
        }
    }

    #[test]
    fn counters_use_the_singular_of_the_language() {
        let texts = |locale| [0, 1, 2, 1240].map(|count| count_text(locale, Counted::Items, count));
        assert_eq!(texts("en"), ["0 items", "1 item", "2 items", "1,240 items"]);
        assert_eq!(
            texts("fr_FR"),
            ["0 objet", "1 objet", "2 objets", "1,240 objets"]
        );
        assert_eq!(count_text("en", Counted::Collections, 1), "1 collection");
        assert_eq!(count_text("en", Counted::Collections, 3), "3 collections");
    }

    #[test]
    fn unknown_key_is_returned_unchanged() {
        assert_eq!(t("en", "no.such.key"), "no.such.key");
        assert_eq!(t("fr", "no.such.key"), "no.such.key");
    }
}
