use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
enum LookupError {
    #[error("Wikidata returned an unexpected result column.")]
    UnexpectedColumn,
    #[error("Wikidata returned an invalid item identifier.")]
    InvalidItem,
    #[cfg(target_arch = "wasm32")]
    #[error("Wikidata returned HTTP {0}.")]
    Http(u16),
    #[cfg(target_arch = "wasm32")]
    #[error("Wikidata request failed ({0}).")]
    Request(#[from] gloo_net::Error),
}

#[derive(Deserialize)]
struct QueryResponse {
    head: Head,
    results: Results,
}

#[derive(Deserialize)]
struct Head {
    vars: Vec<String>,
}

#[derive(Deserialize)]
struct Results {
    bindings: Vec<Binding>,
}

#[derive(Deserialize)]
struct Binding {
    item: Term,
}

#[derive(Deserialize)]
struct Term {
    #[serde(rename = "type")]
    kind: String,
    value: String,
}

impl QueryResponse {
    fn identifiers(self) -> Result<Vec<String>, LookupError> {
        const ENTITY_PREFIX: &str = "http://www.wikidata.org/entity/";
        if self.head.vars != ["item"] {
            return Err(LookupError::UnexpectedColumn);
        }
        let mut identifiers = Vec::with_capacity(self.results.bindings.len());
        for binding in self.results.bindings {
            let Term { kind, mut value } = binding.item;
            let digits = value
                .strip_prefix(ENTITY_PREFIX)
                .and_then(|identifier| identifier.strip_prefix('Q'));
            if kind != "uri"
                || !digits.is_some_and(|digits| {
                    matches!(digits.as_bytes().first(), Some(b'1'..=b'9'))
                        && digits.bytes().all(|byte| byte.is_ascii_digit())
                })
            {
                return Err(LookupError::InvalidItem);
            }
            value.drain(..ENTITY_PREFIX.len());
            identifiers.push(value);
        }
        identifiers.sort_unstable_by(|left, right| {
            left.len().cmp(&right.len()).then_with(|| left.cmp(right))
        });
        identifiers.dedup();
        Ok(identifiers)
    }
}

fn query(name: &str) -> String {
    use std::fmt::Write;

    const PREFIX: &str = "SELECT DISTINCT ?item WHERE { ?item wdt:P225 \"";
    const SUFFIX: &str = "\" . FILTER EXISTS { ?item wdt:P31/wdt:P279* wd:Q16521 . } }";
    let mut query = String::with_capacity(PREFIX.len() + name.len() + SUFFIX.len());
    query.push_str(PREFIX);
    for character in name.chars() {
        match character {
            '"' => query.push_str("\\\""),
            '\\' => query.push_str("\\\\"),
            '\t' => query.push_str("\\t"),
            '\n' => query.push_str("\\n"),
            '\r' => query.push_str("\\r"),
            control if control.is_control() => {
                write!(query, "\\u{:04X}", u32::from(control)).expect("writing to a String");
            }
            other => query.push(other),
        }
    }
    query.push_str(SUFFIX);
    query
}

#[cfg(target_arch = "wasm32")]
pub use browser::lookup;

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::{LookupError, QueryResponse, query};
    use futures::future::{Either, select};
    use gloo_net::http::Request;
    use gloo_timers::future::TimeoutFuture;
    use web_sys::{AbortController, AbortSignal};

    struct RequestScope(AbortController);

    impl Drop for RequestScope {
        fn drop(&mut self) {
            self.0.abort();
        }
    }

    async fn fetch(name: &str, signal: &AbortSignal) -> Result<Vec<String>, LookupError> {
        let query = query(name);
        let response = Request::get("https://query.wikidata.org/sparql")
            .query([("format", "json"), ("query", query.as_str())])
            .abort_signal(Some(signal))
            .send()
            .await?;
        if response.status() != 200 {
            return Err(LookupError::Http(response.status()));
        }
        response.json::<QueryResponse>().await?.identifiers()
    }

    /// Finds all taxon item identifiers with an exact truthy Wikidata taxon name.
    ///
    /// # Errors
    /// Returns an explanation if the service cannot supply a complete answer before the deadline.
    pub async fn lookup(name: &str) -> Result<Vec<String>, String> {
        let scope = RequestScope(
            AbortController::new().map_err(|_| "Cannot start Wikidata lookup.".to_owned())?,
        );
        let signal = scope.0.signal();
        let deadline = TimeoutFuture::new(15_000);
        let pending = std::pin::pin!(fetch(name, &signal));
        match select(deadline, pending).await {
            Either::Left(_) => Err("Wikidata lookup timed out.".into()),
            Either::Right((answer, _)) => answer.map_err(|error| error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_name_as_one_sparql_literal() {
        assert_eq!(
            query("A\" } UNION { ?a ?b ?c #\\\t\n\r\u{0}×"),
            "SELECT DISTINCT ?item WHERE { ?item wdt:P225 \"A\\\" } UNION { ?a ?b ?c #\\\\\\t\\n\\r\\u0000×\" . FILTER EXISTS { ?item wdt:P31/wdt:P279* wd:Q16521 . } }"
        );
    }

    #[test]
    fn invalid_binding_does_not_disappear_from_results() {
        for (kind, value) in [
            ("literal", "http://www.wikidata.org/entity/Q1"),
            ("uri", "https://unrelated.example/Q1"),
            ("uri", "http://www.wikidata.org/entity/Q01"),
            ("uri", "http://www.wikidata.org/entity/Q"),
            ("uri", "http://www.wikidata.org/entity/Q0"),
            ("uri", "http://www.wikidata.org/entity/Q1#"),
        ] {
            let response: QueryResponse = serde_json::from_value(serde_json::json!({
                "head": {"vars": ["item"]},
                "results": {"bindings": [
                    {"item": {"type": "uri", "value": "http://www.wikidata.org/entity/Q7"}},
                    {"item": {"type": kind, "value": value}}
                ]}
            }))
            .unwrap();
            assert!(response.identifiers().is_err(), "{kind} {value}");
        }
    }

    #[test]
    fn distinguishes_no_matches_from_missing_or_truncated_results() {
        let empty: QueryResponse =
            serde_json::from_str(r#"{"head":{"vars":["item"]},"results":{"bindings":[]}}"#)
                .unwrap();
        assert_eq!(empty.identifiers().unwrap(), Vec::<String>::new());
        for incomplete in [
            r#"{"head":{"vars":["item"]},"results":{}}"#,
            r#"{"head":{"vars":["item"]},"results":{"bindings":[{}]}}"#,
            r#"{"head":{"vars":["item"]},"results":{"bindings":[]"#,
        ] {
            assert!(serde_json::from_str::<QueryResponse>(incomplete).is_err());
        }
    }

    #[test]
    fn preserves_all_distinct_item_ids() {
        let response: QueryResponse = serde_json::from_value(serde_json::json!({
            "head": {"vars": ["item"]},
            "results": {"bindings": [
                {"item": {"type": "uri", "value": "http://www.wikidata.org/entity/Q10998"}},
                {"item": {"type": "uri", "value": "http://www.wikidata.org/entity/Q7"}},
                {"item": {"type": "uri", "value": "http://www.wikidata.org/entity/Q10998"}}
            ]}
        }))
        .unwrap();
        assert_eq!(response.identifiers().unwrap(), ["Q7", "Q10998"]);
    }
}
