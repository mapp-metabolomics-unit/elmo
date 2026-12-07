/// A study cell's type, determined without changing its contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellType {
    Number,
    Boolean,
    Date,
    Timestamp,
    Text,
    Missing,
}

impl CellType {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Number => "Number",
            Self::Boolean => "Boolean",
            Self::Date => "Date",
            Self::Timestamp => "Timestamp",
            Self::Text => "Text",
            Self::Missing => "Missing",
        }
    }

    #[must_use]
    pub fn class(self) -> &'static str {
        match self {
            Self::Number => "type-number",
            Self::Boolean => "type-boolean",
            Self::Date => "type-date",
            Self::Timestamp => "type-datetime",
            Self::Text => "type-text",
            Self::Missing => "type-missing",
        }
    }
}

/// Classifies a whole cell after trimming surrounding whitespace.
pub fn classify(value: &str, text_column: bool) -> CellType {
    let value = value.trim();
    if matches!(value, "" | "NA" | "ND") {
        CellType::Missing
    } else if text_column {
        CellType::Text
    } else if value.parse::<f64>().is_ok_and(f64::is_finite) {
        CellType::Number
    } else if ["true", "false", "yes", "no"]
        .iter()
        .any(|literal| value.eq_ignore_ascii_case(literal))
    {
        CellType::Boolean
    } else if value.as_bytes().get(4) == Some(&b'-') && value.as_bytes().get(7) == Some(&b'-') {
        if value.len() == 10
            && value.bytes().filter(u8::is_ascii_digit).count() == 8
            && value.parse::<chrono::NaiveDate>().is_ok()
        {
            CellType::Date
        } else if matches!(value.as_bytes().get(10), Some(b'T' | b't'))
            && chrono::DateTime::parse_from_rfc3339(value).is_ok()
        {
            CellType::Timestamp
        } else {
            CellType::Text
        }
    } else {
        CellType::Text
    }
}

/// Study fields have no reserved validation rules.
#[must_use]
pub fn is_study_field(name: &str) -> bool {
    !matches!(
        name,
        "filename" | "sample_type" | "taxon_scientific_name" | "taxon_wikidata_qid"
    )
}

/// Returns the expected type when the column mixes non-missing types.
/// The most frequent specific type wins. Ties favor numbers, booleans, dates, then timestamps.
pub(crate) fn mixed_column_type<'a>(values: impl Iterator<Item = &'a str>) -> Option<CellType> {
    let mut numbers = 0;
    let mut booleans = 0;
    let mut dates = 0;
    let mut timestamps = 0;
    let mut present = 0_usize;
    for value in values {
        match classify(value, false) {
            CellType::Number => numbers += 1,
            CellType::Boolean => booleans += 1,
            CellType::Date => dates += 1,
            CellType::Timestamp => timestamps += 1,
            CellType::Text => (),
            CellType::Missing => continue,
        }
        present += 1;
    }
    let mut expected = (numbers, CellType::Number);
    for candidate in [
        (booleans, CellType::Boolean),
        (dates, CellType::Date),
        (timestamps, CellType::Timestamp),
    ] {
        if candidate.0 > expected.0 {
            expected = candidate;
        }
    }
    (expected.0 > 0 && expected.0 < present).then_some(expected.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_whole_numbers_booleans_calendar_dates_and_zoned_timestamps() {
        for (label, class, values) in [
            (
                "Number",
                "type-number",
                &[" +1.5e-2 ", "-3", "001", ".75"][..],
            ),
            ("Boolean", "type-boolean", &["Yes", "NO", "true", "fAlSe"]),
            ("Date", "type-date", &["2024-02-29"]),
            (
                "Timestamp",
                "type-datetime",
                &["2024-01-05T01:09:11.45-05:30", "2024-02-29T11:59:00Z"],
            ),
            ("Missing", "type-missing", &["NA", " ND ", "", " \n"]),
            (
                "Text",
                "type-text",
                &[
                    "5n",
                    "NaN",
                    "inf",
                    "1e900",
                    "0x01",
                    "1e",
                    "3 mg",
                    "2025-02-29",
                    "2024-2-29",
                    "2024- 2-29",
                    "+024-02-29",
                    "2024-01-05T23:30:00",
                    "yesterday",
                ],
            ),
        ] {
            for value in values {
                let kind = classify(value, false);
                assert_eq!((kind.label(), kind.class()), (label, class), "{value:?}");
                assert_eq!(
                    classify(value, true).label(),
                    if label == "Missing" {
                        "Missing"
                    } else {
                        "Text"
                    }
                );
            }
        }
    }
}
