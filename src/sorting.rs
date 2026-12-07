use crate::column_types::{CellType, classify};
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    Ascending,
    Descending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sort {
    pub column: usize,
    pub direction: Direction,
}

#[derive(PartialEq, PartialOrd)]
enum Value<'a> {
    Number(f64),
    Boolean(bool),
    Date(&'a str),
    Timestamp(chrono::DateTime<chrono::FixedOffset>),
    Text(&'a str),
}

impl<'a> Value<'a> {
    fn of(raw: &'a str, text_column: bool) -> Option<Self> {
        let value = raw.trim();
        Some(match classify(value, text_column) {
            CellType::Missing => return None,
            CellType::Number => Self::Number(value.parse().ok()?),
            CellType::Boolean => Self::Boolean(
                value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("yes"),
            ),
            CellType::Date => Self::Date(value),
            CellType::Timestamp => {
                Self::Timestamp(chrono::DateTime::parse_from_rfc3339(value).ok()?)
            }
            CellType::Text => Self::Text(raw),
        })
    }
}

impl Sort {
    pub(crate) fn cycle(current: Option<Self>, column: usize) -> Option<Self> {
        let direction = match current.filter(|current| current.column == column) {
            None => Direction::Ascending,
            Some(Self {
                direction: Direction::Ascending,
                ..
            }) => Direction::Descending,
            Some(_) => return None,
        };
        Some(Self { column, direction })
    }

    /// Orders the visible source indices. Equal and missing values retain source order.
    pub(crate) fn apply(
        self,
        sheet: &[Vec<String>],
        verified: Option<(usize, &[String])>,
        text_column: bool,
        rows: &mut [usize],
    ) {
        let identifiers = verified.filter(|(column, _)| *column == self.column);
        let mut keys: Vec<_> = rows
            .iter()
            .map(|&row| {
                let cell = identifiers
                    .and_then(|(_, values)| values.get(row - 1))
                    .or_else(|| sheet[row].get(self.column));
                (row, cell.and_then(|value| Value::of(value, text_column)))
            })
            .collect();
        keys.sort_unstable_by(|(left_row, left), (right_row, right)| {
            let order = match (left, right) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(left), Some(right)) => {
                    // Classification admits only finite numeric values.
                    let order = left.partial_cmp(right).unwrap();
                    match self.direction {
                        Direction::Ascending => order,
                        Direction::Descending => order.reverse(),
                    }
                }
            };
            order.then_with(|| left_row.cmp(right_row))
        });
        for (target, (source, _)) in rows.iter_mut().zip(keys) {
            *target = source;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_and_text_orders_keep_ties_stable_and_missing_last() {
        let sheet = ["measurement", "10", "NA", "2", "02", "-3", "ND"]
            .map(|value| vec![String::from(value)]);
        let ascending = Sort::cycle(None, 0).unwrap();
        let descending = Sort::cycle(Some(ascending), 0).unwrap();
        for (sort, text, expected) in [
            (ascending, false, [5, 3, 4, 1, 2, 6]),
            (descending, false, [1, 3, 4, 5, 2, 6]),
            (ascending, true, [5, 4, 1, 3, 2, 6]),
        ] {
            let mut rows = [1, 2, 3, 4, 5, 6];
            sort.apply(&sheet, None, text, &mut rows);
            assert_eq!(rows, expected);
        }
        assert_eq!(Sort::cycle(Some(descending), 0), None);
        assert_eq!(
            Sort::cycle(Some(descending), 1).unwrap().direction,
            Direction::Ascending
        );
    }

    #[test]
    fn compares_instants_across_offsets_and_verified_values_on_filtered_rows() {
        let sheet = [
            "acquired",
            "2026-09-28T08:00:00+02:00",
            "2026-09-28T07:00:00Z",
            "2026-09-28T01:00:00Z",
        ]
        .map(|value| vec![String::from(value)]);
        let mut rows = [1, 2];
        Sort::cycle(None, 0)
            .unwrap()
            .apply(&sheet, None, false, &mut rows);
        assert_eq!(rows, [1, 2]);
        let identifiers = ["Q9", "Q1", "NA"].map(String::from);
        for column in [0, 1] {
            Sort::cycle(None, column).unwrap().apply(
                &sheet,
                Some((column, &identifiers)),
                true,
                &mut rows,
            );
            assert_eq!(rows, [2, 1]);
        }
    }
}
