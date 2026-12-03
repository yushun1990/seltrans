//! Offline, word-form-specific IPA. Keep dictionary facts independent of the analysis provider.
use std::collections::HashMap;
use std::sync::LazyLock;

use crate::classifier::trim_selection_punctuation;

static US_IPA: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| {
    include_str!("../data/ipa-dict/en_US.txt")
        .lines()
        .filter_map(|entry| entry.split_once('\t'))
        .collect()
});

/// Preserve all pronunciations listed for this spelling, including stress variants.
pub fn us_ipa(surface: &str) -> Option<&'static str> {
    let key = trim_selection_punctuation(surface)
        .to_ascii_lowercase()
        .replace('’', "'");
    US_IPA.get(key.as_str()).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_selected_forms_and_preserves_variants() {
        assert_eq!(
            us_ipa(" “Discharge,” "),
            Some("/ˈdɪsˌtʃɑɹdʒ/, /dɪsˈtʃɑɹdʒ/")
        );
        assert_ne!(us_ipa("discharged"), us_ipa("discharge"));
        assert!(us_ipa("sewage").is_some());
        assert_eq!(us_ipa("not-in-this-dictionary-xyz"), None);
    }
}
