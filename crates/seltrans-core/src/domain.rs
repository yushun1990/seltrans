//! Core domain vocabulary shared across classification, analysis, and the
//! local personal learning notebook. Kept free of GTK and SQLite types.

use std::fmt;

use crate::analysis::ExpressionKind;

/// Opaque identifier of a persisted learning item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LearningItemId(pub i64);

/// The kinds of language knowledge that may be saved for later review.
///
/// This deliberately goes beyond a traditional word-only vocabulary list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LearningItemKind {
    Word,
    PhrasalVerb,
    Idiom,
    Collocation,
    Expression,
    SentencePattern,
}

impl LearningItemKind {
    pub const ALL: [Self; 6] = [
        Self::Word,
        Self::PhrasalVerb,
        Self::Idiom,
        Self::Collocation,
        Self::Expression,
        Self::SentencePattern,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Word => "word",
            Self::PhrasalVerb => "phrasal_verb",
            Self::Idiom => "idiom",
            Self::Collocation => "collocation",
            Self::Expression => "expression",
            Self::SentencePattern => "sentence_pattern",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "word" => Some(Self::Word),
            "phrasal_verb" => Some(Self::PhrasalVerb),
            "idiom" => Some(Self::Idiom),
            "collocation" => Some(Self::Collocation),
            "expression" => Some(Self::Expression),
            "sentence_pattern" => Some(Self::SentencePattern),
            _ => None,
        }
    }
}

impl fmt::Display for LearningItemKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<ExpressionKind> for LearningItemKind {
    fn from(kind: ExpressionKind) -> Self {
        match kind {
            ExpressionKind::PhrasalVerb => Self::PhrasalVerb,
            ExpressionKind::Idiom => Self::Idiom,
            ExpressionKind::Collocation => Self::Collocation,
            ExpressionKind::SentencePattern => Self::SentencePattern,
            ExpressionKind::Slang
            | ExpressionKind::FixedExpression
            | ExpressionKind::ContextualMeaning
            | ExpressionKind::TechnicalUsage => Self::Expression,
        }
    }
}

/// High-level interaction mode derived from the current selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionMode {
    Word,
    Passage,
}

/// A minimal bootstrap representation of a saved learning item.
///
/// Retained alongside the richer persisted notebook records below.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearningItem {
    pub kind: LearningItemKind,
    pub canonical: String,
    pub surface: String,
    pub meaning: String,
    pub contextual_meaning: Option<String>,
    pub source_text: Option<String>,
    pub source_translation: Option<String>,
}

/// Domain payload passed into `LearningRepository::save` on an explicit user
/// save action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveDraft {
    pub kind: LearningItemKind,
    pub canonical: String,
    pub surface: String,
    pub ipa: Option<String>,
    pub meaning: String,
    pub note: Option<String>,
    pub source_text: Option<String>,
    pub source_translation: Option<String>,
}

/// One reading encounter preserved under a saved learning item so the learner
/// can always answer "Why did I save this when I was reading?".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedContext {
    pub id: i64,
    pub surface: String,
    pub contextual_meaning: Option<String>,
    pub source_text: String,
    pub source_translation: Option<String>,
    pub created_at: i64,
}

/// A persisted learning item and its associated reading contexts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedLearningItem {
    pub id: LearningItemId,
    pub kind: LearningItemKind,
    pub canonical: String,
    pub surface: String,
    pub ipa: Option<String>,
    pub meaning: String,
    pub note: Option<String>,
    pub contexts: Vec<SavedContext>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Outcome of an explicit save request, distinguishing fresh entries from
/// context enrichment and no-op duplicates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveOutcome {
    Created(SavedLearningItem),
    AddedContext(SavedLearningItem),
    AlreadySaved(SavedLearningItem),
}

/// Query criteria for browsing and searching the personal notebook.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotebookFilter {
    pub kind: Option<LearningItemKind>,
    pub query: String,
}
