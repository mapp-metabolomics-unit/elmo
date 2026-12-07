use crate::sheet::Sheet;

pub(crate) struct Undo {
    pub column: usize,
    pub cells: Vec<(usize, String)>,
}

impl Undo {
    pub fn restore(self, sheet: &mut Sheet) {
        for (row, previous) in self.cells {
            sheet[row][self.column] = previous;
        }
    }
}

pub(crate) fn count(sheet: &Sheet, column: usize, current: &str) -> usize {
    sheet
        .iter()
        .skip(1)
        .filter(|row| row.get(column).is_some_and(|cell| cell == current))
        .count()
}

pub(crate) fn replace(
    sheet: &mut Sheet,
    column: usize,
    current: &str,
    replacement: &str,
) -> Option<Undo> {
    if replacement.trim().is_empty() || current == replacement {
        return None;
    }
    let mut cells = Vec::new();
    for (number, row) in sheet.iter_mut().enumerate().skip(1) {
        if let Some(cell) = row.get_mut(column)
            && cell == current
        {
            cells.push((number, core::mem::replace(cell, replacement.into())));
        }
    }
    (!cells.is_empty()).then_some(Undo { column, cells })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_scope_and_undo_agree_across_pages() {
        let mut sheet = vec![vec!["filename".into(), "batch".into(), "comment".into()]];
        for index in 0..48 {
            sheet.push(vec![
                format!("{index}.mzML"),
                ["B1", "B10", "b1", " B1"][index % 4].into(),
                "B1".into(),
            ]);
        }
        sheet.push(vec!["missing.mzML".into()]);
        let original = sheet.clone();
        assert_eq!(count(&sheet, 1, "B1"), 12);
        let undo = replace(&mut sheet, 1, "B1", "Batch one").unwrap();
        for (index, row) in sheet.iter().enumerate().skip(1).take(48) {
            assert_eq!(
                row[1],
                if (index - 1) % 4 == 0 {
                    "Batch one"
                } else {
                    &original[index][1]
                }
            );
            assert_eq!(row[2], "B1");
        }
        undo.restore(&mut sheet);
        assert_eq!(sheet, original);
        for replacement in ["", " ", "B1"] {
            assert!(replace(&mut sheet, 1, "B1", replacement).is_none());
        }
        assert!(replace(&mut sheet, 1, "unseen", "value").is_none());
        assert_eq!(sheet, original);
    }
}
