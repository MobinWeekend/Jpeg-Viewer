//! "Report an issue" and "Suggest a feature" links into the GitHub tracker.
//!
//! Nothing is sent by the viewer. The browser opens a pre-filled issue form that
//! the person can edit before deciding whether to submit it.

use crate::app::types::ViewerApp;

const NEW_ISSUE_URL: &str = "https://github.com/MobinWeekend/Jpeg-Viewer/issues/new";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Feedback {
    Issue,
    Feature,
}

impl Feedback {
    fn url(self) -> String {
        let (title, body) = match self {
            Self::Issue => (
                "[Bug] ",
                format!(
                    "## What happened?\n\n\n## Steps to reproduce\n1. \n\n## What did you expect?\n\n\n## System\n- JPEG Viewer: v{}\n- OS: {} ({})\n- Package type (installer, portable, Flatpak, AppImage, ...): \n",
                    env!("CARGO_PKG_VERSION"),
                    std::env::consts::OS,
                    std::env::consts::ARCH,
                ),
            ),
            Self::Feature => (
                "[Feature] ",
                "## What would you like to be able to do?\n\n\n## Why would it help?\n\n"
                    .to_owned(),
            ),
        };
        // No `labels` parameter: GitHub rejects it for people without triage access.
        format!(
            "{NEW_ISSUE_URL}?title={}&body={}",
            percent_encode(title),
            percent_encode(&body)
        )
    }
}

impl ViewerApp {
    pub(crate) fn open_feedback(&mut self, feedback: Feedback) {
        if let Err(error) = open::that(feedback.url()) {
            self.queue_status = Some(format!(
                "Could not open the browser: {error}. Visit {NEW_ISSUE_URL}"
            ));
        }
    }
}

/// RFC 3986 query-component encoding: everything but unreserved bytes.
fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_reserved_characters() {
        assert_eq!(percent_encode("a b&c#\n"), "a%20b%26c%23%0A");
    }

    #[test]
    fn issue_link_carries_the_running_version() {
        let url = Feedback::Issue.url();
        assert!(url.starts_with(NEW_ISSUE_URL));
        assert!(url.contains(&percent_encode(env!("CARGO_PKG_VERSION"))));
        assert!(!url.contains(' '));
    }
}
