//! Offline, word-form-specific IPA. Keep dictionary facts independent of the analysis provider.
use std::collections::HashMap;
use std::sync::LazyLock;

use crate::classifier::trim_selection_punctuation;

type Wordlist = HashMap<&'static str, &'static str>;

static US_IPA: LazyLock<Wordlist> =
    LazyLock::new(|| index(include_str!("../data/ipa-dict/en_US.txt")));
static DJ_IPA: LazyLock<Wordlist> =
    LazyLock::new(|| index(include_str!("../data/britfone/en_GB.txt")));

fn index(data: &'static str) -> Wordlist {
    data.lines()
        .filter_map(|entry| entry.split_once('\t'))
        .collect()
}

fn lookup(words: &Wordlist, surface: &str) -> Option<&'static str> {
    let key = trim_selection_punctuation(surface)
        .to_ascii_lowercase()
        .replace('’', "'");
    words.get(key.as_str()).copied()
}

/// Preserve all pronunciations listed for this spelling, including stress variants.
pub fn us_ipa(surface: &str) -> Option<&'static str> {
    lookup(&US_IPA, surface)
}

/// British pronunciation in DJ notation, from the independent Britfone wordlist.
pub fn dj_ipa(surface: &str) -> Option<&'static str> {
    lookup(&DJ_IPA, surface)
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

    #[test]
    fn dj_preserves_british_vowels_stress_and_variants() {
        assert_eq!(dj_ipa(" “Water,” "), Some("/ˈwɔːtə/"));
        assert_eq!(dj_ipa("don’t"), Some("/dəʊnt/"));
        assert_eq!(dj_ipa("computer"), Some("/kəmˈpjuːtə/"));
        assert_eq!(dj_ipa("university"), Some("/ˌjuːnɪˈvɜːsɪti/"));
        assert_eq!(dj_ipa("read"), Some("/riːd/, /red/"));
        assert_eq!(dj_ipa("running"), Some("/ˈrʌnɪŋ/"));
    }

    #[test]
    fn dialects_can_be_missing_independently() {
        assert!(us_ipa("acknowledges").is_some());
        assert_eq!(dj_ipa("acknowledges"), None);
        assert_eq!(us_ipa("analyse"), None);
        assert!(dj_ipa("analyse").is_some());
        assert_eq!(dj_ipa("not-in-this-dictionary-xyz"), None);
    }
}
