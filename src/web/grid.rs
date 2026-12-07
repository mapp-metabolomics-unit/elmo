use std::collections::BTreeMap;

pub(crate) const ZOOMS: [usize; 4] = [75, 100, 125, 150];
pub(crate) const MAX_VIEWPORT: usize = 620;
pub(crate) const MIN_WIDTH: usize = 72;
pub(crate) const MAX_WIDTH: usize = 960;
pub(crate) const QID_WIDTH: usize = 176;
const STRIDE: usize = 8;
const UNIT_PIXELS: usize = 8;
const BODY_UNITS: usize = 34;
const HEADER_UNITS: usize = 24;

/// Approximates monospace cells for common combining marks, East Asian text and emoji.
fn display_units(text: &str, limit: usize) -> usize {
    let mut units = 0;
    for character in text.chars() {
        units += match character {
            '\u{0300}'..='\u{036F}' | '\u{200B}'..='\u{200F}' | '\u{FE00}'..='\u{FE0F}' => 0,
            '\u{1100}'..='\u{115F}'
            | '\u{2E80}'..='\u{A4CF}'
            | '\u{AC00}'..='\u{D7A3}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{FF01}'..='\u{FF60}'
            | '\u{1F300}'..='\u{1FAFF}'
            | '\u{20000}'..='\u{3FFFD}' => 2,
            _ => 1,
        };
        if units >= limit {
            return limit;
        }
    }
    units
}

/// Fits each source column in CSS pixels at 100% zoom, including editable header controls.
pub(crate) fn fitted_widths(sheet: &[Vec<String>]) -> Vec<usize> {
    let Some((header, rows)) = sheet.split_first() else {
        return Vec::new();
    };
    let columns = rows
        .iter()
        .map(Vec::len)
        .max()
        .unwrap_or(0)
        .max(header.len());
    let mut histograms = vec![[0usize; BODY_UNITS + 1]; columns];
    for row in rows {
        for (histogram, value) in histograms.iter_mut().zip(row) {
            if !value.is_empty() {
                histogram[display_units(value, BODY_UNITS)] += 1;
            }
        }
    }
    histograms
        .iter()
        .enumerate()
        .map(|(column, histogram)| {
            // Use the lower 80th percentile so a lone long entry stays clipped.
            let last = histogram.iter().sum::<usize>().saturating_sub(1);
            let mut rank = last - last.div_ceil(5);
            let body = histogram
                .iter()
                .position(|&count| {
                    if rank < count {
                        return true;
                    }
                    rank -= count;
                    false
                })
                .unwrap_or(0);
            let label = header
                .get(column)
                .map_or(0, |value| display_units(value, HEADER_UNITS));
            MIN_WIDTH.max((label * UNIT_PIXELS + 48).max(body * UNIT_PIXELS + 20))
        })
        .collect()
}

pub(crate) fn row_height(zoom: usize) -> usize {
    28 * zoom / 100
}

pub(crate) fn bucket(scroll_top: usize, zoom: usize) -> usize {
    scroll_top / row_height(zoom) / STRIDE * STRIDE
}

pub(crate) fn window(bucket: usize, count: usize, zoom: usize) -> std::ops::Range<usize> {
    let first = bucket.min(count.saturating_sub(1));
    first.saturating_sub(STRIDE)
        ..(first + MAX_VIEWPORT.div_ceil(row_height(zoom)) + 2 * STRIDE).min(count)
}

#[derive(Default)]
pub(crate) struct Filters(BTreeMap<usize, (String, String)>);

impl Filters {
    pub(crate) fn set(&mut self, column: usize, text: String) {
        let needle = text.trim().to_lowercase();
        if needle.is_empty() {
            self.0.remove(&column);
        } else {
            self.0.insert(column, (text, needle));
        }
    }

    pub(crate) fn text(&self, column: usize) -> &str {
        self.0.get(&column).map_or("", |(text, _)| text.as_str())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn retain_columns(&mut self, width: usize) {
        self.0.retain(|&column, _| column < width);
    }

    pub(crate) fn project(
        &self,
        sheet: &[Vec<String>],
        verified: Option<(usize, &[String])>,
        pinned: Option<usize>,
        rows: &mut Vec<usize>,
    ) {
        rows.clear();
        if self.is_empty() {
            rows.extend(1..sheet.len());
            return;
        }
        rows.extend((1..sheet.len()).filter(|&row| {
            Some(row) == pinned
                || self.0.iter().all(|(&column, (_, needle))| {
                    let value = verified
                        .filter(|(index, _)| *index == column)
                        .and_then(|(_, identifiers)| identifiers.get(row - 1))
                        .or_else(|| sheet[row].get(column));
                    value.is_some_and(|value| {
                        if needle.is_ascii() && value.is_ascii() {
                            value
                                .as_bytes()
                                .windows(needle.len())
                                .any(|part| part.eq_ignore_ascii_case(needle.as_bytes()))
                        } else {
                            value.to_lowercase().contains(needle)
                        }
                    })
                })
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitting_sizes_for_typical_values_without_widening_for_a_single_long_note() {
        let mut sheet = [
            ["id", "filename", "note"],
            ["QC", "batch_001_positive.mzML", "ok"],
            ["QC", "batch_002_positive.mzML", "ok"],
            ["QC", "batch_003_positive.mzML", "ok"],
        ]
        .map(|row| row.map(String::from).to_vec());
        let before = fitted_widths(&sheet);
        sheet[3][2] = "atypical observation ".repeat(200);
        let after = fitted_widths(&sheet);
        assert_eq!(after[2], before[2]);
        assert!(after[1] >= after[0] + 80);
    }

    #[test]
    fn fitting_ragged_rows_measures_visible_text_in_unlabelled_columns() {
        let sheet = [
            Vec::new(),
            vec!["é".repeat(12), "e\u{301}".repeat(12), "葉".repeat(12)],
            vec![String::new()],
        ];
        let widths = fitted_widths(&sheet);
        assert_eq!(widths.len(), 3);
        assert_eq!(widths[0], widths[1]);
        assert!(widths[2] > widths[0]);
    }

    #[test]
    fn filtering_verified_identifiers_keeps_source_rows_and_active_edits() {
        let sheet = [
            ["filename", "site"],
            ["a", "soil"],
            ["b", "leaf"],
            ["c", "Soil"],
        ]
        .map(|row| row.map(String::from).to_vec());
        let identifiers = ["Q31", "Q32", "Q32"].map(String::from);
        let mut filters = Filters::default();
        filters.set(1, "OIL".into());
        filters.set(2, "q32".into());
        let mut rows = Vec::new();
        filters.project(&sheet, Some((2, &identifiers)), None, &mut rows);
        assert_eq!(rows, [3]);
        filters.project(&sheet, Some((2, &identifiers)), Some(2), &mut rows);
        assert_eq!(rows, [2, 3]);
    }

    #[test]
    fn unavailable_qid_filter_leaves_other_header_filters_usable() {
        let mut filters = Filters::default();
        filters.set(0, "Forest".into());
        filters.set(2, "Q31".into());
        filters.retain_columns(2);
        assert_eq!(filters.text(0), "Forest");
        assert_eq!(filters.text(2), "");
    }

    #[test]
    fn compact_fit_leaves_control_room_and_preserves_manual_stretch_for_long_values() {
        assert_eq!(fitted_widths(&[]), Vec::<usize>::new());
        let sheet = [
            vec![
                String::new(),
                "taxon_wikidata_qid".into(),
                "head".repeat(250),
            ],
            vec![String::new(), "Q1234".into(), "identifier".repeat(250)],
        ];
        let widths = fitted_widths(&sheet);
        assert_eq!(widths[0], MIN_WIDTH);
        assert!(widths[1] > QID_WIDTH);
        assert!(widths[2] <= 300);
        assert!(MAX_WIDTH >= 2 * widths[2]);
    }

    #[test]
    fn scroll_windows_cover_the_viewport_through_the_last_study_row_at_each_zoom() {
        assert_eq!(ZOOMS.map(row_height), [21, 28, 35, 42]);
        for &zoom in &ZOOMS {
            let height = row_height(zoom);
            for offset in 0..394 * height {
                let window = window(bucket(offset, zoom), 394, zoom);
                let first = offset / height;
                let last = ((offset + MAX_VIEWPORT - 1) / height).min(393);
                assert!(window.contains(&first) && window.contains(&last));
                assert!(window.len() < 64);
            }
        }
    }
}
