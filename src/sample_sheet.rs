//! Validation and typed data for a submission with one row per tube.

use crate::column_types::{CellType, classify, mixed_column_type};
use crate::import::{self, ImportError};
use crate::sheet::{Errors, Finding, Sheet, validate_headers, validate_taxa};
use crate::vocabulary::{VocabularyEntry, amount_units, materials, sample_forms};
use core::str::FromStr;
use std::collections::HashSet;

#[derive(Debug, PartialEq)]
pub struct SampleSheet {
    pub study_columns: Vec<StudyColumn>,
    pub rows: Vec<SampleRow>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct StudyColumn {
    pub header: String,
    pub cell_type: CellType,
}

#[derive(Debug, PartialEq)]
pub struct SampleRow {
    pub label: String,
    pub taxa: Taxa,
    pub material: &'static VocabularyEntry,
    pub sample_form: &'static VocabularyEntry,
    pub amount: Amount,
    /// Cell values in the order of [`SampleSheet::study_columns`].
    pub study_values: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Taxa {
    NotApplicable,
    Undetermined,
    Identified(Vec<Taxon>),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Taxon {
    pub scientific_name: String,
    pub wikidata_qid: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Amount {
    Undetermined,
    Quantified {
        value: f64,
        unit: &'static VocabularyEntry,
        basis: AmountBasis,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmountBasis {
    Measured,
    Estimated,
}

impl AmountBasis {
    /// The corresponding value in the `amount_basis` cell.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Measured => "measured",
            Self::Estimated => "estimated",
        }
    }
}

#[derive(Clone, Copy, Debug, thiserror::Error)]
#[error("Choose measured or estimated for amount_basis.")]
pub struct InvalidAmountBasis;

impl FromStr for AmountBasis {
    type Err = InvalidAmountBasis;

    fn from_str(label: &str) -> Result<Self, Self::Err> {
        [Self::Measured, Self::Estimated]
            .into_iter()
            .find(|basis| basis.label() == label)
            .ok_or(InvalidAmountBasis)
    }
}

pub(crate) const HEADERS: [&str; 8] = [
    "sample_label",
    "taxon_scientific_name",
    "taxon_wikidata_qid",
    "material",
    "sample_form",
    "amount",
    "amount_unit",
    "amount_basis",
];
pub(crate) const UNDETERMINED: &str = "ND";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Field(usize);

impl Field {
    pub(crate) const LABEL: Self = Self(0);
    const NAME: Self = Self(1);
    const QID: Self = Self(2);
    pub(crate) const MATERIAL: Self = Self(3);
    pub(crate) const FORM: Self = Self(4);
    pub(crate) const AMOUNT: Self = Self(5);
    pub(crate) const UNIT: Self = Self(6);
    pub(crate) const BASIS: Self = Self(7);

    pub(crate) fn from_header(header: &str) -> Option<Self> {
        HEADERS.iter().position(|&name| name == header).map(Self)
    }

    pub(crate) fn name(self) -> &'static str {
        HEADERS[self.0]
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn choices(
        self,
        amount_is_nd: bool,
    ) -> Option<impl Iterator<Item = &'static str> + Clone> {
        const BASES: &[&str] = &[
            AmountBasis::Measured.label(),
            AmountBasis::Estimated.label(),
        ];
        let (entries, literals): (&[VocabularyEntry], &[&str]) = match self {
            Self::MATERIAL => (materials(), &[]),
            Self::FORM => (sample_forms(), &[]),
            Self::UNIT | Self::BASIS if amount_is_nd => (&[], &[UNDETERMINED]),
            Self::UNIT => (amount_units(), &[]),
            Self::BASIS => (&[], BASES),
            _ => return None,
        };
        Some(
            entries
                .iter()
                .map(|entry| entry.label)
                .chain(literals.iter().copied()),
        )
    }
}

pub(crate) fn is_sample_header(headers: &[String]) -> bool {
    headers
        .first()
        .is_some_and(|first| first == Field::LABEL.name())
}

/// Finds the companion fields to update when an edit sets a sample amount to `ND`.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn amount_companions(
    headers: &[String],
    column: usize,
    value: &str,
) -> [Option<usize>; 2] {
    if value == UNDETERMINED
        && is_sample_header(headers)
        && headers
            .get(column)
            .is_some_and(|header| header == Field::AMOUNT.name())
    {
        [Field::UNIT, Field::BASIS]
            .map(|field| headers.iter().position(|header| header == field.name()))
    } else {
        [None; 2]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Identifiers {
    Required,
    Generate,
}

struct Columns([Option<usize>; HEADERS.len()]);

impl Columns {
    fn get(&self, field: Field) -> Option<usize> {
        self.0[field.0]
    }

    fn required(&self, field: Field) -> usize {
        self.get(field).expect("checked sample column")
    }
}

struct Layout {
    columns: Columns,
    study: Vec<(usize, CellType)>,
}

struct SampleValues {
    material: &'static VocabularyEntry,
    form: &'static VocabularyEntry,
    amount: Amount,
}

/// Checks a UTF-8 sample TSV and returns its typed rows without contacting Wikidata.
/// The QID check covers syntax, order and missing markers. It cannot confirm a name match.
///
/// # Errors
///
/// Returns findings with zero-based row and column coordinates, counting the header as row zero.
pub fn check(input: &str) -> Result<SampleSheet, Vec<Finding>> {
    let sheet = import::text(input, Some(b'\t')).map_err(|error| {
        let row = match &error {
            ImportError::Text(source) => source
                .position()
                .and_then(|position| usize::try_from(position.record()).ok()),
            _ => None,
        };
        let mut errors = Errors::default();
        errors.report(row.unwrap_or_default(), 0, error.to_string());
        errors.0
    })?;
    let mut samples = Vec::with_capacity(sheet.len().saturating_sub(1));
    let layout = inspect(&sheet, Identifiers::Required, |values| samples.push(values))?;
    Ok(checked_sheet(sheet, layout, samples))
}

/// Checks an editable sample sheet before the browser resolves its Wikidata identifiers.
pub(crate) fn validate_draft(sheet: &Sheet) -> Vec<Finding> {
    inspect(sheet, Identifiers::Generate, |_| {})
        .err()
        .unwrap_or_default()
}

fn inspect(
    sheet: &Sheet,
    identifiers: Identifiers,
    mut checked: impl FnMut(SampleValues),
) -> Result<Layout, Vec<Finding>> {
    let mut errors = Errors::default();
    let Some(headers) = sheet.first() else {
        errors.report(0, 0, "Add a header row starting with sample_label.".into());
        return Err(errors.0);
    };
    let columns = check_headers(headers, identifiers, &mut errors);
    if sheet.len() == 1 {
        errors.report(1, 0, "Add at least one sample row.".into());
    }
    let mut labels = HashSet::new();
    for (number, cells) in sheet.iter().enumerate().skip(1) {
        if cells.len() != headers.len() {
            errors.report(
                number,
                cells.len().min(headers.len()),
                format!(
                    "Expected {} cells for this header row, found {}.",
                    headers.len(),
                    cells.len()
                ),
            );
        }
        for (column, cell) in cells.iter().take(headers.len()).enumerate() {
            if cell.trim().is_empty()
                && !(identifiers == Identifiers::Generate
                    && Some(column) == columns.get(Field::QID))
            {
                errors.report(
                    number,
                    column,
                    "Enter a value. Use NA or ND only where allowed.".into(),
                );
            }
        }
        let mut row = RowCheck {
            number,
            cells,
            columns: &columns,
            errors: &mut errors,
        };
        if let Some(values) = row.check(&mut labels) {
            checked(values);
        }
    }
    let study = check_study_columns(sheet, headers, identifiers, &mut errors);
    if errors.0.is_empty() {
        Ok(Layout { columns, study })
    } else {
        Err(errors.0)
    }
}

fn check_headers(headers: &[String], identifiers: Identifiers, errors: &mut Errors) -> Columns {
    validate_headers(headers, Field::LABEL.name(), errors);
    let mut positions = [None; HEADERS.len()];
    for (column, header) in headers.iter().enumerate() {
        if matches!(header.trim(), "filename" | "sample_type") {
            errors.report(
                0,
                column,
                format!("Remove {header:?} from the sample sheet."),
            );
        } else if let Some(field) = Field::from_header(header) {
            positions[field.0].get_or_insert(column);
        }
    }
    for (index, (header, position)) in HEADERS.into_iter().zip(positions).enumerate() {
        if position.is_none()
            && !(identifiers == Identifiers::Generate && Field(index) == Field::QID)
        {
            errors.report(
                0,
                headers.len(),
                format!("Add the required {header} column."),
            );
        }
    }
    Columns(positions)
}

struct RowCheck<'sheet, 'check> {
    number: usize,
    cells: &'sheet [String],
    columns: &'check Columns,
    errors: &'check mut Errors,
}

impl<'sheet> RowCheck<'sheet, '_> {
    fn get(&self, field: Field) -> Option<(usize, &'sheet str)> {
        let column = self.columns.get(field)?;
        let value = self.cells.get(column)?.as_str();
        (!value.trim().is_empty()).then_some((column, value))
    }

    fn report(&mut self, column: usize, message: String) {
        self.errors.report(self.number, column, message);
    }

    fn check(&mut self, labels: &mut HashSet<&'sheet str>) -> Option<SampleValues> {
        if let Some((column, label)) = self.get(Field::LABEL) {
            if label != label.trim() {
                self.report(
                    column,
                    "Remove leading or trailing space from the sample label.".into(),
                );
            } else if !labels.insert(label) {
                self.report(
                    column,
                    format!("The sample label {label:?} is already in use."),
                );
            }
        }
        self.check_taxa();
        let material = self.vocabulary(Field::MATERIAL, materials());
        let form = self.vocabulary(Field::FORM, sample_forms());
        let amount = self.check_amount();
        Some(SampleValues {
            material: material?,
            form: form?,
            amount: amount?,
        })
    }

    fn check_taxa(&mut self) {
        let names = self.get(Field::NAME).map(|(column, name)| {
            validate_taxa(self.number, column, name, self.errors);
            name.trim()
        });
        let Some((column, qids)) = self.get(Field::QID) else {
            return;
        };
        if let Some(marker @ ("NA" | "ND")) = names {
            if qids.trim() != marker {
                self.report(column, format!("Use {marker} in the Wikidata QID cell."));
            }
            return;
        }
        let qids = terms(qids);
        if !qids.clone().all(is_qid) {
            self.report(
                column,
                "Use a Wikidata QID like Q10998 for each taxon.".into(),
            );
        }
        if names.is_some_and(|value| terms(value).count() != qids.count()) {
            self.report(
                column,
                "Provide one Wikidata QID for each taxon, in the same order.".into(),
            );
        }
    }

    fn vocabulary(
        &mut self,
        field: Field,
        entries: &'static [VocabularyEntry],
    ) -> Option<&'static VocabularyEntry> {
        let (column, value) = self.get(field)?;
        if let Some(entry) = entries.iter().find(|entry| entry.label == value) {
            return Some(entry);
        }
        let labels = if field == Field::MATERIAL {
            closest_labels(value, entries)
        } else {
            entries
                .iter()
                .map(|entry| entry.label)
                .collect::<Vec<_>>()
                .join(", ")
        };
        self.report(column, format!("Unknown {} label {value:?}. Choose from the vocabulary. Suggested labels are {labels}.", field.name()));
        None
    }

    fn check_amount(&mut self) -> Option<Amount> {
        let amount = self.get(Field::AMOUNT);
        if amount.is_some_and(|(_, value)| value == UNDETERMINED) {
            for field in [Field::UNIT, Field::BASIS] {
                if let Some((column, value)) = self.get(field)
                    && value != UNDETERMINED
                {
                    self.report(
                        column,
                        format!("Use ND for {} when amount is ND.", field.name()),
                    );
                }
            }
            return Some(Amount::Undetermined);
        }
        let value = amount.and_then(|(column, cell)| {
            let value = positive_decimal(cell);
            if value.is_none() {
                self.report(column, "Enter a positive decimal amount or ND.".into());
            }
            value
        });
        let unit = self.vocabulary(Field::UNIT, amount_units());
        let basis =
            self.get(Field::BASIS)
                .and_then(|(column, cell)| match cell.parse::<AmountBasis>() {
                    Ok(basis) => Some(basis),
                    Err(error) => {
                        self.report(column, error.to_string());
                        None
                    }
                });
        Some(Amount::Quantified {
            value: value?,
            unit: unit?,
            basis: basis?,
        })
    }
}

fn terms(cell: &str) -> impl Iterator<Item = &str> + Clone {
    cell.split(',').map(str::trim)
}

fn is_qid(value: &str) -> bool {
    matches!(value.as_bytes(), [b'Q', b'1'..=b'9', rest @ ..] if rest.iter().all(u8::is_ascii_digit))
}

fn positive_decimal(cell: &str) -> Option<f64> {
    if !cell
        .strip_prefix('+')
        .unwrap_or(cell)
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        return None;
    }
    cell.parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value > 0.0)
}

fn closest_labels(value: &str, entries: &[VocabularyEntry]) -> String {
    let value = value.trim().to_lowercase();
    let mut costs = Vec::new();
    let mut scored = entries
        .iter()
        .map(|entry| {
            let label = entry.label;
            let length = label.chars().count();
            costs.clear();
            costs.extend(0..=length);
            for (index, entered) in value.chars().enumerate() {
                let mut diagonal = costs[0];
                costs[0] = index + 1;
                for (offset, candidate) in label.chars().enumerate() {
                    let column = offset + 1;
                    let upper = costs[column];
                    costs[column] = (diagonal + usize::from(entered != candidate))
                        .min(1 + upper.min(costs[offset]));
                    diagonal = upper;
                }
            }
            (costs[length], label)
        })
        .collect::<Vec<_>>();
    scored.sort_unstable();
    scored
        .into_iter()
        .take(3)
        .map(|(_, label)| label)
        .collect::<Vec<_>>()
        .join(", ")
}

fn check_study_columns(
    sheet: &Sheet,
    headers: &[String],
    identifiers: Identifiers,
    errors: &mut Errors,
) -> Vec<(usize, CellType)> {
    let mut study = Vec::new();
    for (column, header) in headers.iter().enumerate() {
        if Field::from_header(header).is_some()
            || matches!(header.trim(), "filename" | "sample_type")
        {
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
                            "{header} expects {}. This cell is {}.",
                            expected.label(),
                            actual.label()
                        ),
                    );
                }
            }
        } else if identifiers == Identifiers::Required {
            let cell_type = cells
                .map(|(_, cell)| classify(cell, false))
                .find(|&kind| kind != CellType::Missing)
                .unwrap_or(CellType::Missing);
            study.push((column, cell_type));
        }
    }
    study
}

fn checked_sheet(sheet: Sheet, layout: Layout, samples: Vec<SampleValues>) -> SampleSheet {
    let mut records = sheet.into_iter();
    let mut headers = records.next().expect("checked sample header");
    let study_columns = layout
        .study
        .iter()
        .map(|&(column, cell_type)| StudyColumn {
            header: core::mem::take(&mut headers[column]),
            cell_type,
        })
        .collect();
    let columns = layout.columns;
    let label = columns.required(Field::LABEL);
    let name = columns.required(Field::NAME);
    let qid = columns.required(Field::QID);
    let rows = records
        .zip(samples)
        .map(|(mut cells, values)| {
            let names = cells[name].trim();
            let taxa = match names {
                "NA" => Taxa::NotApplicable,
                "ND" => Taxa::Undetermined,
                names => Taxa::Identified(
                    terms(names)
                        .zip(terms(&cells[qid]))
                        .map(|(name, identifier)| Taxon {
                            scientific_name: name.to_owned(),
                            wikidata_qid: identifier.to_owned(),
                        })
                        .collect(),
                ),
            };
            SampleRow {
                label: core::mem::take(&mut cells[label]),
                taxa,
                material: values.material,
                sample_form: values.form,
                amount: values.amount,
                study_values: layout
                    .study
                    .iter()
                    .map(|&(column, _)| core::mem::take(&mut cells[column]))
                    .collect(),
            }
        })
        .collect();
    SampleSheet {
        study_columns,
        rows,
    }
}
