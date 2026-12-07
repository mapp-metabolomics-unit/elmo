#[path = "suggestion_names.rs"]
mod names;

use futures::future::{Either, select};
use gloo_net::http::Request;
use gloo_timers::future::TimeoutFuture;
use serde::{Deserialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use web_sys::{AbortController, AbortSignal};
use yew::prelude::*;

const UNAVAILABLE: &str = "Wikidata suggestions are unavailable. Try again or use the search link.";
type Candidates = Vec<(usize, String, String)>;

#[derive(Deserialize)]
struct Reply<Payload> {
    requestid: String,
    #[serde(flatten)]
    payload: Payload,
}

#[derive(Deserialize)]
struct Search {
    query: Hits,
}

#[derive(Deserialize)]
struct Hits {
    search: Vec<Hit>,
}

#[derive(Deserialize)]
struct Hit {
    title: String,
}

#[derive(Deserialize)]
struct Entities {
    entities: BTreeMap<String, Entity>,
}

#[derive(Deserialize)]
struct Entity {
    claims: Option<Claims>,
}

#[derive(Deserialize)]
struct Claims {
    #[serde(rename = "P225", default)]
    scientific_names: Vec<Statement>,
}

#[derive(Deserialize)]
struct Statement {
    rank: String,
    mainsnak: Snak,
}

#[derive(Deserialize)]
struct Snak {
    datavalue: Option<DataValue>,
}

#[derive(Deserialize)]
struct DataValue {
    value: String,
}

async fn request<Payload: DeserializeOwned, const COUNT: usize>(
    parameters: [(&str, &str); COUNT],
    identifier: &str,
    signal: &AbortSignal,
) -> Result<Payload, &'static str> {
    let response = Request::get("https://www.wikidata.org/w/api.php")
        .query([
            ("origin", "*"),
            ("format", "json"),
            ("requestid", identifier),
        ])
        .query(parameters)
        .abort_signal(Some(signal))
        .send()
        .await
        .map_err(|_| UNAVAILABLE)?;
    if !response.ok() {
        return Err(UNAVAILABLE);
    }
    let reply: Reply<Payload> = response.json().await.map_err(|_| UNAVAILABLE)?;
    (reply.requestid == identifier)
        .then_some(reply.payload)
        .ok_or(UNAVAILABLE)
}

async fn search(
    term: &str,
    identifier: &str,
    signal: &AbortSignal,
) -> Result<Candidates, &'static str> {
    let query = names::query(term)
        .ok_or("Enter a scientific name to find suggestions, or use the search link.")?;
    let hits: Search = request(
        [
            ("action", "query"),
            ("list", "search"),
            ("srsearch", &query),
            ("srnamespace", "0"),
            ("srlimit", "8"),
            ("srprop", ""),
        ],
        identifier,
        signal,
    )
    .await?;
    let lowercase_term = term.trim().to_lowercase();
    let candidates = rank_hits(hits.query, &lowercase_term, identifier, signal).await?;
    if !candidates.is_empty() {
        return Ok(candidates);
    }
    let Some(prefix) = names::species_prefix(term) else {
        return Ok(candidates);
    };
    let nearby: Hits = request(
        [
            ("action", "wbsearchentities"),
            ("type", "item"),
            ("language", "en"),
            ("search", &prefix),
            ("limit", "16"),
        ],
        identifier,
        signal,
    )
    .await?;
    rank_hits(nearby, &lowercase_term, identifier, signal).await
}

async fn rank_hits(
    hits: Hits,
    lowercase_term: &str,
    identifier: &str,
    signal: &AbortSignal,
) -> Result<Candidates, &'static str> {
    let mut identifiers = Vec::new();
    for hit in hits.search.into_iter().take(16) {
        let Some(digits) = hit.title.strip_prefix('Q') else {
            continue;
        };
        if matches!(digits.as_bytes().first(), Some(b'1'..=b'9'))
            && digits.bytes().all(|digit| digit.is_ascii_digit())
            && !identifiers.contains(&hit.title)
        {
            identifiers.push(hit.title);
        }
    }
    if identifiers.is_empty() {
        return Ok(Vec::new());
    }
    let entities: Entities = request(
        [
            ("action", "wbgetentities"),
            ("ids", &identifiers.join("|")),
            ("props", "claims"),
        ],
        identifier,
        signal,
    )
    .await?;
    let mut candidates = Vec::new();
    for (item, entity) in entities.entities {
        if !identifiers.contains(&item) {
            continue;
        }
        let Some(claims) = entity.claims else {
            continue;
        };
        let statements = claims.scientific_names;
        let rank = if statements
            .iter()
            .any(|statement| statement.rank == "preferred")
        {
            "preferred"
        } else {
            "normal"
        };
        for statement in statements
            .into_iter()
            .filter(|statement| statement.rank == rank)
        {
            let Some(value) = statement.mainsnak.datavalue else {
                continue;
            };
            if let Some(distance) = names::distance(lowercase_term, &value.value) {
                candidates.push((distance, value.value, item.clone()));
            }
        }
    }
    candidates.sort_unstable();
    candidates.dedup();
    candidates.truncate(8);
    Ok(candidates)
}

#[derive(Properties, PartialEq)]
pub(super) struct Props {
    pub(super) term: String,
    pub(super) onchoose: Callback<String>,
}

struct Pending(AbortController);

impl Drop for Pending {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(super) struct Suggestions {
    generation: u64,
    pending: Option<Pending>,
    result: Option<Result<Candidates, &'static str>>,
}

pub(super) enum Message {
    Search,
    Answer(u64, Result<Candidates, &'static str>),
}

impl Component for Suggestions {
    type Properties = Props;
    type Message = Message;

    fn create(_: &Context<Self>) -> Self {
        Self {
            generation: 0,
            pending: None,
            result: None,
        }
    }

    fn changed(&mut self, context: &Context<Self>, previous: &Props) -> bool {
        if previous.term != context.props().term {
            self.pending = None;
            self.result = None;
        }
        true
    }

    fn update(&mut self, context: &Context<Self>, message: Message) -> bool {
        match message {
            Message::Search if self.pending.is_none() => {
                let Ok(controller) = AbortController::new() else {
                    self.result = Some(Err(UNAVAILABLE));
                    return true;
                };
                self.generation += 1;
                let generation = self.generation;
                let signal = controller.signal();
                self.pending = Some(Pending(controller));
                self.result = None;
                let term = context.props().term.clone();
                let deadline = TimeoutFuture::new(12_000);
                context.link().send_future(async move {
                    let identifier = generation.to_string();
                    let pending = std::pin::pin!(search(&term, &identifier, &signal));
                    let result = match select(deadline, pending).await {
                        Either::Left(_) => {
                            Err("Wikidata suggestions timed out. Try again or use the search link.")
                        }
                        Either::Right((result, _)) => result,
                    };
                    Message::Answer(generation, result)
                });
            }
            Message::Answer(generation, result)
                if generation == self.generation && self.pending.is_some() =>
            {
                self.pending = None;
                self.result = Some(result);
            }
            _ => return false,
        }
        true
    }

    fn view(&self, context: &Context<Self>) -> Html {
        let properties = context.props();
        let href = format!(
            "https://www.wikidata.org/wiki/Special:Search?search={}",
            urlencoding::encode(&properties.term)
        );
        let feedback = match &self.result {
            Some(Err(message)) => html! { <span>{*message}</span> },
            Some(Ok(candidates)) if candidates.is_empty() => {
                html! { <span>{"No similar Wikidata taxon names found."}</span> }
            }
            Some(Ok(candidates)) => html! { <>
                <span>{"Tentative suggestions"}</span>
                <ul>{for candidates.iter().map(|(_, name, item)| {
                    let choice = name.clone();
                    let onclick = properties.onchoose.reform(move |_| choice.clone());
                    html! { <li><i>{name}</i>{" ("}<a href={format!("https://www.wikidata.org/wiki/{item}")} target="_blank" rel="noopener noreferrer">{item}</a>{") "}<button type="button" aria-label={format!("Use {name}")} {onclick}>{"Use"}</button></li> }
                })}</ul>
            </> },
            None if self.pending.is_some() => html! { <span>{"Searching Wikidata…"}</span> },
            None => Html::default(),
        };
        html! { <div class="taxon-suggestions">
            <a {href} target="_blank" rel="noopener noreferrer">{"Search on Wikidata"}</a>{" "}
            <button type="button" disabled={self.pending.is_some()} onclick={context.link().callback(|_| Message::Search)}>{"Find similar taxon names"}</button>
            <div aria-live="polite">{feedback}</div>
        </div> }
    }
}
