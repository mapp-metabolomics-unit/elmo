const MAX_BYTES: usize = 160;

pub(crate) fn query(term: &str) -> Option<String> {
    if term.len() > MAX_BYTES
        || term.chars().any(|letter| {
            !(letter.is_alphabetic() || letter.is_whitespace() || matches!(letter, '-' | '.' | '×'))
        })
    {
        return None;
    }
    let mut query = String::new();
    for word in term
        .split(|letter: char| !letter.is_alphabetic())
        .filter(|word| !word.is_empty())
    {
        query.push_str(word);
        query.push_str("~ ");
    }
    if query.is_empty() {
        return None;
    }
    query.push_str("haswbstatement:P225");
    Some(query)
}

/// Keeps the genus and first epithet letter for a bounded entity-prefix search.
pub(crate) fn species_prefix(term: &str) -> Option<String> {
    let mut words = term.split_whitespace();
    let genus = words.next()?;
    let initial = words.next()?.chars().next()?;
    (genus.chars().all(char::is_alphabetic) && initial.is_alphabetic())
        .then(|| format!("{genus} {initial}"))
}

/// Scores nearby P225 spellings against the lowercased input by character edits.
pub(crate) fn distance(lowercase_term: &str, name: &str) -> Option<usize> {
    if name.is_empty() || name.len() > MAX_BYTES {
        return None;
    }
    let letters: Vec<_> = lowercase_term.chars().collect();
    let mut costs: Vec<_> = (0..=letters.len()).collect();
    for (position, letter) in name.chars().flat_map(char::to_lowercase).enumerate() {
        let mut diagonal = costs[0];
        costs[0] = position + 1;
        for (column, &target) in letters.iter().enumerate() {
            let upper = costs[column + 1];
            costs[column + 1] =
                (diagonal + usize::from(letter != target)).min(1 + upper.min(costs[column]));
            diagonal = upper;
        }
    }
    let cost = costs[letters.len()];
    (cost <= (letters.len() / 4).clamp(1, 4)).then_some(cost)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_epithet_typo_can_recover_from_a_genus_prefix() {
        assert_eq!(
            species_prefix("Erythroxylum caca").as_deref(),
            Some("Erythroxylum c")
        );
        assert_eq!(distance("erythroxylum caca", "Erythroxylum coca"), Some(1));
        assert_eq!(
            distance("erythroxylum caca", "Erythroxylum cambodianum"),
            None
        );
        assert_eq!(species_prefix("Erythroxylum"), None);
    }

    #[test]
    fn finds_typo_without_offering_unrelated_statement_names() {
        assert_eq!(
            query("Tonna galear").as_deref(),
            Some("Tonna~ galear~ haswbstatement:P225")
        );
        assert_eq!(distance("tonna galear", "Tonna galea"), Some(1));
        assert_eq!(distance("tonna galear", "Tonna dolium"), None);
        assert!(query("Tonna | insource:/./").is_none());
        assert!(query("").is_none());
    }
}
