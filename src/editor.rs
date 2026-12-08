use crate::sample_sheet;
use crate::sheet::{self, Finding, FindingKind, Sheet};
use std::collections::{BTreeMap, BTreeSet};

/// Exact Wikidata `P225` matches keyed by the trimmed scientific name.
pub type WikidataResolutions = BTreeMap<String, Result<Vec<String>, String>>;

const SCIENTIFIC_NAME: &str = "taxon_scientific_name";
const WIKIDATA_QID: &str = "taxon_wikidata_qid";

fn terms(cell: &str) -> impl Iterator<Item = &str> {
    cell.split(',').map(str::trim)
}

pub fn lookup_terms(sheet: &Sheet) -> BTreeSet<String> {
    sheet
        .first()
        .and_then(|header| header.iter().position(|name| name == SCIENTIFIC_NAME))
        .into_iter()
        .flat_map(|column| sheet.iter().skip(1).filter_map(move |row| row.get(column)))
        .flat_map(|cell| terms(cell))
        .filter(|term| !matches!(*term, "" | "NA" | "ND"))
        .map(str::to_owned)
        .collect()
}

#[derive(Debug, Default)]
pub struct Review {
    pub findings: Vec<Finding>,
    pub wikidata_groups: Vec<TaxonGroup>,
}

#[derive(Debug)]
pub struct TaxonGroup {
    pub term: String,
    /// Sheet row indices, with the first acquisition at index 1.
    pub rows: Vec<usize>,
    pub column: usize,
}

#[derive(Debug)]
pub struct VerifiedSheet {
    pub tsv: String,
    /// Verified QID cells in acquisition order, including `NA` and `ND`.
    pub qids: Vec<String>,
}

enum WikidataMatch<'a> {
    Verified(&'a str),
    Ambiguous,
    MissingName,
    Invalid(String),
    LookupFailure(String),
}

fn match_wikidata<'a>(
    name: &str,
    supplied: Option<&str>,
    resolutions: &'a WikidataResolutions,
    choices: &BTreeMap<String, String>,
) -> WikidataMatch<'a> {
    let candidates = match resolutions.get(name) {
        Some(Ok(candidates)) if !candidates.is_empty() => candidates,
        Some(Ok(_)) => {
            return WikidataMatch::MissingName;
        }
        Some(Err(reason)) => {
            return WikidataMatch::LookupFailure(format!(
                "Could not verify {name} against Wikidata. {reason}"
            ));
        }
        None => return WikidataMatch::LookupFailure(format!("Verify {name} against Wikidata.")),
    };
    if let Some(identifier) = supplied {
        return match candidates.iter().find(|candidate| *candidate == identifier) {
            Some(candidate) => WikidataMatch::Verified(candidate),
            None => WikidataMatch::Invalid(format!(
                "{identifier} does not match the Wikidata P225 name {name}."
            )),
        };
    }
    if let [candidate] = candidates.as_slice() {
        return WikidataMatch::Verified(candidate);
    }
    match choices
        .get(name)
        .and_then(|choice| candidates.iter().find(|candidate| *candidate == choice))
    {
        Some(candidate) => WikidataMatch::Verified(candidate),
        None => WikidataMatch::Ambiguous,
    }
}

#[derive(Default)]
struct Ambiguities<'a>(BTreeMap<&'a str, Vec<usize>>);

impl<'a> Ambiguities<'a> {
    fn record(&mut self, term: &'a str, row: usize) {
        let rows = self.0.entry(term).or_default();
        if rows.last() != Some(&row) {
            rows.push(row);
        }
    }

    fn groups(self, column: usize) -> Vec<TaxonGroup> {
        self.0
            .into_iter()
            .map(|(term, rows)| TaxonGroup {
                term: term.to_owned(),
                rows,
                column,
            })
            .collect()
    }
}

/// Header positions of the taxon columns in a validated sheet.
#[derive(Clone, Copy)]
struct TaxonColumns {
    source: usize,
    qid: Option<usize>,
}

impl TaxonColumns {
    /// Column that carries QID findings, the scientific name column when the sheet has no QID column.
    fn qid_or_source(self) -> usize {
        self.qid.unwrap_or(self.source)
    }
}

/// Matches each acquisition's taxa against Wikidata and collects what blocks the export.
struct QidVerifier<'a> {
    columns: TaxonColumns,
    wikidata: &'a WikidataResolutions,
    choices: &'a BTreeMap<String, String>,
    ambiguous: Ambiguities<'a>,
    failed_names: BTreeSet<&'a str>,
    findings: Vec<Finding>,
}

impl<'a> QidVerifier<'a> {
    fn new(
        columns: TaxonColumns,
        wikidata: &'a WikidataResolutions,
        choices: &'a BTreeMap<String, String>,
    ) -> Self {
        Self {
            columns,
            wikidata,
            choices,
            ambiguous: Ambiguities::default(),
            failed_names: BTreeSet::new(),
            findings: Vec::new(),
        }
    }

    fn report(&mut self, row: usize, column: usize, kind: FindingKind, message: String) {
        self.findings.push(Finding {
            row,
            column,
            kind,
            message,
        });
    }

    /// Whether every row so far verified without findings or ambiguous names.
    fn is_clean(&self) -> bool {
        self.findings.is_empty() && self.ambiguous.0.is_empty()
    }

    /// Returns the verified QIDs of one acquisition row, in the order of its taxa.
    fn verify_row(&mut self, number: usize, row: &'a [String]) -> Vec<&'a str> {
        let mut supplied_qids = self
            .columns
            .qid
            .map(|column| row[column].trim())
            .filter(|cell| !cell.is_empty())
            .map(terms);
        let mut qids = Vec::new();
        let mut missing_qid = false;
        for term in terms(&row[self.columns.source]) {
            let expected_qid = supplied_qids.as_mut().and_then(Iterator::next);
            missing_qid |= supplied_qids.is_some() && expected_qid.is_none();
            if !missing_qid {
                self.verify_term(number, term, expected_qid, &mut qids);
            }
        }
        if missing_qid {
            self.report(
                number,
                self.columns.qid_or_source(),
                FindingKind::Error,
                "Provide one Wikidata QID for each taxon, in the same order.".into(),
            );
        } else if supplied_qids
            .as_mut()
            .is_some_and(|tokens| tokens.next().is_some())
        {
            self.report(
                number,
                self.columns.qid_or_source(),
                FindingKind::Error,
                "There are more Wikidata QIDs than names. Keep the two lists in the same order."
                    .into(),
            );
        }
        qids
    }

    /// Appends the QID of one taxon to `qids`, or records why it cannot be verified.
    fn verify_term(
        &mut self,
        number: usize,
        term: &'a str,
        expected_qid: Option<&str>,
        qids: &mut Vec<&'a str>,
    ) {
        if matches!(term, "NA" | "ND") {
            if expected_qid.is_some_and(|value| value != term) {
                self.report(
                    number,
                    self.columns.qid_or_source(),
                    FindingKind::Error,
                    format!("Use {term} in the Wikidata QID cell."),
                );
            }
            qids.push(term);
            return;
        }
        if self.failed_names.contains(term) {
            return;
        }
        let source = self.columns.source;
        match match_wikidata(term, expected_qid, self.wikidata, self.choices) {
            WikidataMatch::Verified(identifier) => qids.push(identifier),
            WikidataMatch::Ambiguous => self.ambiguous.record(term, number),
            WikidataMatch::MissingName => {
                self.failed_names.insert(term);
                self.report(
                    number,
                    source,
                    FindingKind::Spelling {
                        entered: term.into(),
                        search: term.into(),
                    },
                    format!("No exact Wikidata taxon name matches {term}."),
                );
            }
            WikidataMatch::LookupFailure(message) => {
                self.failed_names.insert(term);
                self.report(number, source, FindingKind::Warning, message);
            }
            WikidataMatch::Invalid(message) => {
                self.report(
                    number,
                    self.columns.qid_or_source(),
                    FindingKind::Error,
                    message,
                );
            }
        }
    }

    fn into_review(self) -> Review {
        Review {
            findings: self.findings,
            wikidata_groups: self.ambiguous.groups(self.columns.source),
        }
    }
}

/// Writes the header record, appending a QID column when the sheet has none.
fn write_header(output: &mut csv::Writer<Vec<u8>>, header: &[String], qid_column: Option<usize>) {
    output
        .write_record(
            header
                .iter()
                .map(String::as_str)
                .chain(qid_column.is_none().then_some(WIKIDATA_QID)),
        )
        .expect("writing to memory");
}

/// Writes an acquisition record with its verified QID cell in place or appended.
fn write_row(
    output: &mut csv::Writer<Vec<u8>>,
    row: &[String],
    qid_column: Option<usize>,
    qids: &str,
) {
    let fields = row.iter().enumerate().map(|(column, cell)| {
        if Some(column) == qid_column {
            qids
        } else {
            cell.as_str()
        }
    });
    output
        .write_record(fields.chain(qid_column.is_none().then_some(qids)))
        .expect("writing to memory");
}

pub(crate) fn draft_findings(input: &Sheet, text_columns: &[bool]) -> Vec<Finding> {
    if input
        .first()
        .is_some_and(|header| sample_sheet::is_sample_header(header))
    {
        sample_sheet::validate_draft(input)
    } else {
        sheet::validate_with_text_columns(input, text_columns)
    }
}

/// Build a canonical export snapshot without rewriting the researcher's input.
///
/// # Errors
///
/// Returns cell findings and unresolved taxon groups when verification is incomplete.
pub fn review_export(
    input: &Sheet,
    wikidata: &WikidataResolutions,
    choices: &BTreeMap<String, String>,
) -> Result<VerifiedSheet, Review> {
    review_export_with_text_columns(input, wikidata, choices, &[])
}

/// Builds a verified export using positional text declarations for acquisition sheets.
/// Reimporting the TSV requires reapplying any declarations.
///
/// # Errors
///
/// Returns cell findings and unresolved taxon groups when verification is incomplete.
///
/// # Panics
///
/// Panics if a sheet that passed validation lacks a `taxon_scientific_name` header or the
/// in-memory TSV writer fails, neither of which happens for valid input.
pub fn review_export_with_text_columns(
    input: &Sheet,
    wikidata: &WikidataResolutions,
    choices: &BTreeMap<String, String>,
    text_columns: &[bool],
) -> Result<VerifiedSheet, Review> {
    let findings = draft_findings(input, text_columns);
    if !findings.is_empty() {
        return Err(Review {
            findings,
            ..Review::default()
        });
    }
    let header = &input[0];
    let columns = TaxonColumns {
        source: header
            .iter()
            .position(|name| name == SCIENTIFIC_NAME)
            .expect("validated header"),
        qid: header.iter().position(|name| name == WIKIDATA_QID),
    };
    let mut output = csv::WriterBuilder::new()
        .delimiter(b'\t')
        .from_writer(Vec::new());
    write_header(&mut output, header, columns.qid);
    let mut verifier = QidVerifier::new(columns, wikidata, choices);
    let mut verified_cells = Vec::new();
    for (number, row) in input.iter().enumerate().skip(1) {
        let qids = verifier.verify_row(number, row);
        if verifier.is_clean() {
            let qids = qids.join(", ");
            write_row(&mut output, row, columns.qid, &qids);
            verified_cells.push(qids);
        }
    }
    let review = verifier.into_review();
    if !review.findings.is_empty() || !review.wikidata_groups.is_empty() {
        return Err(review);
    }
    Ok(VerifiedSheet {
        tsv: String::from_utf8(output.into_inner().expect("writing to memory"))
            .expect("UTF-8 input"),
        qids: verified_cells,
    })
}

#[cfg(target_arch = "wasm32")]
/// Replaces matching comma-separated taxa while preserving surrounding whitespace.
pub(crate) fn replace_name(cell: &str, entered: &str, chosen: &str) -> Option<String> {
    let mut replacement = String::new();
    let mut copied = 0;
    let mut offset = 0;
    for token in cell.split(',') {
        if !entered.is_empty() && token.trim() == entered {
            let start = offset + token.len() - token.trim_start().len();
            replacement.push_str(&cell[copied..start]);
            replacement.push_str(chosen);
            copied = start + entered.len();
        }
        offset += token.len() + 1;
    }
    (copied != 0).then(|| {
        replacement.push_str(&cell[copied..]);
        replacement
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(rows: &[&[&str]]) -> Sheet {
        rows.iter()
            .map(|row| row.iter().map(ToString::to_string).collect())
            .collect()
    }

    #[test]
    fn potato_export_preserves_entered_names_and_study_identifiers() {
        let input = sheet(&[
            &[
                "filename",
                "sample_type",
                "taxon_scientific_name",
                "source_taxon_id",
            ],
            &[
                "one.mzML",
                "sample",
                " Solanum tuberosum , Homo sapiens",
                " study:1 ",
            ],
            &["two.mzML", "sample", "Solanum tuberosum", "field,entry"],
        ]);
        let matches = WikidataResolutions::from([
            ("Solanum tuberosum".into(), Ok(vec!["Q1".into()])),
            ("Homo sapiens".into(), Ok(vec!["Q2".into()])),
        ]);
        let verified = review_export(&input, &matches, &BTreeMap::new()).unwrap();
        assert_eq!(verified.qids, ["Q1, Q2", "Q1"]);
        assert!(
            verified
                .tsv
                .contains("\t Solanum tuberosum , Homo sapiens\t study:1 \tQ1, Q2\n")
        );
        assert!(
            verified
                .tsv
                .ends_with("\tSolanum tuberosum\tfield,entry\tQ1\n")
        );
    }

    #[test]
    fn text_declarations_apply_to_individual_columns_of_the_open_sheet() {
        let mut input = sheet(&[
            &[
                "filename",
                "sample_type",
                "taxon_scientific_name",
                "id",
                "lot",
            ],
            &["one.mzML", "blank", "NA", " 001 ", "Yes"],
            &["two.mzML", "QC", "ND", "A01", "002"],
        ]);
        let matches = WikidataResolutions::new();
        let choices = BTreeMap::new();
        assert!(review_export(&input, &matches, &choices).is_err());
        let single = [false, false, false, true];
        let review =
            review_export_with_text_columns(&input, &matches, &choices, &single).unwrap_err();
        assert_eq!(review.findings.len(), 1);
        assert_eq!((review.findings[0].row, review.findings[0].column), (1, 4));

        let both = [false, false, false, true, true];
        let verified = review_export_with_text_columns(&input, &matches, &choices, &both).unwrap();
        assert_eq!(
            verified.tsv,
            "filename\tsample_type\ttaxon_scientific_name\tid\tlot\ttaxon_wikidata_qid\none.mzML\tblank\tNA\t 001 \tYes\tNA\ntwo.mzML\tQC\tND\tA01\t002\tND\n"
        );
        assert_eq!(
            sheet::export_with_text_columns(&input, &both).unwrap(),
            "filename\tsample_type\ttaxon_scientific_name\tid\tlot\none.mzML\tblank\tNA\t 001 \tYes\ntwo.mzML\tQC\tND\tA01\t002\n"
        );
        input[2][3].clear();
        let review =
            review_export_with_text_columns(&input, &matches, &choices, &both).unwrap_err();
        assert_eq!((review.findings[0].row, review.findings[0].column), (2, 3));
    }

    #[test]
    fn review_export_pairs_taxa_and_preserves_control_meaning_and_extra_columns() {
        let input = sheet(&[
            &["filename", "sample_type", "taxon_scientific_name", "batch"],
            &["animal.mzML", "sample", "Tonna galea, Homo sapiens", "A"],
            &["solvent.mzXML", "blank", "NA", "A"],
            &["pool.mzML", "QC", "ND", "A"],
        ]);
        let wikidata = WikidataResolutions::from([
            ("Tonna galea".into(), Ok(vec!["Q11".into()])),
            ("Homo sapiens".into(), Ok(vec!["Q22".into()])),
        ]);
        let output = review_export(&input, &wikidata, &BTreeMap::new()).unwrap();
        assert_eq!(output.qids, ["Q11, Q22", "NA", "ND"]);
        assert_eq!(
            output.tsv,
            "filename\tsample_type\ttaxon_scientific_name\tbatch\ttaxon_wikidata_qid\nanimal.mzML\tsample\tTonna galea, Homo sapiens\tA\tQ11, Q22\nsolvent.mzXML\tblank\tNA\tA\tNA\npool.mzML\tQC\tND\tA\tND\n"
        );
    }

    #[test]
    fn groups_repeated_names_once_and_preserves_supplied_choices() {
        let sheet = sheet(&[
            &[
                "filename",
                "taxon_wikidata_qid",
                "sample_type",
                "taxon_scientific_name",
            ],
            &["one.mzML", "", "sample", "Potato, Potato"],
            &["two.mzML", "", "sample", "Potato"],
            &["three.mzML", "Q1", "sample", "Potato"],
            &["pool.mzML", "", "QC", "ND"],
        ]);
        let wikidata =
            WikidataResolutions::from([("Potato".into(), Ok(vec!["Q1".into(), "Q2".into()]))]);
        for choices in [
            BTreeMap::new(),
            BTreeMap::from([("Potato".into(), "Q3".into())]),
        ] {
            let review = review_export(&sheet, &wikidata, &choices).unwrap_err();
            assert_eq!(review.findings, Vec::<Finding>::new());
            let [group] = review.wikidata_groups.as_slice() else {
                panic!("expected one homonym group")
            };
            assert_eq!(
                (&*group.term, group.column, group.rows.as_slice()),
                ("Potato", 3, &[1, 2][..])
            );
        }
        let choices = BTreeMap::from([("Potato".into(), "Q2".into())]);
        let verified = review_export(&sheet, &wikidata, &choices).unwrap();
        assert_eq!(verified.qids, ["Q2, Q2", "Q2", "Q1", "ND"]);
        assert_eq!(
            verified.tsv,
            "filename\ttaxon_wikidata_qid\tsample_type\ttaxon_scientific_name\none.mzML\tQ2, Q2\tsample\tPotato, Potato\ntwo.mzML\tQ2\tsample\tPotato\nthree.mzML\tQ1\tsample\tPotato\npool.mzML\tND\tQC\tND\n"
        );
    }

    #[test]
    fn supplied_qids_must_match_each_exact_name_in_order() {
        let mut sheet = sheet(&[
            &[
                "filename",
                "sample_type",
                "taxon_scientific_name",
                "source_taxon_id",
                "taxon_wikidata_qid",
            ],
            &["one.mzML", "sample", "First, Second", "A, B", "Q1, Q2"],
        ]);
        let wikidata = WikidataResolutions::from([
            ("First".into(), Ok(vec!["Q1".into()])),
            ("Second".into(), Ok(vec!["Q2".into()])),
        ]);
        let choices = BTreeMap::from([("First".into(), "Q1".into())]);
        assert_eq!(
            review_export(&sheet, &wikidata, &choices).unwrap().qids,
            ["Q1, Q2"]
        );
        for supplied in ["Q2, Q1", "Q1", "Q1, Q2, Q1"] {
            sheet[1][4] = supplied.into();
            let review = review_export(&sheet, &wikidata, &choices).unwrap_err();
            assert_ne!(review.findings, Vec::<Finding>::new());
            assert!(
                review
                    .findings
                    .iter()
                    .all(|finding| (finding.row, finding.column) == (1, 4))
            );
        }
    }

    #[test]
    fn unmatched_name_offers_spelling_help_but_network_failure_does_not() {
        let input = sheet(&[
            &["filename", "sample_type", "taxon_scientific_name"],
            &["snail.mzML", "sample", "Tonna galear"],
        ]);
        for (response, expected) in [
            (
                Ok(Vec::new()),
                FindingKind::Spelling {
                    entered: "Tonna galear".into(),
                    search: "Tonna galear".into(),
                },
            ),
            (Err("offline".into()), FindingKind::Warning),
        ] {
            let review = review_export(
                &input,
                &WikidataResolutions::from([("Tonna galear".into(), response)]),
                &BTreeMap::default(),
            )
            .unwrap_err();
            assert_eq!(review.findings[0].kind, expected);
        }
    }

    #[test]
    fn unresolved_wikidata_results_block_export() {
        let sheet = sheet(&[
            &["filename", "sample_type", "taxon_scientific_name"],
            &["one.mzML", "sample", "Alias"],
            &["two.mzML", "sample", "Alias"],
        ]);
        for response in [None, Some(Ok(Vec::new())), Some(Err("offline".into()))] {
            let wikidata = response
                .into_iter()
                .map(|response| ("Alias".into(), response))
                .collect();
            let review = review_export(&sheet, &wikidata, &BTreeMap::new()).unwrap_err();
            let [finding] = review.findings.as_slice() else {
                panic!("expected one lookup finding")
            };
            assert_eq!((finding.row, finding.column), (1, 2));
            assert!(finding.message.contains("Alias"));
        }
    }
}
