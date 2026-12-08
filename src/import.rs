use std::io::Cursor;

use calamine::{Reader, Xlsx};

/// Reports the format or worksheet coordinate that prevented an import.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("Cannot read delimited text: {0}")]
    Text(#[from] csv::Error),
    #[error("Cannot read workbook: {0}")]
    Workbook(#[from] calamine::XlsxError),
    #[error("Worksheet coordinate exceeds the supported range: {0}")]
    Coordinate(#[from] core::num::TryFromIntError),
}

fn paste_delimiter(input: &str) -> u8 {
    let mut quoted = false;
    let mut field_start = true;
    let mut comma = false;
    let mut bytes = input.bytes().peekable();
    while let Some(byte) = bytes.next() {
        if quoted {
            if byte == b'"' && bytes.next_if_eq(&b'"').is_none() {
                quoted = false;
            }
        } else {
            match byte {
                b'\t' => return b'\t',
                b',' => comma = true,
                b'\r' | b'\n' if comma => break,
                b'"' if field_start => quoted = true,
                _ => {}
            }
            field_start = matches!(byte, b',' | b'\r' | b'\n');
        }
    }
    b','
}

fn migrate_header(rows: &mut [Vec<String>]) {
    if let Some(header) = rows.first_mut()
        && !crate::sample_sheet::is_sample_header(header)
    {
        for name in header.iter_mut().filter(|name| *name == "source_taxon") {
            *name = "taxon_scientific_name".into();
        }
    }
}

/// Reads delimited metadata and normalizes the legacy acquisition taxon header.
///
/// # Errors
///
/// Returns [`ImportError::Text`] when the input is not readable as delimited text.
pub fn text(input: &str, delimiter: Option<u8>) -> Result<Vec<Vec<String>>, ImportError> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut rows = csv::ReaderBuilder::new()
        .delimiter(delimiter.unwrap_or_else(|| paste_delimiter(input)))
        .has_headers(false)
        .flexible(true)
        .from_reader(input.as_bytes())
        .records()
        .map(|record| Ok(record?.iter().map(str::to_owned).collect()))
        .collect::<Result<Vec<_>, ImportError>>()?;
    migrate_header(&mut rows);
    Ok(rows)
}

fn open_workbook(input: &[u8]) -> Result<Xlsx<Cursor<&[u8]>>, calamine::XlsxError> {
    Xlsx::new(Cursor::new(input))
}

/// Lists sheet names in workbook order.
///
/// # Errors
///
/// Returns [`ImportError::Workbook`] when the input is not a readable `XLSX` workbook.
pub fn workbook_names(input: &[u8]) -> Result<Vec<String>, ImportError> {
    Ok(open_workbook(input)?.sheet_names())
}

/// Reads worksheet cells at their original row and column positions.
///
/// # Errors
///
/// Returns [`ImportError::Workbook`] when the workbook or the named worksheet cannot be read,
/// and [`ImportError::Coordinate`] when the worksheet starts beyond the addressable range.
pub fn workbook(input: &[u8], name: &str) -> Result<Vec<Vec<String>>, ImportError> {
    let range = open_workbook(input)?.worksheet_range(name)?;
    let Some((row_offset, column_offset)) = range.start() else {
        return Ok(Vec::new());
    };
    let row_offset = usize::try_from(row_offset)?;
    let column_offset = usize::try_from(column_offset)?;
    let width = column_offset + range.width();
    let mut rows = Vec::with_capacity(row_offset + range.height());
    rows.resize_with(row_offset, || vec![String::new(); width]);
    rows.extend(range.rows().map(|cells| {
        let mut row = Vec::with_capacity(width);
        row.resize_with(column_offset, String::new);
        row.extend(cells.iter().map(ToString::to_string));
        row
    }));
    migrate_header(&mut rows);
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_name_header_migrates_without_losing_data_or_hiding_collisions() {
        let input = "filename\tsource_taxon\tsource_taxon_id\nsample.mzML\tsource_taxon\t7CHZS";
        let rows = text(input, None).unwrap();
        assert_eq!(
            rows[0],
            ["filename", "taxon_scientific_name", "source_taxon_id"]
        );
        assert_eq!(rows[1], ["sample.mzML", "source_taxon", "7CHZS"]);
        let both = text("source_taxon,taxon_scientific_name\nA,B", None).unwrap();
        assert_eq!(both[0], ["taxon_scientific_name", "taxon_scientific_name"]);
        assert_eq!(both[1], ["A", "B"]);
        assert!(
            crate::sheet::validate(&both)
                .iter()
                .any(|finding| finding.message.contains("already in use"))
        );
    }

    #[test]
    fn paste_preserves_quoted_separators_and_ragged_rows() {
        let input = "\u{feff}\"name\talias\",id,\r\n\"two\r\nlines\",\"a\"\"b\"\r\n";
        let rows = text(input, None).unwrap();
        assert_eq!(rows[0], ["name\talias", "id", ""]);
        assert_eq!(rows[1], ["two\r\nlines", "a\"b"]);
        assert_eq!(rows.len(), 2);
        assert_eq!(text("\"a,b\"\tc\t", None).unwrap()[0], ["a,b", "c", ""]);
        assert_eq!(text("a,b\tc", Some(b',')).unwrap()[0], ["a", "b\tc"]);
    }

    #[test]
    fn selected_sheet_retains_original_cell_coordinates() {
        let input = include_bytes!("../tests/fixtures/import-selection.xlsx");
        assert_eq!(workbook_names(input).unwrap(), ["Index", "Samples"]);
        let rows = workbook(input, "Samples").unwrap();
        assert_eq!(rows[0], ["", "", "", ""]);
        assert_eq!(rows[1], ["", "sample", "", "42"]);
        assert!(workbook(input, "Missing").is_err());
    }
}
