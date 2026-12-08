use crate::column_types::{CellType, classify, is_study_field, mixed_column_type};
use std::collections::HashSet;

/// The header record followed by acquisition records, in display order.
pub type Sheet = Vec<Vec<String>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindingKind {
    Error,
    Warning,
    Spelling { entered: String, search: String },
}

/// A cell to correct, using zero-based coordinates including the header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub row: usize,
    pub column: usize,
    pub kind: FindingKind,
    pub message: String,
}

/// Checks a metadata draft, allowing the workbench to fill an empty Wikidata column.
#[must_use]
pub fn validate(sheet: &Sheet) -> Vec<Finding> {
    validate_with_text_columns(sheet, &[])
}

/// Checks an open sheet with text declarations indexed by header position.
/// Study fields without a declaration use type inference.
#[must_use]
pub fn validate_with_text_columns(sheet: &Sheet, text_columns: &[bool]) -> Vec<Finding> {
    validate_cells(sheet, true, text_columns)
}

/// Error findings in the order the checks report them.
#[derive(Default)]
pub(crate) struct Errors(pub(crate) Vec<Finding>);

impl Errors {
    pub(crate) fn report(&mut self, row: usize, column: usize, message: String) {
        self.0.push(Finding {
            row,
            column,
            kind: FindingKind::Error,
            message,
        });
    }
}

/// Header positions of the columns with reserved validation rules.
#[derive(Clone, Copy)]
struct ReservedColumns {
    sample_type: Option<usize>,
    scientific_name: Option<usize>,
    wikidata: Option<usize>,
}

impl ReservedColumns {
    fn locate(headers: &[String]) -> Self {
        let position = |name: &str| headers.iter().position(|header| header == name);
        Self {
            sample_type: position("sample_type"),
            scientific_name: position("taxon_scientific_name"),
            wikidata: position("taxon_wikidata_qid"),
        }
    }
}

fn validate_cells(
    sheet: &Sheet,
    generate_identifiers: bool,
    text_columns: &[bool],
) -> Vec<Finding> {
    let mut errors = Errors::default();
    let Some(headers) = sheet.first() else {
        errors.report(0, 0, "Add a header row starting with filename.".into());
        return errors.0;
    };
    validate_headers(headers, "filename", &mut errors);
    let columns = ReservedColumns::locate(headers);
    for (required, position) in [
        ("sample_type", columns.sample_type),
        ("taxon_scientific_name", columns.scientific_name),
    ] {
        if position.is_none() {
            errors.report(
                0,
                headers.len(),
                format!("Add the required {required} column."),
            );
        }
    }
    if sheet.len() == 1 {
        errors.report(1, 0, "Add at least one acquisition row.".into());
    }
    validate_rows(sheet, headers, columns, generate_identifiers, &mut errors);
    validate_column_types(sheet, headers, text_columns, &mut errors);
    errors.0
}

/// Requires the key field first and a distinct, non-empty name for every column.
pub(crate) fn validate_headers(headers: &[String], first: &str, errors: &mut Errors) {
    if headers.first().map(String::as_str) != Some(first) {
        errors.report(0, 0, format!("Name the first column {first}."));
    }
    let mut header_names = HashSet::new();
    for (column, header) in headers.iter().enumerate() {
        if header.trim().is_empty() {
            errors.report(0, column, "Give this column a name.".into());
        } else if !header_names.insert(header.trim()) {
            errors.report(
                0,
                column,
                format!("The column name {header:?} is already in use."),
            );
        }
    }
}

/// Checks the width of every acquisition row and the cells of the reserved columns.
fn validate_rows(
    sheet: &Sheet,
    headers: &[String],
    columns: ReservedColumns,
    generate_identifiers: bool,
    errors: &mut Errors,
) {
    let mut filenames = HashSet::new();
    for (row, cells) in sheet.iter().enumerate().skip(1) {
        if cells.len() != headers.len() || cells.is_empty() {
            errors.report(
                row,
                cells.len().min(headers.len()),
                format!(
                    "Expected {} cells for this header row, found {}.",
                    headers.len(),
                    cells.len()
                ),
            );
        }
        for (column, cell) in cells.iter().enumerate() {
            if cell.trim().is_empty() {
                if generate_identifiers && Some(column) == columns.wikidata {
                    continue;
                }
                errors.report(row, column, "Enter a value. Use NA for not applicable or ND for not determined where allowed.".into());
            } else if column == 0 {
                validate_filename(row, cell, &mut filenames, errors);
            } else if Some(column) == columns.sample_type
                && !matches!(cell.as_str(), "blank" | "sample" | "QC")
            {
                errors.report(row, column, "Choose blank, sample or QC.".into());
            } else if Some(column) == columns.scientific_name || Some(column) == columns.wikidata {
                validate_taxa(row, column, cell, errors);
            }
        }
    }
}

/// Requires an `mzML` or `mzXML` file with a stem, named by at most one acquisition row.
fn validate_filename<'a>(
    row: usize,
    cell: &'a str,
    filenames: &mut HashSet<&'a str>,
    errors: &mut Errors,
) {
    let basename = cell.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = basename
        .strip_suffix(".mzML")
        .or_else(|| basename.strip_suffix(".mzXML"));
    if stem.is_none_or(|stem| stem.trim().is_empty()) {
        errors.report(
            row,
            0,
            "Enter a filename with a stem and the extension .mzML or .mzXML.".into(),
        );
    }
    if !filenames.insert(cell.trim()) {
        errors.report(
            row,
            0,
            "This filename already has an acquisition row.".into(),
        );
    }
}

/// Requires every comma-separated taxon to be present, with `NA` and `ND` only on their own.
pub(crate) fn validate_taxa(row: usize, column: usize, cell: &str, errors: &mut Errors) {
    let multiple = cell.contains(',');
    for entry in cell.split(',').map(str::trim) {
        if entry.is_empty() {
            errors.report(
                row,
                column,
                "Enter a taxon in each comma-separated position.".into(),
            );
            break;
        }
        if multiple && matches!(entry, "NA" | "ND") {
            errors.report(
                row,
                column,
                "Use NA or ND alone, without additional taxa.".into(),
            );
            break;
        }
    }
}

/// Reports study field cells whose inferred type differs from the rest of their column.
fn validate_column_types(
    sheet: &Sheet,
    headers: &[String],
    text_columns: &[bool],
    errors: &mut Errors,
) {
    for (column, header) in headers.iter().enumerate() {
        if !is_study_field(header) || text_columns.get(column) == Some(&true) {
            continue;
        }
        let cells = sheet
            .iter()
            .enumerate()
            .skip(1)
            .filter_map(|(row, cells)| cells.get(column).map(|cell| (row, cell.as_str())));
        if let Some(expected) = mixed_column_type(cells.clone().map(|(_, cell)| cell)) {
            for (row, cell) in cells {
                let actual = classify(cell, false);
                if actual != CellType::Missing && actual != expected {
                    errors.report(
                        row,
                        column,
                        format!(
                            "{header} expects {}. This cell is {}. Correct the value or declare this column as text.",
                            expected.label(),
                            actual.label()
                        ),
                    );
                }
            }
        }
    }
}

/// Reasons a sheet could not be exported.
#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("Row {row}, column {column}. {message}", row = .0.row + 1, column = .0.column + 1, message = .0.message)]
    InvalidSheet(Finding),
    #[error(transparent)]
    Write(#[from] csv::Error),
    #[error(transparent)]
    Flush(#[from] std::io::Error),
    #[error(transparent)]
    Encoding(#[from] std::string::FromUtf8Error),
}

/// Serializes validated metadata as UTF-8 TSV with LF record endings.
///
/// # Errors
///
/// Returns the first validation finding or a serialization error.
pub fn export(sheet: &Sheet) -> Result<String, ExportError> {
    export_with_text_columns(sheet, &[])
}

/// Serializes the sheet with its open-sheet text declarations. The TSV contains only cell values.
///
/// # Errors
///
/// Returns the first validation finding or a serialization error.
pub fn export_with_text_columns(
    sheet: &Sheet,
    text_columns: &[bool],
) -> Result<String, ExportError> {
    if let Some(finding) = validate_cells(sheet, false, text_columns)
        .into_iter()
        .next()
    {
        return Err(ExportError::InvalidSheet(finding));
    }
    let mut writer = csv::WriterBuilder::new()
        .delimiter(b'\t')
        .from_writer(Vec::new());
    for record in sheet {
        writer.write_record(record)?;
    }
    let bytes = writer
        .into_inner()
        .map_err(csv::IntoInnerError::into_error)?;
    Ok(String::from_utf8(bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(cells: &[&str]) -> Vec<String> {
        cells.iter().map(|cell| (*cell).to_owned()).collect()
    }

    fn example() -> Sheet {
        vec![
            row(&["filename", "sample_type", "taxon_scientific_name", "notes"]),
            row(&["a.mzML", "sample", "Tonna galea", "field notes"]),
            row(&["b.mzXML", "blank", "NA", "NA"]),
            row(&["c.mzML", "QC", "Tonna galea, Tonna perdix", "pooled"]),
            row(&["d.mzML", "sample", "ND", "ND"]),
        ]
    }

    fn study_sheet(values: &[&str]) -> Sheet {
        let mut sheet = vec![row(&[
            "filename",
            "sample_type",
            "taxon_scientific_name",
            "reading",
        ])];
        sheet.extend(
            values
                .iter()
                .enumerate()
                .map(|(index, value)| row(&[&format!("sample{index}.mzML"), "blank", "NA", value])),
        );
        sheet
    }

    #[test]
    fn numeric_evidence_flags_whole_incompatible_cells_in_any_order() {
        for values in [
            ["1", "2", "5", "n", "5n", "ND", "NA"],
            ["5n", "NA", "n", "5", "ND", "2", "1"],
        ] {
            let sheet = study_sheet(&values);
            let findings = validate(&sheet);
            let mut invalid: Vec<_> = findings
                .iter()
                .map(|finding| sheet[finding.row][finding.column].as_str())
                .collect();
            invalid.sort_unstable();
            assert_eq!(invalid, ["5n", "n"]);
            assert!(export(&sheet).is_err());
        }
    }

    #[test]
    fn an_edit_recomputes_the_most_frequent_specific_type_across_control_rows() {
        let mut sheet = study_sheet(&["NA", "ND", "first", "second", "third"]);
        assert_eq!(validate(&sheet), Vec::<Finding>::new());
        sheet[1][3] = "true".into();
        sheet[2][3] = "1".into();
        let invalid_rows = |sheet: &Sheet| {
            let mut rows: Vec<_> = validate(sheet)
                .into_iter()
                .map(|finding| finding.row)
                .collect();
            rows.sort_unstable();
            rows
        };
        assert_eq!(invalid_rows(&sheet), [1, 3, 4, 5]);
        sheet[5][3] = "NO".into();
        assert_eq!(invalid_rows(&sheet), [2, 3, 4]);
        for row in [2, 3, 4] {
            sheet[row][3] = "ND".into();
        }
        assert!(export(&sheet).is_ok());
    }

    #[test]
    fn text_declarations_cannot_bypass_reserved_field_rules() {
        let mut sheet = study_sheet(&["01e6"]);
        sheet[1][1] = "YES".into();
        let findings = validate_with_text_columns(&sheet, &[true; 4]);
        assert_eq!(findings.len(), 1);
        assert_eq!((findings[0].row, findings[0].column), (1, 1));
    }

    fn rejects_at(sheet: &Sheet, row: usize, column: usize) {
        let findings = validate(sheet);
        assert!(
            findings
                .iter()
                .any(|finding| finding.row == row && finding.column == column),
            "{findings:?}"
        );
        assert!(export(sheet).is_err());
    }

    #[test]
    fn accepts_sample_control_and_mixed_sources_without_generated_ids() {
        assert_eq!(validate(&example()), vec![]);
    }

    #[test]
    fn requires_headers_and_at_least_one_data_row() {
        rejects_at(&vec![], 0, 0);
        rejects_at(&vec![vec![], vec![]], 0, 0);
        rejects_at(&vec![example().remove(0)], 1, 0);
    }

    #[test]
    fn requires_named_unique_headers_and_filename_in_first_position() {
        for (column, replacement) in [
            (0, "file"),
            (1, "type"),
            (2, "taxon"),
            (3, "sample_type"),
            (3, " \t"),
        ] {
            let mut sheet = example();
            sheet[0][column] = replacement.into();
            assert_ne!(validate(&sheet), Vec::<Finding>::new());
            assert!(export(&sheet).is_err());
        }
        let mut sheet = example();
        sheet[0].swap(0, 2);
        rejects_at(&sheet, 0, 0);
    }

    #[test]
    fn reports_empty_short_and_overwide_records_without_filling_them() {
        let mut sheet = example();
        sheet[1].clear();
        sheet[2].pop();
        sheet[3].push("surplus".into());
        sheet[4][3] = " \t\n".into();
        for (row, column) in [(1, 0), (2, 3), (3, 4), (4, 3)] {
            rejects_at(&sheet, row, column);
        }
    }

    #[test]
    fn requires_unique_acquisition_filenames_with_stems_and_exact_extensions() {
        for invalid in [
            ".mzML",
            ".mzXML",
            "run.mzml",
            "run.MZXML",
            "run.mzML.gz",
            "run",
            " ",
            "a.mzML",
        ] {
            let mut sheet = example();
            sheet[2][0] = invalid.into();
            rejects_at(&sheet, 2, 0);
        }
    }

    #[test]
    fn sample_types_are_exact_and_case_sensitive() {
        for invalid in ["qc", "Blank", "Sample", "sample ", "NA", "ND", ""] {
            let mut sheet = example();
            sheet[1][1] = invalid.into();
            rejects_at(&sheet, 1, 1);
        }
    }

    #[test]
    fn requires_a_name_per_list_entry_or_one_explicit_sentinel() {
        for invalid in [
            "",
            "  ",
            "NA, Tonna galea",
            "Tonna galea, ND",
            "ND,NA",
            ",Tonna galea",
            "Tonna galea, ",
            "A, ,B",
        ] {
            let mut sheet = example();
            sheet[1][2] = invalid.into();
            rejects_at(&sheet, 1, 2);
        }
    }

    #[test]
    fn round_trips_quoted_tsv_without_changing_project_metadata() {
        let mut sheet = example();
        sheet[1][3] = "a\t\"quoted\"\r\nobservation".into();
        sheet[2][3] = "before\rafter".into();
        let encoded = export(&sheet).expect("valid metadata exports");
        assert!(encoded.starts_with("filename\tsample_type\ttaxon_scientific_name\tnotes\n"));
        assert!(encoded.contains("\"a\t\"\"quoted\"\"\r\nobservation\""));
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(b'\t')
            .has_headers(false)
            .from_reader(encoded.as_bytes());
        let decoded: Sheet = reader
            .records()
            .map(|record| {
                record
                    .expect("valid TSV record")
                    .iter()
                    .map(str::to_owned)
                    .collect()
            })
            .collect();
        assert_eq!(decoded, sheet);
    }

    #[test]
    fn preserves_legacy_identifier_column_as_study_metadata() {
        let mut sheet = example();
        for (record, identifier) in
            sheet
                .iter_mut()
                .zip(["source_taxon_id", "7CHZS", "NA", "7CHZS, ABC", "ND"])
        {
            record.push(identifier.into());
        }
        assert!(
            export(&sheet)
                .expect("valid structure")
                .contains("pooled\t7CHZS, ABC\n")
        );
        sheet[1][4] = "7CHZS, NA".into();
        assert!(export(&sheet).unwrap().contains("field notes\t7CHZS, NA\n"));
    }
}
