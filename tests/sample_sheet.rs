use elmo::column_types::CellType;
use elmo::sample_sheet::{Amount, AmountBasis, Taxa, check};
use elmo::vocabulary::{VocabularyEntry, amount_units, materials, sample_forms};
use std::collections::HashSet;

#[test]
fn vocabularies_expose_unique_labels_and_complete_ontology_terms() {
    let labels = |entries: &'static [VocabularyEntry]| {
        entries.iter().map(|entry| entry.label).collect::<Vec<_>>()
    };
    assert_eq!(labels(amount_units()), ["mg", "g", "µL", "mL"]);
    assert_eq!(
        labels(sample_forms()),
        [
            "fresh",
            "frozen",
            "dried",
            "dry extract",
            "extract in solution",
            "fraction",
            "pure compound"
        ]
    );
    let leaf = materials()
        .iter()
        .find(|entry| entry.label == "leaf")
        .unwrap();
    let leaf_term = leaf.term.unwrap();
    assert_eq!(leaf_term.curie, "PO:0025034");
    assert_eq!(leaf_term.iri, "http://purl.obolibrary.org/obo/PO_0025034");
    assert_eq!(leaf_term.label, "leaf");

    for (entries, term_required) in [
        (materials(), true),
        (sample_forms(), false),
        (amount_units(), true),
    ] {
        let mut seen = HashSet::new();
        for entry in entries {
            assert!(!entry.label.is_empty() && seen.insert(entry.label));
            if let Some(term) = entry.term {
                let (prefix, identifier) = term.curie.split_once(':').unwrap();
                assert!(prefix.as_bytes()[0].is_ascii_alphabetic());
                assert!(prefix.bytes().all(|byte| byte.is_ascii_alphanumeric()));
                assert_ne!(identifier, "");
                assert!(identifier.bytes().all(|byte| byte.is_ascii_alphanumeric()));
                assert!(term.iri.starts_with("http://") || term.iri.starts_with("https://"));
                assert_ne!(term.label, "");
            } else {
                assert!(!term_required, "Missing ontology term for {}", entry.label);
            }
        }
    }
}

#[test]
fn vocabularies_exclude_snomed_ct_annotations() {
    for entry in materials()
        .iter()
        .chain(sample_forms())
        .chain(amount_units())
    {
        if let Some(term) = entry.term {
            let (prefix, _) = term.curie.split_once(':').unwrap();
            assert!(
                !["SNOMED", "SNOMEDCT"]
                    .iter()
                    .any(|excluded| prefix.eq_ignore_ascii_case(excluded)),
                "{} uses {}",
                entry.label,
                term.curie
            );
        }
    }
}

#[test]
fn material_vocabulary_distinguishes_animal_and_plant_cuticle() {
    let entries = materials();
    for (label, curie, ontology_label) in [
        ("whole body", "BTO:0001489", "whole body"),
        ("wing", "UBERON:0000023", "wing"),
        ("animal cuticle", "UBERON:0001002", "cuticle"),
        ("plant cuticle", "PO:0000022", "plant cuticle"),
    ] {
        let term = entries
            .iter()
            .find(|entry| entry.label == label)
            .and_then(|entry| entry.term)
            .unwrap_or_else(|| panic!("Missing ontology term for {label}"));
        assert_eq!(term.curie, curie);
        assert_eq!(term.label, ontology_label);
    }
    for label in ["whole animal", "insect wing", "cuticle"] {
        assert!(
            entries.iter().all(|entry| entry.label != label),
            "Unexpected material label {label}"
        );
    }
}

#[test]
fn checks_two_treatments_of_twelve_leaf_extracts() {
    let checked = check(include_str!("../examples/sample-sheet.tsv")).unwrap();
    assert_eq!(checked.rows.len(), 24);
    assert_eq!(checked.study_columns.len(), 1);
    assert_eq!(checked.study_columns[0].header, "treatment");
    assert_eq!(checked.study_columns[0].cell_type, CellType::Text);

    for (index, row) in checked.rows.iter().enumerate() {
        assert_eq!(row.label, format!("leaf-{:02}", index + 1));
        assert_eq!(row.material.label, "leaf");
        assert_eq!(row.sample_form.label, "dry extract");
        let Taxa::Identified(taxa) = &row.taxa else {
            panic!("Expected identified leaf material");
        };
        assert_eq!(taxa.len(), 1);
        assert_eq!(taxa[0].scientific_name, "Solanum tuberosum");
        assert_eq!(taxa[0].wikidata_qid, "Q10998");
        let treatment = if index < 12 { "control" } else { "treated" };
        assert_eq!(row.study_values, [treatment]);
    }
    let Amount::Quantified { value, unit, basis } = checked.rows[0].amount else {
        panic!("Expected the first amount to be quantified");
    };
    assert!((value - 12.5).abs() < f64::EPSILON);
    assert_eq!(unit.label, "mg");
    assert_eq!(basis, AmountBasis::Measured);
    assert!(matches!(
        checked.rows[12].amount,
        Amount::Quantified {
            basis: AmountBasis::Estimated,
            ..
        }
    ));
}

const HEADERS: [&str; 9] = [
    "sample_label",
    "taxon_scientific_name",
    "taxon_wikidata_qid",
    "material",
    "sample_form",
    "amount",
    "amount_unit",
    "amount_basis",
    "treatment",
];
const SAMPLE: [&str; 9] = [
    "tube-A",
    "Solanum tuberosum",
    "Q10998",
    "leaf",
    "dry extract",
    "12.5",
    "mg",
    "measured",
    "control",
];

fn sheet(headers: &[&str], rows: &[&[&str]]) -> String {
    core::iter::once(headers)
        .chain(rows.iter().copied())
        .map(|fields| fields.join("\t"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn assert_finding(findings: &[elmo::sheet::Finding], row: usize, column: usize, text: &str) {
    assert!(
        findings.iter().any(|finding| finding.row == row
            && finding.column == column
            && finding.message.contains(text)),
        "Expected {text:?} at ({row}, {column}), found {findings:?}"
    );
}

#[test]
fn reports_all_invalid_cells_with_coordinates() {
    let findings = check(&sheet(
        &HEADERS,
        &[
            &SAMPLE,
            &[
                "tube-A",
                "ND, Solanum tuberosum",
                "bad",
                "leef",
                "raw goo",
                "-2",
                "kg",
                "guessed",
                "",
            ],
            &[
                " tube-B",
                "Solanum tuberosum",
                "Q10998",
                "leaf",
                "dry extract",
                "0",
                "mg",
                "measured",
                "10",
            ],
            &["tube-C"],
            &[
                "",
                "Solanum tuberosum",
                "Q10998",
                "leaf",
                "dry extract",
                "12.5",
                "mg",
                "measured",
                "ND",
            ],
        ],
    ))
    .unwrap_err();
    for (row, column, text) in [
        (2, 0, "already"),
        (2, 1, "alone"),
        (2, 2, "Wikidata"),
        (2, 3, "leaf"),
        (2, 4, "sample_form"),
        (2, 5, "positive decimal"),
        (2, 6, "amount_unit"),
        (2, 7, "measured or estimated"),
        (2, 8, "Enter a value"),
        (3, 0, "space"),
        (3, 5, "positive decimal"),
        (1, 8, "expects Number"),
        (4, 1, "Expected 9 cells"),
        (5, 0, "Enter a value"),
    ] {
        assert_finding(&findings, row, column, text);
    }
}

#[test]
fn rejects_invalid_headers_and_a_missing_tube() {
    let mut headers = HEADERS.to_vec();
    headers.swap(0, 3);
    headers.extend(["filename", "sample_type", " treatment ", ""]);
    let findings = check(&sheet(&headers, &[])).unwrap_err();
    for (row, column, text) in [
        (0, 0, "first column sample_label"),
        (0, 9, "filename"),
        (0, 10, "sample_type"),
        (0, 11, "already in use"),
        (0, 12, "Give this column a name"),
        (1, 0, "sample row"),
    ] {
        assert_finding(&findings, row, column, text);
    }

    for missing in 0..8 {
        let mut headers = HEADERS.to_vec();
        let field = headers.remove(missing);
        let mut row = SAMPLE.to_vec();
        row.remove(missing);
        let findings = check(&sheet(&headers, &[&row])).unwrap_err();
        assert_finding(&findings, 0, headers.len(), field);
    }

    let findings = check("").unwrap_err();
    assert_finding(&findings, 0, 0, "sample_label");
    let mut headers = HEADERS;
    headers[1] = "source_taxon";
    let findings = check(&sheet(&headers, &[&SAMPLE])).unwrap_err();
    assert_finding(&findings, 0, headers.len(), "taxon_scientific_name");
}

#[test]
fn requires_positive_finite_decimals_and_nd_pairing_in_both_directions() {
    for invalid in ["", "0", "-0.1", "NaN", "inf", "1e2", "1,5", " 12"] {
        let mut row = SAMPLE;
        row[5] = invalid;
        let findings = check(&sheet(&HEADERS, &[&row])).unwrap_err();
        let message = if invalid.is_empty() {
            "Enter a value"
        } else {
            "positive decimal"
        };
        assert_finding(&findings, 1, 5, message);
    }
    let mut row = SAMPLE;
    row[5] = "ND";
    let findings = check(&sheet(&HEADERS, &[&row])).unwrap_err();
    assert_finding(&findings, 1, 6, "ND");
    assert_finding(&findings, 1, 7, "ND");

    row[6] = "ND";
    row[7] = "ND";
    let checked = check(&sheet(&HEADERS, &[&row])).unwrap();
    assert_eq!(checked.rows[0].amount, Amount::Undetermined);

    row[5] = "1.25";
    let findings = check(&sheet(&HEADERS, &[&row])).unwrap_err();
    assert_finding(&findings, 1, 6, "amount_unit");
    assert_finding(&findings, 1, 7, "measured or estimated");
}

#[test]
fn checks_taxon_identifier_shape_and_pairing_without_a_lookup() {
    let mut row = SAMPLE;
    for invalid in [
        "", "10998", "q10998", "Q0", "Q01", "Q１２", "NA", "ND", "Q1, Q2",
    ] {
        row[2] = invalid;
        let findings = check(&sheet(&HEADERS, &[&row])).unwrap_err();
        let message = if invalid.is_empty() {
            "Enter a value"
        } else {
            "Wikidata"
        };
        assert_finding(&findings, 1, 2, message);
    }
    row[1] = "Solanum tuberosum, Tonna galea";
    row[2] = "Q10998";
    let findings = check(&sheet(&HEADERS, &[&row])).unwrap_err();
    assert_finding(&findings, 1, 2, "same order");

    row[2] = "Q10998, Q1548480";
    let checked = check(&sheet(&HEADERS, &[&row])).unwrap();
    let Taxa::Identified(taxa) = &checked.rows[0].taxa else {
        panic!("Expected both sources to be identified");
    };
    assert_eq!(taxa[1].scientific_name, "Tonna galea");
    assert_eq!(taxa[1].wikidata_qid, "Q1548480");

    for (marker, expected) in [("NA", Taxa::NotApplicable), ("ND", Taxa::Undetermined)] {
        row[1] = marker;
        row[2] = "Q10998";
        let findings = check(&sheet(&HEADERS, &[&row])).unwrap_err();
        assert_finding(&findings, 1, 2, marker);
        row[2] = marker;
        assert_eq!(
            check(&sheet(&HEADERS, &[&row])).unwrap().rows[0].taxa,
            expected
        );
    }
    for invalid in ["", "Solanum tuberosum,", ", Solanum tuberosum"] {
        row[1] = invalid;
        let findings = check(&sheet(&HEADERS, &[&row])).unwrap_err();
        let message = if invalid.is_empty() {
            "Enter a value"
        } else {
            "comma-separated"
        };
        assert_finding(&findings, 1, 1, message);
    }
}

#[test]
fn retains_study_cells_and_infers_types_ignoring_missing_markers() {
    let mut headers = HEADERS.to_vec();
    headers.extend(["replicate", "included", "started", "recorded", "notes"]);
    let mut first = SAMPLE.to_vec();
    first.extend(["1", "true", "2026-12-08", "2026-12-08T15:00:00Z", "NA"]);
    let mut second = SAMPLE.to_vec();
    second[0] = "tube-B";
    second.extend(["ND", "false", "NA", "2026-12-08T15:01:00Z", "ND"]);
    let checked = check(&sheet(&headers, &[&first, &second])).unwrap();
    assert_eq!(
        checked
            .study_columns
            .iter()
            .map(|column| column.cell_type)
            .collect::<Vec<_>>(),
        [
            CellType::Text,
            CellType::Number,
            CellType::Boolean,
            CellType::Date,
            CellType::Timestamp,
            CellType::Missing
        ]
    );
    assert_eq!(checked.rows[1].study_values, second[8..]);
}

#[test]
fn workbench_review_fills_identifiers_in_a_native_checked_sheet() {
    use elmo::editor::{WikidataResolutions, review_export};
    use std::collections::BTreeMap;

    let mut headers = HEADERS.to_vec();
    headers.remove(2);
    let mut row = SAMPLE.to_vec();
    row.remove(2);
    let input = elmo::import::text(&sheet(&headers, &[&row]), Some(b'\t')).unwrap();
    let matches =
        WikidataResolutions::from([("Solanum tuberosum".into(), Ok(vec!["Q10998".into()]))]);
    let verified = review_export(&input, &matches, &BTreeMap::new()).unwrap();
    assert_eq!(verified.qids, ["Q10998"]);
    assert_eq!(
        check(&verified.tsv).unwrap(),
        check(&sheet(&HEADERS, &[&SAMPLE])).unwrap()
    );
}
