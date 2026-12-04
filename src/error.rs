//! The errors of the Elasticsearch engine.
//!
//! Every error converts into [`laravel::Error`] with `?`, so engine methods return `laravel::Result`.
//! Downcast with `laravel::Error::downcast_ref::<laravel_search_elasticsearch::Error>()` to react to one kind.

use std::fmt;

use serde_json::Value;

/// Why an Elasticsearch operation failed.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Error {
    /// No configured host answered: each one refused, timed out or could not be resolved.
    NoAliveNodes {
        /// The operation that was sent, such as `search`.
        operation: String,
        /// One line per host that failed.
        causes: Vec<String>,
    },
    /// Elasticsearch answered with a status outside `2xx` that the operation does not ignore.
    Status {
        /// The HTTP status.
        status: u16,
        /// The operation that was sent, such as `search`.
        operation: String,
        /// Elasticsearch's `error.type`, when it sent one.
        kind: Option<String>,
        /// Elasticsearch's `error.reason`, or the start of the body.
        reason: String,
    },
    /// A bulk request succeeded as a whole, but items failed.
    Bulk {
        /// The index that was written.
        index: String,
        /// How many items failed.
        failed: usize,
        /// The first failed item, as Elasticsearch reported it.
        first: Value,
    },
    /// The index is declared externally managed (for example, built by the PHP app) and the operation would change it.
    ExternallyManaged {
        /// The index.
        index: String,
        /// The refused operation, such as `flush`.
        operation: &'static str,
    },
    /// The search asks for something Elasticsearch cannot do through this engine.
    Unsupported(String),
    /// The configuration is invalid.
    Config(String),
    /// A payload cannot be built.
    Payload(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAliveNodes { operation, causes } => {
                write!(f, "no Elasticsearch node answered `{operation}`: {}", causes.join("; "))
            }
            Self::Status { status, operation, kind, reason } => match kind {
                Some(kind) => write!(f, "Elasticsearch `{operation}` failed with {status} {kind}: {reason}"),
                None => write!(f, "Elasticsearch `{operation}` failed with {status}: {reason}"),
            },
            Self::Bulk { index, failed, first } => {
                write!(f, "{failed} bulk item(s) failed on index `{index}`; the first: {first}")
            }
            Self::ExternallyManaged { index, operation } => write!(
                f,
                "index `{index}` is externally managed, so `{operation}` is refused; remove `.external()` from its \
                 IndexOptions to let Laravel manage it"
            ),
            Self::Unsupported(message) | Self::Config(message) | Self::Payload(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {}

/// A `Result` with this crate's [`Error`].
pub type Result<T, E = Error> = std::result::Result<T, E>;
