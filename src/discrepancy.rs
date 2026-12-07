use crate::sheet::Sheet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Discrepancy {
    pub column: usize,
    pub row: usize,
    pub observed: String,
    pub candidate: String,
    pub occurrences: usize,
    pub candidate_count: usize,
}

struct Spelling<'sheet> {
    word: &'sheet str,
    first_row: usize,
    count: usize,
}

/// Reports grouped spelling suggestions in column order, then first occurrence order.
pub(crate) fn detect(sheet: &Sheet) -> Vec<Discrepancy> {
    let mut findings = Vec::new();
    let Some(headers) = sheet.first() else {
        return findings;
    };
    'columns: for (column, header) in headers.iter().enumerate() {
        if protected_header(header) {
            continue;
        }
        let mut spellings: Vec<Spelling<'_>> = Vec::new();
        let mut populated = 0;
        for (row, cells) in sheet.iter().enumerate().skip(1) {
            let Some(word) = cells.get(column).map(String::as_str) else {
                continue;
            };
            let trimmed = word.trim();
            if trimmed.is_empty()
                || trimmed.eq_ignore_ascii_case("NA")
                || trimmed.eq_ignore_ascii_case("ND")
            {
                continue;
            }
            if !category_word(word) {
                continue 'columns;
            }
            populated += 1;
            if let Some(spelling) = spellings.iter_mut().find(|spelling| spelling.word == word) {
                spelling.count += 1;
            } else if spellings.len() == 16 {
                continue 'columns;
            } else {
                spellings.push(Spelling {
                    word,
                    first_row: row,
                    count: 1,
                });
            }
        }
        if spellings.len() * 2 > populated {
            continue;
        }
        for observed in &spellings {
            if observed.count > 2 || observed.word.len() < 3 {
                continue;
            }
            let mut candidates = spellings.iter().filter(|candidate| {
                candidate.count >= 5 * observed.count
                    && candidate.word.len() >= 3
                    && one_edit(observed.word.as_bytes(), candidate.word.as_bytes())
            });
            if let Some(candidate) = candidates.next()
                && candidates.next().is_none()
            {
                findings.push(Discrepancy {
                    column,
                    row: observed.first_row,
                    observed: observed.word.into(),
                    candidate: candidate.word.into(),
                    occurrences: observed.count,
                    candidate_count: candidate.count,
                });
            }
        }
    }
    findings
}

fn protected_header(header: &str) -> bool {
    header
        .split(|character: char| !character.is_ascii_alphanumeric())
        .any(|token| {
            if protected_token(token) {
                return true;
            }
            let mut start = 0;
            for (offset, pair) in token.as_bytes().windows(2).enumerate() {
                if pair[0].is_ascii_lowercase() && pair[1].is_ascii_uppercase() {
                    if protected_token(&token[start..=offset]) {
                        return true;
                    }
                    start = offset + 1;
                }
            }
            start != 0 && protected_token(&token[start..])
        })
}

fn protected_token(token: &str) -> bool {
    const PROTECTED: &[&str] = &[
        "filename",
        "file",
        "id",
        "ids",
        "qid",
        "uuid",
        "guid",
        "identifier",
        "identifiers",
        "accession",
        "barcode",
        "code",
        "hash",
        "checksum",
        "digest",
        "md5",
        "sha1",
        "sha256",
        "sha512",
        "notes",
        "note",
        "comment",
        "comments",
        "description",
        "text",
        "url",
        "uri",
        "path",
        "sampleid",
        "subjectid",
        "patientid",
        "inchikey",
        "inchi",
        "smiles",
    ];
    PROTECTED
        .iter()
        .any(|protected| token.eq_ignore_ascii_case(protected))
}

fn category_word(word: &str) -> bool {
    (1..=24).contains(&word.len())
        && word.as_bytes()[0].is_ascii_alphabetic()
        && word.as_bytes()[1..].iter().all(u8::is_ascii_lowercase)
        && !(word.len() >= 8 && word.as_bytes().iter().all(u8::is_ascii_hexdigit))
}

fn one_edit(left: &[u8], right: &[u8]) -> bool {
    let (short, long) = if left.len() <= right.len() {
        (left, right)
    } else {
        (right, left)
    };
    if long.len() - short.len() > 1 {
        return false;
    }
    let common = short
        .iter()
        .zip(long)
        .take_while(|(left, right)| left == right)
        .count();
    if short.len() == long.len() {
        common < short.len() && short[common + 1..] == long[common + 1..]
    } else {
        short[common..] == long[common + 1..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(header: &str, runs: &[(&str, usize)]) -> crate::sheet::Sheet {
        let mut sheet = vec![vec![header.to_owned()]];
        for &(value, count) in runs {
            sheet.extend((0..count).map(|_| vec![value.to_owned()]));
        }
        sheet
    }

    #[test]
    fn groups_rare_spelling_at_its_first_source_row() {
        let mut sheet = column(
            "attribute",
            &[("NA", 1), ("yess", 1), ("yes", 10), ("no", 1), ("yess", 1)],
        );
        for record in &mut sheet {
            record.insert(0, String::new());
        }
        assert_eq!(
            detect(&sheet),
            vec![Discrepancy {
                row: 2,
                column: 1,
                observed: "yess".into(),
                candidate: "yes".into(),
                occurrences: 2,
                candidate_count: 10,
            }]
        );
    }

    #[test]
    fn skips_identifier_fields_even_when_values_look_like_words() {
        for header in [
            "filename",
            "ATTRIBUTE_study_id",
            "batchID",
            "sampleBarcode",
            "InChIKey",
            "row_hash",
            "notes",
            "description",
        ] {
            let sheet = column(header, &[("rose", 12), ("rosa", 1)]);
            assert!(detect(&sheet).is_empty(), "{header}");
        }
    }

    #[test]
    fn skips_encoded_numeric_hash_and_free_text_columns() {
        for (common, rare) in [
            ("A0001", "A0002"),
            ("1.01", "1.02"),
            ("case_one", "case_on"),
            ("deadbeef", "deadbeee"),
            ("ABC", "ABD"),
            ("dry leaf", "dry leef"),
        ] {
            assert!(
                detect(&column("value", &[(common, 12), (rare, 1)])).is_empty(),
                "{common}"
            );
        }
    }

    #[test]
    fn withholds_suggestions_without_decisive_frequency_evidence() {
        for runs in [
            &[("pink", 5), ("pint", 4)][..],
            &[("pink", 30), ("pint", 3)],
            &[("pink", 9), ("pint", 2)],
            &[("pink", 7), ("pint", 7), ("ping", 1)],
            &[("an", 12), ("and", 1)],
        ] {
            assert!(detect(&column("colour", runs)).is_empty(), "{runs:?}");
        }
    }

    #[test]
    fn ignores_missing_cells_and_handles_internal_edits() {
        for observed in ["gren", "greeen", "greet"] {
            let mut sheet = column(
                "colour",
                &[("green", 5), ("", 2), ("nd", 1), (" NA ", 1), (observed, 1)],
            );
            sheet.insert(1, vec![]);
            let findings = detect(&sheet);
            assert_eq!(findings.len(), 1, "{observed}");
            assert_eq!(findings[0].candidate, "green");
            assert_eq!(findings[0].observed, observed);
            assert_eq!(findings[0].row, 11);
        }
    }

    #[test]
    fn suppresses_many_distinct_values_even_with_a_close_neighbor() {
        let mut sheet = column("label", &[("rose", 32), ("rosa", 1)]);
        for suffix in 'a'..='o' {
            sheet.push(vec![format!("plant{suffix}")]);
        }
        assert_eq!(detect(&sheet), Vec::<Discrepancy>::new());
        let sheet = column(
            "label",
            &[
                ("rose", 5),
                ("rosa", 1),
                ("north", 1),
                ("south", 1),
                ("east", 1),
            ],
        );
        assert_eq!(detect(&sheet), Vec::<Discrepancy>::new());
    }
}
