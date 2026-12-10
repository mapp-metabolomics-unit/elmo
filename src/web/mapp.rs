use super::{Job, Message, Workbench, download, tsv_blob};
use crate::submission::{BatchState, JobState, LoadReply, SendReply, load_body};
use futures::future::{Either, select};
use gloo_net::http::{Request, RequestBuilder};
use gloo_timers::future::TimeoutFuture;
use std::rc::Rc;
use web_sys::{AbortController, FormData, RequestRedirect};
use yew::prelude::*;

const REQUEST_LIMIT_MS: u32 = 15_000;
const POLL_INTERVAL_MS: u32 = 2_000;
const POLL_LIMIT_MS: u32 = 180_000;
const INVALID_LINK: &str = "This link is not valid. Ask MAPP for a new link.";
const NO_OUTCOME: &str =
    "The server has not answered yet. Reopen this link later to see the result.";

pub(super) struct Submission {
    token: Rc<str>,
    request: Job,
    batch: Option<BatchState>,
    phase: Phase,
}

enum Phase {
    Loading,
    Ready,
    Sending,
    Polling,
    Refused(String),
    Unavailable(&'static str),
}

struct AbortRequest(AbortController);

impl Drop for AbortRequest {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn post<Response>(
    request: RequestBuilder,
    body: impl Into<wasm_bindgen::JsValue>,
    parse: impl FnOnce(&str) -> serde_json::Result<Response>,
    limit: u32,
) -> Option<Response> {
    let performance = web_sys::window()?.performance()?;
    let deadline = performance.now() + f64::from(limit);
    let scope = AbortRequest(AbortController::new().ok()?);
    let request = request
        .redirect(RequestRedirect::Error)
        .abort_signal(Some(&scope.0.signal()))
        .body(body)
        .ok()?;
    let pending = std::pin::pin!(async {
        let response = request.send().await.ok()?;
        if response.status() != 200 {
            return None;
        }
        let text = response.text().await.ok()?;
        parse(&text).ok()
    });
    match select(TimeoutFuture::new(limit), pending).await {
        Either::Right((reply, _)) if performance.now() < deadline => reply,
        _ => None,
    }
}

async fn load_batch(token: &str, limit: u32) -> Option<LoadReply> {
    post(
        Request::post("load.sql").header("Content-Type", "application/x-www-form-urlencoded"),
        load_body(token),
        LoadReply::parse,
        limit,
    )
    .await
}

async fn poll_registration(token: &str, job_id: u64) -> Option<LoadReply> {
    let performance = web_sys::window()?.performance()?;
    let deadline = performance.now() + f64::from(POLL_LIMIT_MS);
    let pending = std::pin::pin!(async {
        let mut delay = TimeoutFuture::new(POLL_INTERVAL_MS);
        loop {
            delay.await;
            if performance.now() >= deadline {
                break;
            }
            delay = TimeoutFuture::new(POLL_INTERVAL_MS);
            let reply = load_batch(token, REQUEST_LIMIT_MS).await;
            if performance.now() >= deadline {
                break;
            }
            match &reply {
                Some(LoadReply::Invalid) => return reply,
                Some(LoadReply::Valid(batch)) if batch.finished_job(job_id).is_some() => {
                    return reply;
                }
                _ => {}
            }
        }
        None
    });
    match select(TimeoutFuture::new(POLL_LIMIT_MS), pending).await {
        Either::Right((reply, _)) => reply,
        Either::Left(_) => None,
    }
}

impl Submission {
    pub(super) fn from_location() -> Option<Self> {
        let hash = web_sys::window()?.location().hash().ok()?;
        let token = hash.strip_prefix('#')?;
        if matches!(token, "" | "workspace" | "editor" | "review" | "guide") {
            return None;
        }
        let decoded = urlencoding::decode(token);
        let token = Rc::from(decoded.as_deref().unwrap_or(token));
        Some(Self {
            token,
            request: Job::default(),
            batch: None,
            phase: Phase::Loading,
        })
    }

    pub(super) fn load(&mut self, context: &Context<Workbench>) {
        let token = Rc::clone(&self.token);
        let link = context.link().clone();
        self.request.start(move |number| async move {
            let reply = load_batch(&token, REQUEST_LIMIT_MS).await;
            link.send_message(Message::BatchLoaded(number, reply));
        });
    }

    fn poll(&mut self, context: &Context<Workbench>, job_id: u64) {
        self.phase = Phase::Polling;
        let token = Rc::clone(&self.token);
        let link = context.link().clone();
        self.request.start(move |number| async move {
            let reply = poll_registration(&token, job_id).await;
            link.send_message(Message::RegistrationChecked(number, reply));
        });
    }
}

impl Workbench {
    pub(super) fn show_editor(&self) -> bool {
        self.submission
            .as_ref()
            .is_none_or(|submission| submission.batch.is_some())
    }

    pub(super) fn submission_inert(&self) -> bool {
        self.submission
            .as_ref()
            .is_some_and(|submission| matches!(submission.phase, Phase::Sending | Phase::Polling))
    }

    fn can_send_to_mapp(&self) -> bool {
        !self.importing()
            && self.is_sample()
            && self.download.is_some()
            && self.submission.as_ref().is_some_and(|submission| {
                matches!(submission.phase, Phase::Ready | Phase::Refused(_))
                    && submission
                        .batch
                        .as_ref()
                        .is_some_and(|batch| batch.can_send)
            })
    }

    pub(super) fn send_to_mapp(&mut self, context: &Context<Self>) -> bool {
        if !self.can_send_to_mapp() {
            return false;
        }
        let submission = self.submission.as_mut().unwrap();
        let batch = submission.batch.as_ref().unwrap();
        let verified = self.download.as_ref().unwrap();
        let form = FormData::new().and_then(|form| {
            form.append_with_str("token", &submission.token)?;
            form.append_with_blob_and_filename(
                "sheet",
                &tsv_blob(&verified.tsv)?,
                &batch.sheet_filename(),
            )?;
            Ok(form)
        });
        let Ok(form) = form else {
            submission.phase =
                Phase::Refused("The browser could not prepare the sheet to send.".into());
            return true;
        };
        submission.phase = Phase::Sending;
        let link = context.link().clone();
        submission.request.start(move |number| async move {
            let reply = post(
                Request::post("send.sql"),
                form,
                SendReply::parse,
                REQUEST_LIMIT_MS,
            )
            .await;
            link.send_message(Message::SheetSent(number, reply));
        });
        true
    }

    pub(super) fn finish_mapp_load(
        &mut self,
        context: &Context<Self>,
        number: u64,
        reply: Option<LoadReply>,
    ) -> bool {
        self.apply_batch(context, number, reply, true)
    }

    pub(super) fn finish_mapp_poll(
        &mut self,
        context: &Context<Self>,
        number: u64,
        reply: Option<LoadReply>,
    ) -> bool {
        self.apply_batch(context, number, reply, false)
    }

    fn apply_batch(
        &mut self,
        context: &Context<Self>,
        number: u64,
        reply: Option<LoadReply>,
        first_load: bool,
    ) -> bool {
        let Some(submission) = &mut self.submission else {
            return false;
        };
        if !submission.request.finish(number) {
            return false;
        }
        let sheet = match reply {
            Some(LoadReply::Valid(mut batch)) => {
                let registered = batch.sheet.take();
                let reload = first_load
                    || batch
                        .job
                        .as_ref()
                        .is_some_and(|job| job.state == JobState::Done);
                submission.batch = Some(batch);
                submission.phase = Phase::Ready;
                registered.filter(|_| reload)
            }
            Some(LoadReply::Invalid) => {
                submission.batch = None;
                submission.phase = Phase::Unavailable(INVALID_LINK);
                None
            }
            None => {
                submission.phase = Phase::Unavailable(if first_load {
                    "The MAPP server could not load this link. Try reopening it."
                } else {
                    NO_OUTCOME
                });
                None
            }
        };
        if let Some(sheet) = sheet
            && let Some(rows) = self.read_delimited("tsv", sheet.as_bytes())
        {
            self.replace(context, rows);
            self.dirty = false;
        }
        true
    }

    pub(super) fn finish_mapp_send(
        &mut self,
        context: &Context<Self>,
        number: u64,
        reply: Option<SendReply>,
    ) -> bool {
        let Some(submission) = &mut self.submission else {
            return false;
        };
        if !submission.request.finish(number) {
            return false;
        }
        match reply {
            Some(SendReply::Accepted { job_id }) => submission.poll(context, job_id),
            Some(SendReply::Refused { reason }) => submission.phase = Phase::Refused(reason),
            None => submission.phase = Phase::Unavailable(NO_OUTCOME),
        }
        true
    }

    pub(super) fn download_labels(&mut self) -> bool {
        if let Some(batch) = self
            .submission
            .as_ref()
            .and_then(|submission| submission.batch.as_ref())
            && let Some(labels) = &batch.labels
            && download(labels, &batch.labels_filename()).is_err()
        {
            self.notice = "The browser could not start the download.".into();
            return true;
        }
        false
    }

    pub(super) fn submission_panel(&self, context: &Context<Self>) -> Html {
        let Some(submission) = &self.submission else {
            return Html::default();
        };
        let link = context.link();
        let laboratory_started = submission.batch.as_ref().is_some_and(|batch| {
            !batch.can_send && batch.job.as_ref().is_none_or(|job| job.state.is_terminal())
        });
        html! {
            <section class="intake" aria-label="MAPP submission">
                if let Some(batch) = &submission.batch {
                    <h2>{format!("Sheet for {}", batch.batch)}</h2>
                    <p>{match batch.declared_tubes {
                        Some(count) => format!("{count} {} declared", if count == 1 { "tube" } else { "tubes" }),
                        None => "No tube count declared".into(),
                    }}</p>
                    <div class="actions">
                        if !laboratory_started {
                            <button class="primary" disabled={!self.can_send_to_mapp()} onclick={link.callback(|_| Message::SendToMapp)}>{"Send to MAPP"}</button>
                        }
                        if batch.labels.is_some() {
                            <button onclick={link.callback(|_| Message::DownloadLabels)}>{"Download the labels"}</button>
                        }
                    </div>
                    if batch.labels.is_some() {
                        <p>{"Relabelling is optional."}</p>
                    }
                    if laboratory_started {
                        <p>{"The laboratory work on this batch has started. Contact MAPP for a correction."}</p>
                    }
                }
                <div role="status" aria-live="polite">{submission.status()}</div>
            </section>
        }
    }
}

impl Submission {
    fn status(&self) -> Html {
        match &self.phase {
            Phase::Loading => html! {<p>{"Loading the MAPP sample sheet…"}</p>},
            Phase::Sending => html! {<p>{"Sending the sheet to MAPP…"}</p>},
            Phase::Polling => html! {<p>{"Checking on the MAPP server…"}</p>},
            Phase::Refused(reason) => html! {<p>{reason}</p>},
            Phase::Unavailable(message) => html! {<p>{message}</p>},
            Phase::Ready => self.batch.as_ref().map_or_else(Html::default, batch_status),
        }
    }
}

fn batch_status(batch: &BatchState) -> Html {
    let Some(job) = &batch.job else {
        return Html::default();
    };
    match job.state {
        JobState::Done => {
            html! {<p>{format!("Registered: {} samples", batch.registered_count())}</p>}
        }
        JobState::Refused | JobState::Failed => html! {
            <>
                <p>{if job.state == JobState::Refused { "MAPP refused the sheet." } else { "MAPP could not register the sheet." }}</p>
                if !job.lines.is_empty() {
                    <ul>{for job.lines.iter().map(|line| html! {<li>{line}</li>})}</ul>
                }
            </>
        },
        JobState::Waiting | JobState::Running => html! {
            <p>{"A sheet of this batch is being checked. Reopen this link later to see the result."}</p>
        },
    }
}
