//! Small key/value settings and the library folder token.

use super::Service;
use crate::error::{Error, Result};
use crate::models::LibraryStatus;

const LIBRARY_FOLDER_URI: &str = "library_folder_uri";
const LIBRARY_FOLDER_NAME: &str = "library_folder_name";
const DOWNLOAD_NAMING: &str = "download_naming";
const MOTW_ENABLED: &str = "motw_enabled";
const PLAYBACK_SPEED: &str = "playback_speed";
const SLEEP_TIMER_MINUTES: &str = "sleep_timer_minutes";

/// The playback speeds the Listen view offers.
pub const MIN_PLAYBACK_SPEED: f64 = 0.5;
pub const MAX_PLAYBACK_SPEED: f64 = 3.0;
/// Longest sleep timer the service accepts.
pub const MAX_SLEEP_TIMER_MINUTES: i64 = 720;

/// The naming pattern used when the user has not chosen one.
pub const DEFAULT_DOWNLOAD_NAMING: &str = "{author} - {title} ({year})";

impl Service {
    /// The persisted library folder token (a SAF tree URI inside the app).
    pub fn library_folder(&self) -> Result<Option<String>> {
        self.setting(LIBRARY_FOLDER_URI)
    }

    /// Remember the chosen library folder and its display name.
    pub fn set_library_folder(&self, uri: &str, name: &str) -> Result<()> {
        self.put_setting(LIBRARY_FOLDER_URI, uri)?;
        self.put_setting(LIBRARY_FOLDER_NAME, name)
    }

    /// The folder name shown in the UI, if a folder has been chosen.
    pub fn library_folder_name(&self) -> Result<Option<String>> {
        self.setting(LIBRARY_FOLDER_NAME)
    }

    /// The pattern used to name newly downloaded files.
    ///
    /// Placeholders are `{author}`, `{title}` and `{year}`. A missing or blank
    /// setting falls back to [`DEFAULT_DOWNLOAD_NAMING`].
    pub fn download_naming(&self) -> Result<String> {
        Ok(self
            .setting(DOWNLOAD_NAMING)?
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_DOWNLOAD_NAMING.to_owned()))
    }

    /// Persist a new download naming pattern.
    ///
    /// Only `{author}`, `{title}` and `{year}` are placeholders. Blank
    /// patterns, unknown placeholders and unbalanced braces are rejected with
    /// `invalid_download_naming` instead of silently producing odd filenames.
    pub fn set_download_naming(&self, pattern: &str) -> Result<String> {
        let pattern = pattern.trim();
        if pattern.is_empty() || !valid_download_naming(pattern) {
            return Err(Error::InvalidDownloadNaming);
        }
        self.put_setting(DOWNLOAD_NAMING, pattern)?;
        Ok(pattern.to_owned())
    }

    /// Whether the second catalogue is allowed to join a user search.
    ///
    /// Off unless the reader turned it on in Settings → Sources. Memory of the
    /// World's `robots.txt` disallows crawling, so the app only contacts it for
    /// an explicit user search or an opened jacket.
    pub fn motw_enabled(&self) -> Result<bool> {
        Ok(matches!(
            self.setting(MOTW_ENABLED)?.as_deref(),
            Some("1" | "true")
        ))
    }

    /// Persist the Memory of the World switch.
    pub fn set_motw_enabled(&self, enabled: bool) -> Result<bool> {
        self.put_setting(MOTW_ENABLED, if enabled { "1" } else { "0" })?;
        Ok(enabled)
    }

    /// The service's last playback speed, normal or the persisted one.
    ///
    /// The value lives here rather than in the page so a new service starts at
    /// the listener's chosen speed.
    pub fn playback_speed(&self) -> Result<f64> {
        Ok(self
            .setting(PLAYBACK_SPEED)?
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|speed| (MIN_PLAYBACK_SPEED..=MAX_PLAYBACK_SPEED).contains(speed))
            .unwrap_or(1.0))
    }

    /// Persist a playback speed. Out-of-range values are clamped, not rejected:
    /// the control only offers the documented steps.
    pub fn set_playback_speed(&self, speed: f64) -> Result<f64> {
        let speed = if speed.is_finite() {
            speed.clamp(MIN_PLAYBACK_SPEED, MAX_PLAYBACK_SPEED)
        } else {
            1.0
        };
        self.put_setting(PLAYBACK_SPEED, &format!("{speed}"))?;
        Ok(speed)
    }

    /// The chosen sleep-timer length, when one has been chosen.
    pub fn sleep_timer_minutes(&self) -> Result<Option<i64>> {
        Ok(self
            .setting(SLEEP_TIMER_MINUTES)?
            .and_then(|value| value.parse::<i64>().ok())
            .filter(|minutes| (1..=MAX_SLEEP_TIMER_MINUTES).contains(minutes)))
    }

    /// Persist the chosen sleep-timer length; `None` turns it off.
    pub fn set_sleep_timer_minutes(&self, minutes: Option<i64>) -> Result<Option<i64>> {
        let minutes = minutes.filter(|minutes| (1..=MAX_SLEEP_TIMER_MINUTES).contains(minutes));
        match minutes {
            Some(minutes) => self.put_setting(SLEEP_TIMER_MINUTES, &minutes.to_string())?,
            // An empty value reads back as `None`; the settings table has no
            // delete helper and a stanza of whitespace is not worth one.
            None => self.put_setting(SLEEP_TIMER_MINUTES, "")?,
        }
        Ok(minutes)
    }

    /// What the UI should show for the library folder right now.
    pub fn library_status(&self, grant_valid: bool) -> Result<LibraryStatus> {
        let folder_name = self.library_folder_name()?;
        let state = if folder_name.is_none() {
            crate::models::LibraryState::NeedsFolder
        } else if grant_valid {
            crate::models::LibraryState::Ready
        } else {
            crate::models::LibraryState::Disconnected
        };
        Ok(LibraryStatus { state, folder_name })
    }
}

/// A naming pattern may use only the three documented placeholders, and every
/// opening brace needs a matching close.
fn valid_download_naming(pattern: &str) -> bool {
    let mut rest = pattern;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            return false;
        };
        if !matches!(&after[..end], "author" | "title" | "year") {
            return false;
        }
        rest = &after[end + 1..];
    }
    !rest.contains('}')
}
