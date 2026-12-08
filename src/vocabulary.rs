//! The controlled labels and ontology annotations used in sample sheets.

use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OntologyTerm {
    pub curie: &'static str,
    pub iri: &'static str,
    pub label: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VocabularyEntry {
    pub label: &'static str,
    pub term: Option<OntologyTerm>,
}

fn read(input: &'static str) -> Vec<VocabularyEntry> {
    let mut lines = input.lines();
    assert_eq!(
        lines.next(),
        Some("label\tontology_curie\tontology_iri\tontology_label")
    );
    lines
        .map(|line| {
            let mut fields = line.split('\t');
            let (Some(label), Some(curie), Some(iri), Some(ontology_label), None) = (
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
            ) else {
                panic!("Expected four vocabulary fields in {line:?}");
            };
            assert_ne!(label, "");
            let term = match (curie, iri, ontology_label) {
                ("", "", "") => None,
                (curie, iri, label)
                    if !curie.is_empty() && !iri.is_empty() && !label.is_empty() =>
                {
                    Some(OntologyTerm { curie, iri, label })
                }
                _ => panic!("Incomplete ontology term for {label}"),
            };
            VocabularyEntry { label, term }
        })
        .collect()
}

/// What material each tube contains, independently of how it was prepared.
#[must_use]
pub fn materials() -> &'static [VocabularyEntry] {
    static ENTRIES: LazyLock<Vec<VocabularyEntry>> =
        LazyLock::new(|| read(include_str!("../vocabulary/material.tsv")));
    &ENTRIES
}

/// How each sample arrives. Some forms lack a fitting ontology term.
#[must_use]
pub fn sample_forms() -> &'static [VocabularyEntry] {
    static ENTRIES: LazyLock<Vec<VocabularyEntry>> =
        LazyLock::new(|| read(include_str!("../vocabulary/sample_form.tsv")));
    &ENTRIES
}

/// Units for a quantified sample amount.
#[must_use]
pub fn amount_units() -> &'static [VocabularyEntry] {
    static ENTRIES: LazyLock<Vec<VocabularyEntry>> =
        LazyLock::new(|| read(include_str!("../vocabulary/amount_unit.tsv")));
    &ENTRIES
}
