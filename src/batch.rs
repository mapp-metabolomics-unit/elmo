use crate::sample_sheet::{UNDETERMINED, amount_companions};
use crate::sheet::Sheet;

pub(crate) struct Undo {
    cells: Vec<(usize, usize, String)>,
    widths: Vec<(usize, usize)>,
}

impl Undo {
    pub fn restore(self, sheet: &mut Sheet) {
        for (row, column, previous) in self.cells {
            sheet[row][column] = previous;
        }
        for (row, width) in self.widths {
            sheet[row].truncate(width);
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
    let companions = amount_companions(sheet.first()?, column, replacement);
    let mut undo = Undo {
        cells: Vec::new(),
        widths: Vec::new(),
    };
    for (number, row) in sheet.iter_mut().enumerate().skip(1) {
        if row.get(column).is_none_or(|cell| cell != current) {
            continue;
        }
        let width = row.len();
        let updates = core::iter::once((column, replacement)).chain(
            companions
                .into_iter()
                .flatten()
                .map(|column| (column, UNDETERMINED)),
        );
        for (column, value) in updates {
            if column >= row.len() {
                row.resize_with(column + 1, String::new);
            }
            if row[column] != value {
                let previous = core::mem::replace(&mut row[column], value.into());
                if column < width {
                    undo.cells.push((number, column, previous));
                }
            }
        }
        if row.len() != width {
            undo.widths.push((number, width));
        }
    }
    (!undo.cells.is_empty()).then_some(undo)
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

    #[test]
    fn replacing_amount_with_nd_updates_and_restores_the_full_amount() {
        let mut sheet = crate::import::text(
            "sample_label\tamount\tamount_basis\tamount_unit\n\
            tube-A\t12.5\testimated\tmg\n\
            tube-B\t7\tmeasured\tg\n\
            tube-C\t12.5",
            Some(b'\t'),
        )
        .unwrap();
        let original = sheet.clone();
        let undo = replace(&mut sheet, 1, "12.5", "ND").unwrap();
        assert_eq!(sheet[1], ["tube-A", "ND", "ND", "ND"]);
        assert_eq!(sheet[2], original[2]);
        assert_eq!(sheet[3], ["tube-C", "ND", "ND", "ND"]);
        undo.restore(&mut sheet);
        assert_eq!(sheet, original);
    }
}
