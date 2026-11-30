//! Narration and text pairing on the Book they belong to.
//!
//! A pairing moves a narration between two Book rows rather than copying a
//! file: the audio-only row is merged into the text Book (or split back out),
//! so these commands are about identity, not bytes. The relink path that finds
//! a narration's files again lives on the scan, not here.

use crate::error::{ApiError, ApiResult};
use crate::models::{NarrationCandidate, PairNarrationOutcome, TextCandidate};

use super::Api;

impl Api {
    /// Audio-only Books the Flip may offer as a narration for this Book.
    pub fn narration_candidates(&self, book_id: i64) -> ApiResult<Vec<NarrationCandidate>> {
        self.service
            .narration_candidates(book_id)
            .map_err(ApiError::from)
    }

    /// Move an audio-only Book's narration onto the chosen Book.
    pub fn pair_narration(
        &self,
        book_id: i64,
        narration_book_id: i64,
        confirm: bool,
    ) -> ApiResult<PairNarrationOutcome> {
        self.service
            .pair_narration(book_id, narration_book_id, confirm)
            .map_err(ApiError::from)
    }

    /// Text Books an audio-only Book may be attached to.
    pub fn text_candidates(&self, id: i64) -> ApiResult<Vec<TextCandidate>> {
        self.service.text_candidates(id).map_err(ApiError::from)
    }

    /// Return a paired Book's narration to an audio-only Book of its own.
    pub fn unpair_narration(&self, book_id: i64) -> ApiResult<i64> {
        self.service
            .unpair_narration(book_id)
            .map_err(ApiError::from)
    }
}
