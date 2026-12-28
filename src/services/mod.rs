//! Application operations shared by the CLI and local adapters.

pub mod blueprint;
pub mod context;
pub mod policy;
pub mod readiness;
pub mod retrieval;

use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    InvalidRequest,
    DeniedPath,
    UnsupportedFeature,
    NotReady,
    Conflict,
    LimitExceeded,
    Cancelled,
    Io,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Prerequisite {
    Index,
    ModelAssets,
    Runtime,
}

/// The public message excludes filesystem paths, source text, and upstream errors.
/// Local callers can inspect the error chain for diagnostics.
#[derive(Debug)]
pub struct ServiceError {
    pub kind: ErrorKind,
    pub message: &'static str,
    pub prerequisite: Option<Prerequisite>,
    cause: Option<anyhow::Error>,
}

impl ServiceError {
    pub(crate) fn new(kind: ErrorKind, message: &'static str) -> Self {
        Self {
            kind,
            message,
            prerequisite: None,
            cause: None,
        }
    }

    pub(crate) fn with_cause(
        kind: ErrorKind,
        message: &'static str,
        cause: impl Into<anyhow::Error>,
    ) -> Self {
        Self {
            kind,
            message,
            prerequisite: None,
            cause: Some(cause.into()),
        }
    }
    pub(crate) fn requiring(mut self, prerequisite: Prerequisite) -> Self {
        self.prerequisite = Some(prerequisite);
        self
    }
}

impl fmt::Display for ServiceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message)
    }
}

impl std::error::Error for ServiceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause.as_ref().map(|error| error.as_ref())
    }
}

pub type Result<T> = std::result::Result<T, ServiceError>;

/// Clones share the cancellation state. Long-running operations check between units of work.
#[derive(Clone, Debug, Default)]
pub struct Cancellation(Arc<AtomicBool>);

impl Cancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn check(&self) -> Result<()> {
        if self.0.load(Ordering::Relaxed) {
            return Err(ServiceError::new(
                ErrorKind::Cancelled,
                "Operation cancelled",
            ));
        }
        Ok(())
    }
}
