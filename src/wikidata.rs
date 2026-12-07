use serde::Deserialize;
use std::collections::BTreeMap;

const RETRY_DELAYS_MS: [u32; 3] = [5_000, 15_000, 40_000];

#[derive(Debug, thiserror::Error)]
pub(crate) enum LookupError {
    #[error("Wikidata returned an unexpected result column.")]
    UnexpectedColumn,
    #[error("Wikidata returned an invalid item identifier.")]
    InvalidItem,
    #[error("Wikidata answered for a name that was not requested.")]
    UnexpectedName,
    #[cfg(target_arch = "wasm32")]
    #[error(
        "Wikidata is limiting requests from this network. Wait a minute, then retry the lookup."
    )]
    Throttled,
    #[cfg(target_arch = "wasm32")]
    #[error("Wikidata returned HTTP {0}.")]
    Http(u16),
    #[cfg(target_arch = "wasm32")]
    #[error("Wikidata did not answer within 15 seconds.")]
    TimedOut,
    #[cfg(target_arch = "wasm32")]
    #[error("Wikidata request failed ({0}).")]
    Request(#[from] gloo_net::Error),
    #[cfg(target_arch = "wasm32")]
    #[error("The browser could not start a Wikidata request.")]
    Setup,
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
    name: Term,
    item: Term,
}

#[derive(Deserialize)]
struct Term {
    #[serde(rename = "type")]
    kind: String,
    value: String,
}

impl QueryResponse {
    /// Groups the item identifiers by requested name, listing unmatched names with no items.
    fn matches(self, names: &[&str]) -> Result<BTreeMap<String, Vec<String>>, LookupError> {
        const ENTITY_PREFIX: &str = "http://www.wikidata.org/entity/";
        if self.head.vars != ["name", "item"] {
            return Err(LookupError::UnexpectedColumn);
        }
        let mut matches: BTreeMap<String, Vec<String>> = names
            .iter()
            .map(|name| ((*name).to_owned(), Vec::new()))
            .collect();
        for binding in self.results.bindings {
            let Some(identifiers) = matches
                .get_mut(&binding.name.value)
                .filter(|_| binding.name.kind == "literal")
            else {
                return Err(LookupError::UnexpectedName);
            };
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
        for identifiers in matches.values_mut() {
            identifiers.sort_unstable_by(|left, right| {
                left.len().cmp(&right.len()).then_with(|| left.cmp(right))
            });
            identifiers.dedup();
        }
        Ok(matches)
    }
}

fn push_literal(query: &mut String, name: &str) {
    use std::fmt::Write;

    query.push('"');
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
    query.push('"');
}

fn query(names: &[&str]) -> String {
    const PREFIX: &str = "SELECT DISTINCT ?name ?item WHERE { VALUES ?name {";
    const SUFFIX: &str =
        " } ?item wdt:P225 ?name . FILTER EXISTS { ?item wdt:P31/wdt:P279* wd:Q16521 . } }";
    let names_length: usize = names.iter().map(|name| name.len() + 3).sum();
    let mut query = String::with_capacity(PREFIX.len() + names_length + SUFFIX.len());
    query.push_str(PREFIX);
    for name in names {
        query.push(' ');
        push_literal(&mut query, name);
    }
    query.push_str(SUFFIX);
    query
}

/// How an attempt to reach Wikidata failed.
#[derive(Clone, Copy, Debug)]
enum Failed {
    /// The request timed out or never received a response.
    WithoutResponse,
    Status(u16),
}

/// Returns the pause before retry number `retry`, counted from zero, or `None` to give up.
fn retry_delay_ms(retry: usize, failed: Failed) -> Option<u32> {
    let transient = match failed {
        Failed::WithoutResponse => true,
        Failed::Status(code) => matches!(code, 429 | 500 | 502 | 503 | 504),
    };
    transient
        .then(|| RETRY_DELAYS_MS.get(retry).copied())
        .flatten()
}

#[cfg(target_arch = "wasm32")]
pub use browser::{API_USER_AGENT, BATCH_SIZE, RETRIES, lookup, retrying, successful};

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::{Failed, LookupError, QueryResponse, RETRY_DELAYS_MS, query, retry_delay_ms};
    use futures::future::{Either, select};
    use gloo_net::http::{Request, Response};
    use gloo_timers::future::TimeoutFuture;
    use std::collections::BTreeMap;
    use web_sys::{AbortController, AbortSignal};

    pub const API_USER_AGENT: &str = concat!(
        "elmo/",
        env!("CARGO_PKG_VERSION"),
        " (",
        env!("CARGO_PKG_REPOSITORY"),
        ")"
    );
    pub const BATCH_SIZE: usize = 50;
    pub const RETRIES: usize = RETRY_DELAYS_MS.len();
    const ATTEMPT_DEADLINE_MS: u32 = 15_000;

    struct RequestScope(AbortController);

    impl Drop for RequestScope {
        fn drop(&mut self) {
            self.0.abort();
        }
    }

    impl LookupError {
        /// Describes a failure worth retrying, as for [`retry_delay_ms`], or `None` when a
        /// repeated request would receive the same answer.
        fn retry_status(&self) -> Option<Failed> {
            match self {
                Self::Throttled => Some(Failed::Status(429)),
                Self::Http(status) => Some(Failed::Status(*status)),
                Self::TimedOut | Self::Request(_) => Some(Failed::WithoutResponse),
                Self::UnexpectedColumn | Self::InvalidItem | Self::UnexpectedName | Self::Setup => {
                    None
                }
            }
        }
    }

    /// Rejects every response but `200 OK`, distinguishing Wikidata's request throttling.
    ///
    /// # Errors
    /// Returns [`LookupError::Throttled`] for HTTP 429 and [`LookupError::Http`] otherwise.
    pub fn successful(response: Response) -> Result<Response, LookupError> {
        match response.status() {
            200 => Ok(response),
            429 => Err(LookupError::Throttled),
            status => Err(LookupError::Http(status)),
        }
    }

    /// Runs `attempt` with a fresh abort signal and a 15 second deadline, retrying transient
    /// failures after the pauses of [`retry_delay_ms`].
    ///
    /// `waiting` receives the pause in whole seconds and the retry number, counted from one,
    /// before each pause. Dropping the returned future aborts the request in flight.
    ///
    /// # Errors
    /// Returns the last failure once it is not transient or the retries are exhausted.
    pub async fn retrying<Answer, Attempt>(
        attempt: impl Fn(AbortSignal) -> Attempt,
        mut waiting: impl FnMut(u32, usize),
    ) -> Result<Answer, LookupError>
    where
        Attempt: Future<Output = Result<Answer, LookupError>>,
    {
        let mut retry = 0;
        loop {
            let scope = RequestScope(AbortController::new().map_err(|_| LookupError::Setup)?);
            let deadline = TimeoutFuture::new(ATTEMPT_DEADLINE_MS);
            let pending = std::pin::pin!(attempt(scope.0.signal()));
            let failure = match select(deadline, pending).await {
                Either::Left(_) => LookupError::TimedOut,
                Either::Right((Ok(answer), _)) => return Ok(answer),
                Either::Right((Err(failure), _)) => failure,
            };
            drop(scope);
            let Some(delay) = failure
                .retry_status()
                .and_then(|failed| retry_delay_ms(retry, failed))
            else {
                return Err(failure);
            };
            retry += 1;
            waiting(delay / 1_000, retry);
            TimeoutFuture::new(delay).await;
        }
    }

    /// Finds the taxon items whose truthy Wikidata taxon name equals each of `names` exactly.
    ///
    /// Unmatched names map to an empty list. `waiting` is called before each retry, as for
    /// [`retrying`].
    ///
    /// # Errors
    /// Returns an explanation when Wikidata gives no complete answer after the retries.
    pub async fn lookup(
        names: &[&str],
        waiting: impl FnMut(u32, usize),
    ) -> Result<BTreeMap<String, Vec<String>>, String> {
        let body = format!("format=json&query={}", urlencoding::encode(&query(names)));
        retrying(
            |signal| {
                let body = body.clone();
                async move {
                    let response = Request::post("https://query.wikidata.org/sparql")
                        .header("Api-User-Agent", API_USER_AGENT)
                        .header("Content-Type", "application/x-www-form-urlencoded")
                        .abort_signal(Some(&signal))
                        .body(body)?
                        .send()
                        .await?;
                    successful(response)?
                        .json::<QueryResponse>()
                        .await?
                        .matches(names)
                }
            },
            waiting,
        )
        .await
        .map_err(|failure| failure.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTITY: &str = "http://www.wikidata.org/entity/";

    fn binding(name: &str, kind: &str, item: &str) -> serde_json::Value {
        serde_json::json!({
            "name": {"type": "literal", "value": name},
            "item": {"type": kind, "value": item}
        })
    }

    fn response(bindings: &[serde_json::Value]) -> QueryResponse {
        serde_json::from_value(serde_json::json!({
            "head": {"vars": ["name", "item"]},
            "results": {"bindings": bindings}
        }))
        .unwrap()
    }

    #[test]
    fn encodes_every_name_as_its_own_sparql_literal_in_one_query() {
        assert_eq!(
            query(&["Tonna galea", "A\" } UNION { ?a ?b ?c #\\\t\n\r\u{0}×"]),
            "SELECT DISTINCT ?name ?item WHERE { VALUES ?name { \"Tonna galea\" \"A\\\" } UNION { ?a ?b ?c #\\\\\\t\\n\\r\\u0000×\" } ?item wdt:P225 ?name . FILTER EXISTS { ?item wdt:P31/wdt:P279* wd:Q16521 . } }"
        );
    }

    #[test]
    fn groups_distinct_items_by_requested_name_and_keeps_unmatched_names_empty() {
        let answer = response(&[
            binding("Solanum tuberosum", "uri", &format!("{ENTITY}Q10998")),
            binding("Homonym", "uri", &format!("{ENTITY}Q10998")),
            binding("Homonym", "uri", &format!("{ENTITY}Q7")),
            binding("Homonym", "uri", &format!("{ENTITY}Q7")),
        ])
        .matches(&["Homonym", "Solanum tuberosum", "Tonna galear"])
        .unwrap();
        assert_eq!(
            answer,
            BTreeMap::from([
                (
                    "Homonym".to_owned(),
                    vec!["Q7".to_owned(), "Q10998".to_owned()]
                ),
                ("Solanum tuberosum".to_owned(), vec!["Q10998".to_owned()]),
                ("Tonna galear".to_owned(), Vec::new()),
            ])
        );
    }

    #[test]
    fn rejects_the_whole_batch_when_any_binding_is_untrustworthy() {
        for (name, kind, item) in [
            (
                "Tonna galea",
                "literal",
                "http://www.wikidata.org/entity/Q1",
            ),
            ("Tonna galea", "uri", "https://unrelated.example/Q1"),
            ("Tonna galea", "uri", "http://www.wikidata.org/entity/Q01"),
            ("Tonna galea", "uri", "http://www.wikidata.org/entity/Q"),
            ("Tonna galea", "uri", "http://www.wikidata.org/entity/Q0"),
            ("Tonna galea", "uri", "http://www.wikidata.org/entity/Q1#"),
            ("Not requested", "uri", "http://www.wikidata.org/entity/Q1"),
        ] {
            let answer = response(&[
                binding("Tonna galea", "uri", &format!("{ENTITY}Q1548480")),
                binding(name, kind, item),
            ]);
            assert!(
                answer.matches(&["Tonna galea"]).is_err(),
                "{name} {kind} {item}"
            );
        }
        let item_only: QueryResponse =
            serde_json::from_str(r#"{"head":{"vars":["item"]},"results":{"bindings":[]}}"#)
                .unwrap();
        assert!(item_only.matches(&["Tonna galea"]).is_err());
    }

    #[test]
    fn distinguishes_no_matches_from_missing_or_truncated_results() {
        assert_eq!(
            response(&[]).matches(&["Tonna galear"]).unwrap(),
            BTreeMap::from([("Tonna galear".to_owned(), Vec::new())])
        );
        for incomplete in [
            r#"{"head":{"vars":["name","item"]},"results":{}}"#,
            r#"{"head":{"vars":["name","item"]},"results":{"bindings":[{}]}}"#,
            r#"{"head":{"vars":["name","item"]},"results":{"bindings":[{"item":{"type":"uri","value":"http://www.wikidata.org/entity/Q7"}}]}}"#,
            r#"{"head":{"vars":["name","item"]},"results":{"bindings":[]"#,
        ] {
            assert!(serde_json::from_str::<QueryResponse>(incomplete).is_err());
        }
    }

    #[test]
    fn retries_transient_failures_across_one_quota_window_then_stops() {
        for failed in [
            Failed::WithoutResponse,
            Failed::Status(429),
            Failed::Status(500),
            Failed::Status(502),
            Failed::Status(503),
            Failed::Status(504),
        ] {
            let delays: Vec<_> = (0..5).map(|retry| retry_delay_ms(retry, failed)).collect();
            assert_eq!(
                delays,
                [Some(5_000), Some(15_000), Some(40_000), None, None],
                "{failed:?}"
            );
        }
        for status in [400, 403, 404, 414] {
            assert_eq!(retry_delay_ms(0, Failed::Status(status)), None, "{status}");
        }
    }
}
