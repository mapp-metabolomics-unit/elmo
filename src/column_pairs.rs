use crate::column_types::{CellType, classify};
use crate::sheet::Sheet;

/// Text added on the same end of the longer column in every differing row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Affix {
    pub column: usize,
    pub prefix: bool,
    pub text: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Pair {
    pub left: usize,
    pub right: usize,
    /// Rows with identical populated values.
    pub exact: usize,
    /// All rows except those sharing the same missing value.
    pub compared: usize,
    pub affix: Option<Affix>,
}

fn cell(row: &[String], column: usize) -> &str {
    row.get(column).map_or("", String::as_str)
}

fn missing(value: &str) -> bool {
    classify(value, true) == CellType::Missing
}

/// Compares the displayed values, treating an absent cell as an empty cell.
pub(crate) fn differs(row: &[String], left: usize, right: usize) -> bool {
    cell(row, left) != cell(row, right)
}

/// Reports pairs with at least three jointly populated rows, in column order.
/// Exact agreement requires at least 80% of compared rows and two distinct matching values.
/// A uniform affix requires two distinct underlying values across the aligned rows.
pub(crate) fn detect(sheet: &Sheet) -> Vec<Pair> {
    let mut pairs = Vec::new();
    let Some((headers, rows)) = sheet.split_first() else {
        return pairs;
    };
    if rows.len() < 3 {
        return pairs;
    }
    let columns: Vec<_> = (0..headers.len())
        .filter(|&column| {
            rows.iter()
                .filter(|row| !missing(cell(row, column)))
                .nth(2)
                .is_some()
        })
        .collect();
    for (index, &left) in columns.iter().enumerate() {
        for &right in &columns[index + 1..] {
            if let Some(pair) = compare(rows, left, right) {
                pairs.push(pair);
            }
        }
    }
    pairs
}

#[derive(Clone, Copy, Default)]
struct Evidence<'sheet> {
    first: Option<&'sheet str>,
    varied: bool,
}

impl<'sheet> Evidence<'sheet> {
    fn observe(&mut self, value: &'sheet str) {
        if !self.varied {
            self.varied = *self.first.get_or_insert(value) != value;
        }
    }
}

fn compare(rows: &[Vec<String>], left: usize, right: usize) -> Option<Pair> {
    let mut exact = 0;
    let mut compared = 0;
    let mut matches = Evidence::default();
    let mut affix = None;
    for (index, row) in rows.iter().enumerate() {
        let left_value = cell(row, left);
        let right_value = cell(row, right);
        if left_value == right_value {
            if missing(left_value) {
                continue;
            }
            exact += 1;
            matches.observe(left_value);
        } else {
            if exact == compared {
                let (longer, shorter) = if left_value.len() > right_value.len() {
                    (left, right)
                } else {
                    (right, left)
                };
                affix = uniform_affix(&rows[index..], longer, shorter, matches);
            }
            if affix.is_none() && compared - exact + 1 > rows.len() / 5 {
                return None;
            }
        }
        compared += 1;
    }
    (compared >= 3 && (affix.is_some() || (matches.varied && compared - exact <= compared / 5)))
        .then_some(Pair {
            left,
            right,
            exact,
            compared,
            affix,
        })
}

/// Tests both ends because a repetitive value can initially fit either.
fn uniform_affix<'sheet>(
    rows: &'sheet [Vec<String>],
    longer: usize,
    shorter: usize,
    mut bases: Evidence<'sheet>,
) -> Option<Affix> {
    let (first, rest) = rows.split_first()?;
    let extended = cell(first, longer);
    let base = cell(first, shorter);
    if missing(base) || missing(extended) {
        return None;
    }
    let mut prefix = extended.strip_suffix(base);
    let mut suffix = extended.strip_prefix(base);
    bases.observe(base);
    for row in rest {
        if prefix.is_none() && suffix.is_none() {
            return None;
        }
        let base = cell(row, shorter);
        let extended = cell(row, longer);
        if base == extended {
            if !missing(base) {
                bases.observe(base);
            }
            continue;
        }
        if missing(base) || missing(extended) {
            return None;
        }
        bases.observe(base);
        prefix = prefix.filter(|text| extended.strip_prefix(*text) == Some(base));
        suffix = suffix.filter(|text| extended.strip_suffix(*text) == Some(base));
    }
    let text = prefix.or(suffix)?;
    bases.varied.then(|| Affix {
        column: longer,
        prefix: prefix.is_some(),
        text: text.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet<const WIDTH: usize>(rows: &[[&str; WIDTH]]) -> Sheet {
        rows.iter()
            .map(|row| row.iter().map(|value| (*value).to_owned()).collect())
            .collect()
    }

    #[test]
    fn finds_every_duplicate_across_reserved_and_arbitrary_headers() {
        let input = sheet(&[
            ["sample_id", "unrelated", "measurement", "filename"],
            ["17", "red", "17", "17"],
            ["23", "blue", "23", "23"],
            ["17", "gold", "17", "17"],
        ]);
        let pairs = detect(&input);
        let summaries: Vec<_> = pairs
            .iter()
            .map(|pair| {
                (
                    pair.left,
                    pair.right,
                    pair.exact,
                    pair.compared,
                    &pair.affix,
                )
            })
            .collect();
        assert_eq!(
            summaries,
            [
                (0, 2, 3, 3, &None),
                (0, 3, 3, 3, &None),
                (2, 3, 3, 3, &None)
            ]
        );
    }

    #[test]
    fn threshold_counts_marker_disagreements_and_ragged_rows() {
        let mut input = sheet(&[
            ["group", "label"],
            ["red", "red"],
            ["blue", "blue"],
            ["red", "red"],
            ["blue", "blue"],
            ["ND", "NA"],
            ["NA", "NA"],
            ["ND", "ND"],
            ["", ""],
        ]);
        input.push(vec![String::new()]);
        let pairs = detect(&input);
        assert_eq!(
            pairs,
            [Pair {
                left: 0,
                right: 1,
                exact: 4,
                compared: 5,
                affix: None,
            }]
        );
        assert!(differs(&input[5], 0, 1));
        assert!(!differs(input.last().unwrap(), 0, 1));
        input.push(vec!["red".into()]);
        assert!(differs(input.last().unwrap(), 0, 1));
        assert_eq!(detect(&input), Vec::<Pair>::new());
    }

    #[test]
    fn needs_repeated_alignment_across_distinct_informative_values() {
        for rows in [
            vec![["one", "one"], ["two", "two"]],
            vec![["NA", "NA"], ["ND", "ND"], ["", ""], ["42", "42"]],
            vec![["yes", "yes"]; 8],
            vec![
                ["yes", "yes"],
                ["yes", "yes"],
                ["yes", "yes"],
                ["yes", "yes"],
                ["no", "yes"],
            ],
            vec![["A", "1"], ["B", "2"], ["C", "3"], ["D", "4"]],
            vec![["ID", "id"], ["Foo ", "Foo"], [" Bar", "Bar"]],
        ] {
            let mut input = sheet(&[["left", "right"]]);
            input.extend(sheet(&rows));
            assert!(detect(&input).is_empty(), "{input:?}");
        }
    }

    #[test]
    fn identifies_the_longer_column_and_consistent_end_in_either_order() {
        for prefix in [false, true] {
            for longer in [0, 1] {
                let mut input = sheet(&[["renamed", "anything"]]);
                for base in ["a", "β", "c"] {
                    let extended = if prefix {
                        format!("Ré_{base}")
                    } else {
                        format!("{base}Ré_")
                    };
                    let mut row = vec![base.to_owned(), base.to_owned()];
                    row[longer] = extended;
                    input.push(row);
                }
                let pairs = detect(&input);
                assert_eq!(
                    pairs,
                    [Pair {
                        left: 0,
                        right: 1,
                        exact: 0,
                        compared: 3,
                        affix: Some(Affix {
                            column: longer,
                            prefix,
                            text: "Ré_".to_owned()
                        }),
                    }]
                );
                input.push(vec!["NA".into(), "ND".into()]);
                assert_eq!(detect(&input), Vec::<Pair>::new());
                input.pop();
                input.push(vec!["only one value".into()]);
                assert_eq!(detect(&input), Vec::<Pair>::new());
            }
        }
    }

    #[test]
    fn summarizes_sparse_identifier_prefixes_without_losing_disagreements() {
        let mut input = sheet(&[["mapp_sample_id", "sample_id"]]);
        for number in 0..394 {
            let identifier = format!("sample_{number}");
            let other = if number < 351 {
                identifier.clone()
            } else {
                format!("operator_{identifier}")
            };
            input.push(vec![identifier, other]);
        }
        assert_eq!(
            detect(&input),
            [Pair {
                left: 0,
                right: 1,
                exact: 351,
                compared: 394,
                affix: Some(Affix {
                    column: 1,
                    prefix: true,
                    text: "operator_".into()
                }),
            }]
        );
        input[394][1] = "sample_393_operator".into();
        assert_eq!(
            detect(&input),
            [Pair {
                left: 0,
                right: 1,
                exact: 351,
                compared: 394,
                affix: None,
            }]
        );
    }

    #[test]
    fn keeps_an_ambiguous_end_until_differences_disambiguate_it() {
        let mut input = sheet(&[
            ["short", "long"],
            ["aba", "ababa"],
            ["color", "colorba"],
            ["number", "numberba"],
        ]);
        assert_eq!(
            detect(&input)[0].affix,
            Some(Affix {
                column: 1,
                prefix: false,
                text: "ba".into(),
            })
        );
        input[3].swap(0, 1);
        assert_eq!(detect(&input), Vec::<Pair>::new());
    }

    #[test]
    fn uniform_changes_need_distinct_bases_and_three_populated_rows() {
        let mut input = sheet(&[
            ["left", "right"],
            ["a", "pre_a"],
            ["a", "pre_a"],
            ["a", "pre_a"],
        ]);
        assert_eq!(detect(&input), Vec::<Pair>::new());
        input[2] = vec!["b".into(), "pre_b".into()];
        input[3] = vec!["ND".into(), "ND".into()];
        assert_eq!(detect(&input), Vec::<Pair>::new());
    }

    #[test]
    fn retains_all_pairs_when_a_wide_sheet_has_many_duplicate_columns() {
        let mut input = vec![(0..38).map(|column| format!("field_{column}")).collect()];
        for number in 0..394 {
            input.push(vec![number.to_string(); 38]);
        }
        let pairs = detect(&input);
        assert_eq!(pairs.len(), 703);
        assert!(pairs.windows(2).all(|adjacent| {
            (adjacent[0].left, adjacent[0].right) < (adjacent[1].left, adjacent[1].right)
        }));
        assert!(pairs.iter().all(|pair| pair.left < pair.right
            && pair.right < 38
            && pair.exact == 394
            && pair.compared == 394
            && pair.affix.is_none()));
    }
}
