//! Inline highlighting for original English passages.
//! Matches identified vocabulary words and useful expressions on word
//! boundaries, resolves overlaps (longer expressions win over nested words),
//! and renders theme-aware Pango markup safe for GTK labels.

use seltrans_core::analysis::{ExpressionNote, VocabularyNote};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightKind {
    Vocabulary,
    Expression,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightSpan {
    pub start: usize,
    pub end: usize,
    pub kind: HighlightKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightedPassage {
    pub markup: String,
    pub has_vocabulary: bool,
    pub has_expression: bool,
}

/// Highlights discovered vocabulary and expressions directly inside `source`.
pub fn render_highlighted_passage(
    source: &str,
    vocabulary: &[VocabularyNote],
    expressions: &[ExpressionNote],
    is_dark: bool,
) -> HighlightedPassage {
    let spans = find_highlight_spans(source, vocabulary, expressions);
    let mut has_vocabulary = false;
    let mut has_expression = false;

    let mut markup = String::with_capacity(source.len() + spans.len() * 110);
    let mut cursor = 0;
    for span in spans {
        if span.start > cursor {
            push_escaped(&mut markup, &source[cursor..span.start]);
        }
        let open_tag = match (span.kind, is_dark) {
            (HighlightKind::Vocabulary, false) => {
                has_vocabulary = true;
                "<span foreground=\"#1a5fb4\" background=\"#3584e4\" background_alpha=\"16%\" weight=\"bold\" underline=\"single\" underline_color=\"#62a0ea\">"
            }
            (HighlightKind::Vocabulary, true) => {
                has_vocabulary = true;
                "<span foreground=\"#8cc2ff\" background=\"#3584e4\" background_alpha=\"28%\" weight=\"bold\" underline=\"single\" underline_color=\"#62a0ea\">"
            }
            (HighlightKind::Expression, false) => {
                has_expression = true;
                "<span foreground=\"#9c4f00\" background=\"#e5a50a\" background_alpha=\"19%\" weight=\"bold\" underline=\"single\" underline_color=\"#e5a50a\">"
            }
            (HighlightKind::Expression, true) => {
                has_expression = true;
                "<span foreground=\"#ffbe6f\" background=\"#e5a50a\" background_alpha=\"26%\" weight=\"bold\" underline=\"single\" underline_color=\"#e5a50a\">"
            }
        };
        markup.push_str(open_tag);
        push_escaped(&mut markup, &source[span.start..span.end]);
        markup.push_str("</span>");
        cursor = span.end;
    }
    if cursor < source.len() {
        push_escaped(&mut markup, &source[cursor..]);
    }

    HighlightedPassage {
        markup,
        has_vocabulary,
        has_expression,
    }
}

pub fn find_highlight_spans(
    source: &str,
    vocabulary: &[VocabularyNote],
    expressions: &[ExpressionNote],
) -> Vec<HighlightSpan> {
    let normalized = normalize_source(source);
    if normalized.is_empty() {
        return Vec::new();
    }

    let mut candidates = Vec::new();

    for note in expressions {
        let before = candidates.len();
        collect_pattern_matches(
            &normalized,
            &note.surface,
            HighlightKind::Expression,
            &mut candidates,
        );
        if candidates.len() == before {
            for variant in phrase_head_inflections(&note.surface) {
                collect_pattern_matches(
                    &normalized,
                    &variant,
                    HighlightKind::Expression,
                    &mut candidates,
                );
            }
        }
    }

    for note in vocabulary {
        let before = candidates.len();
        collect_pattern_matches(
            &normalized,
            &note.surface,
            HighlightKind::Vocabulary,
            &mut candidates,
        );
        if candidates.len() == before
            && let Some(lemma) = note.lemma.as_deref()
            && lemma != note.surface
        {
            collect_pattern_matches(
                &normalized,
                lemma,
                HighlightKind::Vocabulary,
                &mut candidates,
            );
        }
    }

    resolve_overlaps(candidates)
}

struct NormChar {
    byte_start: usize,
    byte_end: usize,
    ch: char,
}

fn normalize_source(source: &str) -> Vec<NormChar> {
    let mut out = Vec::with_capacity(source.len());
    let mut iter = source.char_indices().peekable();
    while let Some((start, ch)) = iter.next() {
        if ch.is_whitespace() {
            let mut end = start + ch.len_utf8();
            while let Some(&(next_start, next_ch)) = iter.peek() {
                if next_ch.is_whitespace() {
                    end = next_start + next_ch.len_utf8();
                    iter.next();
                } else {
                    break;
                }
            }
            out.push(NormChar {
                byte_start: start,
                byte_end: end,
                ch: ' ',
            });
        } else {
            out.push(NormChar {
                byte_start: start,
                byte_end: start + ch.len_utf8(),
                ch: normalize_char(ch),
            });
        }
    }
    out
}

fn normalize_pattern(pattern: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(pattern.len());
    let mut in_ws = false;
    for ch in pattern.trim().chars() {
        if ch.is_whitespace() {
            if !in_ws {
                out.push(' ');
                in_ws = true;
            }
        } else {
            in_ws = false;
            out.push(normalize_char(ch));
        }
    }
    out
}

fn normalize_char(ch: char) -> char {
    match ch {
        '’' | '‘' => '\'',
        other => other.to_ascii_lowercase(),
    }
}

fn collect_pattern_matches(
    source: &[NormChar],
    raw_pattern: &str,
    kind: HighlightKind,
    out: &mut Vec<HighlightSpan>,
) {
    let pattern = normalize_pattern(raw_pattern);
    if pattern.is_empty() || pattern.len() > source.len() {
        return;
    }
    let alnum_count = pattern.iter().filter(|c| c.is_alphanumeric()).count();
    if alnum_count < 2 {
        return;
    }

    let first_is_word = pattern[0].is_alphanumeric();
    let last_is_word = pattern[pattern.len() - 1].is_alphanumeric();

    let limit = source.len() - pattern.len();
    for i in 0..=limit {
        if source[i].ch != pattern[0] {
            continue;
        }
        if first_is_word && i > 0 && source[i - 1].ch.is_alphanumeric() {
            continue;
        }
        let end_idx = i + pattern.len();
        if last_is_word && end_idx < source.len() && source[end_idx].ch.is_alphanumeric() {
            continue;
        }
        if pattern
            .iter()
            .enumerate()
            .all(|(offset, &expected)| source[i + offset].ch == expected)
        {
            out.push(HighlightSpan {
                start: source[i].byte_start,
                end: source[end_idx - 1].byte_end,
                kind,
            });
        }
    }
}

/// For multi-word expressions given in base form (e.g. `raise questions`,
/// `bring up`), generates common inflections of the leading verb so the exact
/// phrase in the passage (`raises questions`, `brought up`) still highlights.
fn phrase_head_inflections(surface: &str) -> Vec<String> {
    let trimmed = surface.trim();
    let Some((head, rest)) = trimmed.split_once(char::is_whitespace) else {
        return Vec::new();
    };
    let rest = rest.trim();
    if rest.is_empty() || head.len() < 2 || !head.chars().all(|c| c.is_ascii_alphabetic()) {
        return Vec::new();
    }
    let lower = head.to_ascii_lowercase();
    let mut forms: Vec<String> = Vec::new();

    if let Some(irregulars) = irregular_verb_forms(&lower) {
        for form in irregulars {
            forms.push((*form).to_owned());
        }
    }

    forms.push(format!("{lower}s"));
    if lower.ends_with(['s', 'x', 'z']) || lower.ends_with("ch") || lower.ends_with("sh") {
        forms.push(format!("{lower}es"));
    }
    if let Some(stem) = lower.strip_suffix('e') {
        forms.push(format!("{lower}d"));
        if !lower.ends_with("ee") {
            forms.push(format!("{stem}ing"));
        }
    } else if let Some(stem) = lower.strip_suffix('y')
        && stem
            .chars()
            .last()
            .is_some_and(|c| !matches!(c, 'a' | 'e' | 'i' | 'o' | 'u'))
    {
        forms.push(format!("{stem}ies"));
        forms.push(format!("{stem}ied"));
        forms.push(format!("{lower}ing"));
    } else {
        forms.push(format!("{lower}ed"));
        forms.push(format!("{lower}ing"));
    }

    forms
        .into_iter()
        .map(|form| format!("{form} {rest}"))
        .collect()
}

fn irregular_verb_forms(base: &str) -> Option<&'static [&'static str]> {
    Some(match base {
        "be" => &["is", "are", "was", "were", "been", "being"],
        "bear" => &["bears", "bore", "borne", "bearing"],
        "break" => &["breaks", "broke", "broken", "breaking"],
        "bring" => &["brings", "brought", "bringing"],
        "build" => &["builds", "built", "building"],
        "catch" => &["catches", "caught", "catching"],
        "come" => &["comes", "came", "coming"],
        "cut" => &["cuts", "cutting"],
        "do" => &["does", "did", "done", "doing"],
        "draw" => &["draws", "drew", "drawn", "drawing"],
        "drive" => &["drives", "drove", "driven", "driving"],
        "fall" => &["falls", "fell", "fallen", "falling"],
        "find" => &["finds", "found", "finding"],
        "get" => &["gets", "got", "gotten", "getting"],
        "give" => &["gives", "gave", "given", "giving"],
        "go" => &["goes", "went", "gone", "going"],
        "have" => &["has", "had", "having"],
        "hold" => &["holds", "held", "holding"],
        "keep" => &["keeps", "kept", "keeping"],
        "lay" => &["lays", "laid", "laying"],
        "lead" => &["leads", "led", "leading"],
        "leave" => &["leaves", "left", "leaving"],
        "let" => &["lets", "letting"],
        "make" => &["makes", "made", "making"],
        "pay" => &["pays", "paid", "paying"],
        "put" => &["puts", "putting"],
        "run" => &["runs", "ran", "running"],
        "see" => &["sees", "saw", "seen", "seeing"],
        "set" => &["sets", "setting"],
        "stand" => &["stands", "stood", "standing"],
        "strike" => &["strikes", "struck", "striking"],
        "take" => &["takes", "took", "taken", "taking"],
        "throw" => &["throws", "threw", "thrown", "throwing"],
        "write" => &["writes", "wrote", "written", "writing"],
        _ => return None,
    })
}

fn resolve_overlaps(mut candidates: Vec<HighlightSpan>) -> Vec<HighlightSpan> {
    candidates.sort_by(|a, b| {
        let len_a = a.end - a.start;
        let len_b = b.end - b.start;
        len_b
            .cmp(&len_a)
            .then_with(|| kind_priority(a.kind).cmp(&kind_priority(b.kind)))
            .then_with(|| a.start.cmp(&b.start))
    });

    let mut accepted: Vec<HighlightSpan> = Vec::new();
    for candidate in candidates {
        let overlaps = accepted
            .iter()
            .any(|existing| candidate.start < existing.end && existing.start < candidate.end);
        if !overlaps {
            accepted.push(candidate);
        }
    }
    accepted.sort_by_key(|span| span.start);
    accepted
}

fn kind_priority(kind: HighlightKind) -> u8 {
    match kind {
        HighlightKind::Expression => 0,
        HighlightKind::Vocabulary => 1,
    }
}

fn push_escaped(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use seltrans_core::analysis::ExpressionKind;

    fn vocab(surface: &str, lemma: Option<&str>) -> VocabularyNote {
        VocabularyNote {
            surface: surface.to_owned(),
            lemma: lemma.map(str::to_owned),
            contextual_meaning: "释义".to_owned(),
            reason: None,
        }
    }

    fn expr(surface: &str, kind: ExpressionKind) -> ExpressionNote {
        ExpressionNote {
            surface: surface.to_owned(),
            kind,
            meaning: "释义".to_owned(),
            explanation: None,
        }
    }

    #[test]
    fn highlights_vocabulary_and_expressions_without_breaking_word_boundaries() {
        let passage = "Artificial intelligence brings opportunities, and raises questions inside.";
        let spans = find_highlight_spans(
            passage,
            &[
                vocab("opportunities", Some("opportunity")),
                vocab("in", None),
            ],
            &[expr("raise questions", ExpressionKind::Collocation)],
        );
        assert_eq!(spans.len(), 2);
        assert_eq!(&passage[spans[0].start..spans[0].end], "opportunities");
        assert_eq!(spans[0].kind, HighlightKind::Vocabulary);
        assert_eq!(&passage[spans[1].start..spans[1].end], "raises questions");
        assert_eq!(spans[1].kind, HighlightKind::Expression);
    }

    #[test]
    fn longer_expression_wins_over_nested_word_and_skips_templates() {
        let passage = "This is not so much a bug as it brought up subtle latency issues.";
        let spans = find_highlight_spans(
            passage,
            &[vocab("up", None), vocab("latency", None)],
            &[
                expr("not so much A as B", ExpressionKind::SentencePattern),
                expr("bring up", ExpressionKind::PhrasalVerb),
            ],
        );
        assert_eq!(spans.len(), 2);
        assert_eq!(&passage[spans[0].start..spans[0].end], "brought up");
        assert_eq!(spans[0].kind, HighlightKind::Expression);
        assert_eq!(&passage[spans[1].start..spans[1].end], "latency");
        assert_eq!(spans[1].kind, HighlightKind::Vocabulary);
    }

    #[test]
    fn handles_newlines_curly_apostrophes_and_xml_escaping() {
        let passage = "Don’t use <raw> & raise\nquestions here.";
        let rendered = render_highlighted_passage(
            passage,
            &[],
            &[expr("raise questions", ExpressionKind::Collocation)],
            false,
        );
        assert!(!rendered.has_vocabulary);
        assert!(rendered.has_expression);
        assert!(rendered.markup.contains("&lt;raw&gt; &amp; "));
        assert!(rendered.markup.contains(">raise\nquestions</span>"));
    }

    #[test]
    fn switches_highlight_palette_for_dark_theme() {
        let passage = "The processor acknowledges the interrupt.";
        let light = render_highlighted_passage(
            passage,
            &[vocab("acknowledges", Some("acknowledge"))],
            &[],
            false,
        );
        let dark = render_highlighted_passage(
            passage,
            &[vocab("acknowledges", Some("acknowledge"))],
            &[],
            true,
        );
        assert!(light.markup.contains("#1a5fb4"));
        assert!(dark.markup.contains("#8cc2ff"));
        assert!(light.has_vocabulary && dark.has_vocabulary);
    }
}
