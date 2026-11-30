//! Why a narration's files could not be found during a scan.

use serde::{Deserialize, Serialize};

/// Why a narration's files could not be found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NarrationIssueReason {
    /// No file in the library matches the recording.
    Missing,
    /// Two or more equally good files would match, so nothing was guessed.
    Ambiguous,
}

impl NarrationIssueReason {
    pub fn code(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Ambiguous => "ambiguous",
        }
    }
}

/// A narration the scan could not re-link, with the files it expected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NarrationIssue {
    pub book_id: i64,
    /// File names only; never a full path.
    pub files: Vec<String>,
    pub reason: NarrationIssueReason,
}
