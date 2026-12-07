use crate::sheet::Sheet;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Composite {
    pub column: usize,
    pub parts: Vec<usize>,
    pub separator: char,
    pub support: usize,
    pub example_row: usize,
}

fn value(row: &[String], column: usize) -> Option<&str> {
    let text = row.get(column)?.as_str();
    let trimmed = text.trim();
    (!trimmed.is_empty()
        && !trimmed.eq_ignore_ascii_case("NA")
        && !trimmed.eq_ignore_ascii_case("ND")
        && !trimmed.eq_ignore_ascii_case("N/A"))
    .then_some(text)
}

const MAX_PARTS: usize = 6;

/// Searches two through six distinct columns joined by one ASCII space or punctuation mark.
/// Sheets over 256 columns or one million rectangular cells are skipped. A target with an
/// informative value over 512 bytes or a search exceeding 100,000 inspections is skipped.
pub(crate) fn detect(sheet: &Sheet) -> Vec<Composite> {
    let Some(headers) = sheet.first() else {
        return Vec::new();
    };
    if headers.len() > 256 || sheet.len().saturating_mul(headers.len()) > 1_000_000 {
        return Vec::new();
    }
    let mut findings = Vec::new();
    for (column, header) in headers.iter().enumerate() {
        if matches!(
            header.as_str(),
            "filename" | "sample_type" | "taxon_scientific_name" | "taxon_wikidata_qid"
        ) {
            continue;
        }
        let mut evidence = Vec::new();
        let mut varied = false;
        for (row, record) in sheet.iter().enumerate().skip(1) {
            let Some(target) = value(record, column) else {
                continue;
            };
            if target.len() > 512
                || !target
                    .bytes()
                    .any(|byte| byte.is_ascii_punctuation() || byte == b' ')
            {
                evidence.clear();
                break;
            }
            varied |= evidence.first().is_some_and(|&(_, first)| first != target);
            evidence.push((row, target));
        }
        if evidence.len() < 3 || !varied {
            continue;
        }
        let (example_row, target) = evidence[0];
        let mut search = Search {
            sheet,
            evidence: &evidence,
            column,
            width: headers.len().min(sheet[example_row].len()),
            remaining: 100_000,
            best: None,
        };
        if search
            .visit(target, None, &mut Vec::with_capacity(MAX_PARTS))
            .is_some()
            && let Some(finding) = search.best
        {
            findings.push(finding);
        }
    }
    findings
}

struct Search<'a> {
    sheet: &'a Sheet,
    evidence: &'a [(usize, &'a str)],
    column: usize,
    width: usize,
    remaining: usize,
    best: Option<Composite>,
}

impl Search<'_> {
    fn visit(
        &mut self,
        suffix: &str,
        separator: Option<char>,
        parts: &mut Vec<usize>,
    ) -> Option<()> {
        let example_row = self.evidence[0].0;
        for column in 0..self.width {
            self.remaining = self.remaining.checked_sub(1)?;
            if column == self.column || parts.contains(&column) {
                continue;
            }
            let Some(part) = value(&self.sheet[example_row], column) else {
                continue;
            };
            let Some(rest) = suffix.strip_prefix(part) else {
                continue;
            };
            parts.push(column);
            if rest.is_empty() {
                if let Some(separator) = separator
                    && self
                        .best
                        .as_ref()
                        .is_none_or(|best| best.parts.len() < parts.len())
                    && self.agrees(parts, separator)?
                {
                    self.best = Some(Composite {
                        column: self.column,
                        parts: parts.clone(),
                        separator,
                        support: self.evidence.len(),
                        example_row,
                    });
                }
            } else if parts.len() < MAX_PARTS {
                let delimiter = rest.chars().next()?;
                if (delimiter.is_ascii_punctuation() || delimiter == ' ')
                    && separator.is_none_or(|known| known == delimiter)
                {
                    self.visit(&rest[1..], Some(delimiter), parts)?;
                }
            }
            parts.pop();
        }
        Some(())
    }

    fn agrees(&mut self, parts: &[usize], separator: char) -> Option<bool> {
        let mut varied = [false; MAX_PARTS];
        let example = &self.sheet[self.evidence[0].0];
        for &(row, mut suffix) in &self.evidence[1..] {
            for (position, &column) in parts.iter().enumerate() {
                self.remaining = self.remaining.checked_sub(1)?;
                let Some(part) = value(&self.sheet[row], column) else {
                    return Some(false);
                };
                if position > 0 {
                    let Some(rest) = suffix.strip_prefix(separator) else {
                        return Some(false);
                    };
                    suffix = rest;
                }
                let Some(rest) = suffix.strip_prefix(part) else {
                    return Some(false);
                };
                suffix = rest;
                varied[position] |= part != example[column];
            }
            if !suffix.is_empty() {
                return Some(false);
            }
        }
        Some(varied.into_iter().filter(|changed| *changed).count() >= 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(lines: &[&str]) -> Sheet {
        lines
            .iter()
            .map(|line| line.split('\t').map(String::from).collect())
            .collect()
    }

    #[test]
    fn reports_the_most_atomic_explanation_with_sample_coordinates() {
        let records = sheet(&[
            "mix\tsoil\tleaf\tvisit\ttreatment",
            "NA",
            "A_X_1\tA\tX\t1\tA_X",
            "B_X_2\tB\tX\t2\tB_X",
            "B_Y_1\tB\tY\t1\tB_Y",
        ]);
        let findings = detect(&records);
        let candidate = findings.iter().find(|finding| finding.column == 0).unwrap();
        assert_eq!(candidate.parts, [1, 2, 3]);
        assert_eq!(
            (
                candidate.separator,
                candidate.support,
                candidate.example_row
            ),
            ('_', 3, 2)
        );
    }

    #[test]
    fn rejects_incomplete_or_contradictory_evidence_even_after_three_matches() {
        for last in ["B+Y\tB", "B+Y\tB\tND", "B+Z\tB\tY", "B-Y\tB\tY"] {
            let records = sheet(&[
                "mix\tfirst\tsecond",
                "A+X\tA\tX",
                "B+X\tB\tX",
                "A+Y\tA\tY",
                last,
            ]);
            assert!(detect(&records).is_empty(), "{last}");
        }
    }

    #[test]
    fn rejects_sparse_unvaried_and_structural_targets() {
        for lines in [
            ["mix\tfirst\tsecond", "A/X\tA\tX", "B/Y\tB\tY", "ND\tB\tY"],
            ["mix\tfirst\tsecond", "A/X\tA\tX", "A/Y\tA\tY", "A/Z\tA\tZ"],
            [
                "filename\tfirst\tsecond",
                "A/X\tA\tX",
                "A/Y\tA\tY",
                "B/Z\tB\tZ",
            ],
            [
                "mix\tfirst\tsecond",
                "A/ND\tA\tND",
                "A/Y\tA\tY",
                "B/Z\tB\tZ",
            ],
        ] {
            assert_eq!(detect(&sheet(&lines)), Vec::<Composite>::new());
        }
    }
}
