use crate::{column_pairs, sheet::Sheet};

const PAGE_SIZE: usize = 10;

pub(super) struct DifferencePage {
    pub(super) left: usize,
    pub(super) right: usize,
    pub(super) page: usize,
    rows: Vec<usize>,
}

impl DifferencePage {
    pub(super) fn new(sheet: &Sheet, left: usize, right: usize) -> Self {
        let mut differences = Self {
            left,
            right,
            page: 0,
            rows: Vec::new(),
        };
        differences.refresh(sheet);
        differences
    }

    pub(super) fn refresh(&mut self, sheet: &Sheet) {
        self.rows.clear();
        self.rows.extend(
            sheet
                .iter()
                .enumerate()
                .skip(1)
                .filter_map(|(position, row)| {
                    column_pairs::differs(row, self.left, self.right).then_some(position)
                }),
        );
        self.set_page(self.page);
    }

    pub(super) fn set_page(&mut self, page: usize) {
        self.page = page.min(self.page_count().saturating_sub(1));
    }

    pub(super) fn page_count(&self) -> usize {
        self.rows.len().div_ceil(PAGE_SIZE)
    }

    pub(super) fn visible_rows(&self) -> &[usize] {
        self.rows
            .chunks(PAGE_SIZE)
            .nth(self.page)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_page_uses_source_rows_and_recovers_when_an_edit_removes_it() {
        let mut sheet = vec![vec!["left".into(), "right".into()]];
        for index in 1..=22 {
            let value = index.to_string();
            let other = if index % 2 == 0 {
                format!("X_{value}")
            } else {
                value.clone()
            };
            sheet.push(vec![value, other]);
        }
        let mut differences = DifferencePage::new(&sheet, 0, 1);
        differences.set_page(1);
        assert_eq!(differences.visible_rows(), &[22]);

        sheet[22][1] = "22".into();
        differences.refresh(&sheet);
        assert_eq!(differences.page, 0);
        assert_eq!(
            differences.visible_rows(),
            &[2, 4, 6, 8, 10, 12, 14, 16, 18, 20]
        );
    }
}
