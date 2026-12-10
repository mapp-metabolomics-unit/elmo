//! Replies and form data for the MAPP sample sheet endpoints.

use serde::{Deserialize, de::Error as _};
use serde_json::Value;

/// The current batch or a missing or withdrawn link.
#[derive(Debug, PartialEq, Eq)]
pub enum LoadReply {
    Invalid,
    Valid(BatchState),
}

/// The registered sheet and latest job for a batch.
#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct BatchState {
    pub batch: String,
    pub declared_tubes: Option<usize>,
    pub can_send: bool,
    pub sheet: Option<String>,
    pub sheet_name: Option<String>,
    pub labels: Option<String>,
    pub job: Option<Job>,
}

/// The status and findings of a registration job.
#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Job {
    pub job_id: u64,
    pub state: JobState,
    pub lines: Vec<String>,
}

/// The registration job's state on the server.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Waiting,
    Running,
    Done,
    Refused,
    Failed,
}

/// The server's decision on whether to queue a sheet for registration.
#[derive(Debug, PartialEq, Eq)]
pub enum SendReply {
    Accepted { job_id: u64 },
    Refused { reason: String },
}

impl LoadReply {
    /// Parses the response to `load.sql`.
    ///
    /// # Errors
    ///
    /// Returns an error for malformed JSON or an invalid reply shape.
    pub fn parse(input: &str) -> serde_json::Result<Self> {
        let reply = serde_json::from_str(input)?;
        if flag(&reply, "valid")? {
            serde_json::from_value(reply).map(Self::Valid)
        } else {
            Ok(Self::Invalid)
        }
    }
}

impl SendReply {
    /// Parses the response to `send.sql`.
    ///
    /// # Errors
    ///
    /// Returns an error for malformed JSON or an invalid reply shape.
    pub fn parse(input: &str) -> serde_json::Result<Self> {
        #[derive(Deserialize)]
        struct Accepted {
            job_id: u64,
        }
        #[derive(Deserialize)]
        struct Refused {
            reason: String,
        }

        let reply = serde_json::from_str(input)?;
        if flag(&reply, "accepted")? {
            let Accepted { job_id } = serde_json::from_value(reply)?;
            Ok(Self::Accepted { job_id })
        } else {
            let Refused { reason } = serde_json::from_value(reply)?;
            Ok(Self::Refused { reason })
        }
    }
}

impl JobState {
    /// Returns whether the registration job has ended.
    #[must_use]
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Refused | Self::Failed)
    }
}

impl BatchState {
    /// Returns the latest job if it is terminal and has the requested identifier.
    #[must_use]
    pub fn finished_job(&self, job_id: u64) -> Option<&Job> {
        self.job
            .as_ref()
            .filter(|job| job.job_id == job_id && job.state.is_terminal())
    }

    /// Returns the number of sample rows in the labels TSV, excluding its header.
    #[must_use]
    pub fn registered_count(&self) -> usize {
        self.labels
            .as_deref()
            .map_or(0, |labels| labels.lines().skip(1).count())
    }

    /// Names the batch's labels download.
    #[must_use]
    pub fn labels_filename(&self) -> String {
        format!("{}_labels.tsv", self.batch)
    }

    /// Names the batch's verified sheet upload.
    #[must_use]
    pub fn sheet_filename(&self) -> String {
        format!("{}_sample_sheet.tsv", self.batch)
    }
}

/// Encodes the token for the `application/x-www-form-urlencoded` load body.
#[must_use]
pub fn load_body(token: &str) -> String {
    format!("token={}", urlencoding::encode(token))
}

fn flag(reply: &Value, field: &str) -> serde_json::Result<bool> {
    reply
        .get(field)
        .and_then(Value::as_bool)
        .ok_or_else(|| serde_json::Error::custom(format_args!("expected boolean field {field}")))
}
