//! Library-folder commands: landing destinations and the one-off tidy.

use crate::download::DownloadSink;
use crate::error::{ApiError, ApiResult};
use crate::library_layout::{TidyProgress, TidyReport};

use super::Api;

impl Api {
    /// The folder a new text download would land in.
    pub fn download_folder(&self, authors: &[String], title: &str) -> ApiResult<String> {
        self.service
            .download_folder(authors, title)
            .map_err(ApiError::from)
    }

    /// Move catalogue-known files into the documented author/title tree.
    pub fn tidy_library(
        &self,
        files: &dyn DownloadSink,
        progress: &mut dyn FnMut(TidyProgress),
    ) -> ApiResult<TidyReport> {
        self.service
            .tidy_library(files, progress)
            .map_err(ApiError::from)
    }
}
