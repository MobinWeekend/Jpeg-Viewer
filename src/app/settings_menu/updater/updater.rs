//! Background checker for the latest stable GitHub release.
//!
//! The request is intentionally small and short-lived. It only reads release
//! metadata; downloading and installing an update remain explicit user actions.

use eframe::egui;
use semver::Version;
use std::collections::HashMap;
use std::process::Command;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{SystemTime, UNIX_EPOCH};

const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/MobinWeekend/Jpeg-Viewer/releases/latest";
const OFFICIAL_RELEASE_PREFIX: &str = "https://github.com/MobinWeekend/Jpeg-Viewer/releases/";
const AUTOMATIC_CHECK_INTERVAL_SECONDS: i64 = 7 * 24 * 60 * 60;
const MAX_RELEASE_RESPONSE_BYTES: usize = 1_048_576;
const MAX_RELEASE_RESPONSE_BYTES_TEXT: &str = "1048576";
const HTTP_STATUS_MARKER: &str = "\n__JPEG_VIEWER_HTTP_STATUS__:";

#[derive(Clone, Debug)]
pub(crate) struct ReleaseInfo {
    pub version: Version,
    pub tag_name: String,
    pub title: String,
    pub url: String,
    pub published_at: Option<String>,
    /// Official release assets indexed by their exact published filename.
    pub assets: HashMap<String, String>,
    /// Lowercase hexadecimal SHA-256 digests reported by GitHub, by filename.
    pub digests: HashMap<String, String>,
    /// Published sizes in bytes, by filename.
    pub sizes: HashMap<String, u64>,
}

#[derive(Clone, Debug, Default)]
pub(crate) enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate {
        latest_version: Version,
    },
    UpdateAvailable {
        release: ReleaseInfo,
    },
    Failed {
        message: String,
    },
}

impl ReleaseInfo {
    /// Stores only the fields needed to keep an available update visible across launches.
    pub fn to_settings_json(&self) -> String {
        serde_json::json!({
            "tag_name": self.tag_name,
            "name": self.title,
            "html_url": self.url,
            "published_at": self.published_at.as_deref(),
            "assets": &self.assets,
            "digests": &self.digests,
            "sizes": &self.sizes,
            "draft": false,
            "prerelease": false
        })
        .to_string()
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) enum UpdateInstallStatus {
    #[default]
    Idle,
    Downloading {
        asset_name: String,
    },
    Installing {
        asset_name: String,
    },
    Restarting,
    Failed {
        message: String,
    },
}

impl UpdateInstallStatus {
    pub fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Downloading { .. } | Self::Installing { .. } | Self::Restarting
        )
    }
}

pub(crate) struct Updater {
    status: UpdateStatus,
    receiver: Option<Receiver<Result<ReleaseInfo, String>>>,
    install_status: UpdateInstallStatus,
    install_receiver: Option<Receiver<UpdateInstallStatus>>,
    automatic_check_considered: bool,
}

impl Default for Updater {
    fn default() -> Self {
        Self {
            status: UpdateStatus::Idle,
            receiver: None,
            install_status: UpdateInstallStatus::Idle,
            install_receiver: None,
            automatic_check_considered: false,
        }
    }
}

impl Updater {
    /// Restores a previously discovered update, but only if it is still newer than
    /// the version running now and its stored release URL passes the same validation.
    pub fn from_cached_release(cached_release_json: &str) -> Self {
        let mut updater = Self::default();
        if !cached_release_json.trim().is_empty()
            && let Ok(release) = parse_release_response(cached_release_json.as_bytes())
        {
            let current = Version::parse(env!("CARGO_PKG_VERSION"))
                .expect("Cargo package version must be valid SemVer");
            if release.version > current {
                updater.status = UpdateStatus::UpdateAvailable { release };
            }
        }
        updater
    }

    pub fn status(&self) -> &UpdateStatus {
        &self.status
    }

    pub fn is_checking(&self) -> bool {
        matches!(&self.status, UpdateStatus::Checking)
    }

    pub fn install_status(&self) -> &UpdateInstallStatus {
        &self.install_status
    }

    /// Starts a platform-aware download and installation for the available release.
    /// Network and installation work runs off the UI thread.
    pub fn start_install(&mut self, ctx: &egui::Context) -> Result<(), String> {
        if self.install_status.is_busy() {
            return Err("An update is already being installed.".to_owned());
        }
        let release = match &self.status {
            UpdateStatus::UpdateAvailable { release } => release.clone(),
            _ => return Err("There is no available update to install.".to_owned()),
        };

        let (sender, receiver) = mpsc::channel();
        let repaint_context = ctx.clone();
        let thread = std::thread::Builder::new()
            .name("jpeg-viewer-update-install".to_owned())
            .spawn(move || {
                let _ = sender.send(UpdateInstallStatus::Downloading {
                    asset_name: "Detecting the installed platform…".to_owned(),
                });
                repaint_context.request_repaint();
                let result =
                    super::updater_install::run_update(&release, &sender, &repaint_context);
                let final_status = match result {
                    Ok(()) => UpdateInstallStatus::Restarting,
                    Err(message) => UpdateInstallStatus::Failed { message },
                };
                let _ = sender.send(final_status);
                repaint_context.request_repaint();
            })
            .map_err(|error| format!("Could not start the update installer: {error}"))?;
        drop(thread);

        self.install_receiver = Some(receiver);
        self.install_status = UpdateInstallStatus::Downloading {
            asset_name: "Detecting the installed platform…".to_owned(),
        };
        Ok(())
    }

    pub fn set_install_failed(&mut self, message: String) {
        self.install_receiver = None;
        self.install_status = UpdateInstallStatus::Failed { message };
    }

    /// Applies one installation-progress event to the UI-owned status state.
    pub fn poll_install(&mut self) -> Option<UpdateInstallStatus> {
        let result =
            self.install_receiver
                .as_ref()
                .and_then(|receiver| match receiver.try_recv() {
                    Ok(status) => Some(status),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => Some(UpdateInstallStatus::Failed {
                        message: "The update installer stopped before reporting its result."
                            .to_owned(),
                    }),
                });

        if let Some(status) = result {
            if matches!(
                &status,
                UpdateInstallStatus::Restarting
                    | UpdateInstallStatus::Failed { .. }
            ) {
                self.install_receiver = None;
            }
            self.install_status = status.clone();
            Some(status)
        } else {
            None
        }
    }

    /// Starts one launch-time check, unless an attempt was made within the last
    /// seven days. Returns the timestamp to persist when a worker was started.
    pub fn maybe_start_automatic_check(
        &mut self,
        last_attempt_unix: i64,
        ctx: &egui::Context,
    ) -> Option<i64> {
        if self.automatic_check_considered {
            return None;
        }
        self.automatic_check_considered = true;

        let now = unix_now();
        let due = last_attempt_unix <= 0
            || now < last_attempt_unix
            || now.saturating_sub(last_attempt_unix) >= AUTOMATIC_CHECK_INTERVAL_SECONDS;
        (due && self.start_check(ctx)).then_some(now)
    }

    /// Starts a manual check, bypassing the automatic weekly cooldown.
    /// Returns the attempt timestamp for persistence when a worker was started.
    pub fn start_manual_check(&mut self, ctx: &egui::Context) -> Option<i64> {
        let now = unix_now();
        self.start_check(ctx).then_some(now)
    }

    fn start_check(&mut self, ctx: &egui::Context) -> bool {
        if self.is_checking() {
            return false;
        }

        let (sender, receiver) = mpsc::channel();
        let repaint_context = ctx.clone();
        let thread = std::thread::Builder::new()
            .name("jpeg-viewer-update-check".to_owned())
            .spawn(move || {
                let result = fetch_latest_release();
                let _ = sender.send(result);
                repaint_context.request_repaint();
            });

        match thread {
            Ok(_) => {
                self.receiver = Some(receiver);
                self.status = UpdateStatus::Checking;
                true
            }
            Err(error) => {
                self.receiver = None;
                self.status = UpdateStatus::Failed {
                    message: format!("Could not start the update-check worker: {error}"),
                };
                false
            }
        }
    }

    /// Applies a completed background result to the UI-owned status state.
    pub fn poll(&mut self) -> Option<UpdateStatus> {
        let result = match self.receiver.as_ref() {
            Some(receiver) => match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(
                    "The update-check worker stopped before returning a result.".to_owned(),
                )),
            },
            None => None,
        };

        if let Some(result) = result {
            self.receiver = None;
            self.status = match result {
                Ok(release) => {
                    let current = Version::parse(env!("CARGO_PKG_VERSION"))
                        .expect("Cargo package version must be valid SemVer");
                    if release.version > current {
                        UpdateStatus::UpdateAvailable { release }
                    } else {
                        UpdateStatus::UpToDate {
                            latest_version: release.version,
                        }
                    }
                }
                Err(message) => UpdateStatus::Failed { message },
            };
            Some(self.status.clone())
        } else {
            None
        }
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .min(i64::MAX as u64) as i64
}

#[cfg(windows)]
fn curl_command() -> Command {
    use std::os::windows::process::CommandExt;
    // Avoid briefly opening a console window from the GUI application.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new("curl");
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

#[cfg(not(windows))]
fn curl_command() -> Command {
    Command::new("curl")
}

pub(super) fn fetch_latest_release() -> Result<ReleaseInfo, String> {
    // `curl` is present on current Windows, macOS, and common Linux installs.
    // `wget` is a fallback for minimal Linux environments. Keeping the updater
    // on system HTTP utilities avoids adding another TLS stack to the viewer.
    let body = match curl_command()
        .args([
            "--silent",
            "--show-error",
            "--location",
            "--connect-timeout",
            "5",
            "--max-time",
            "15",
            "--max-filesize",
            MAX_RELEASE_RESPONSE_BYTES_TEXT,
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--user-agent",
            concat!("Jpeg-Viewer/", env!("CARGO_PKG_VERSION")),
            "--header",
            "Accept: application/vnd.github+json",
            "--header",
            "X-GitHub-Api-Version: 2022-11-28",
            "--write-out",
            "\n__JPEG_VIEWER_HTTP_STATUS__:%{http_code}",
            LATEST_RELEASE_API,
        ])
        .output()
    {
        Ok(output) => release_body_from_curl(output)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => fetch_with_wget()?,
        Err(error) => {
            return Err(format!(
                "Could not start curl for the update check: {error}"
            ));
        }
    };

    parse_release_response(&body)
}

fn release_body_from_curl(output: std::process::Output) -> Result<Vec<u8>, String> {
    if !output.status.success() {
        let details = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if details.is_empty() {
            format!("The HTTPS request failed ({})", output.status)
        } else {
            format!("The HTTPS request failed: {details}")
        });
    }

    let stdout = String::from_utf8(output.stdout)
        .map_err(|_| "GitHub returned a response that was not valid UTF-8.".to_owned())?;
    let (body, status) = stdout
        .rsplit_once(HTTP_STATUS_MARKER)
        .ok_or_else(|| "The update server response did not include an HTTP status.".to_owned())?;
    let status = status
        .trim()
        .parse::<u16>()
        .map_err(|_| "The update server returned an invalid HTTP status.".to_owned())?;

    if status != 200 {
        let message = serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|value| value.get("message")?.as_str().map(str::to_owned));
        return Err(match message {
            Some(message) => format!("GitHub returned HTTP {status}: {message}"),
            None => format!("GitHub returned HTTP {status} while checking for updates."),
        });
    }
    if body.len() > MAX_RELEASE_RESPONSE_BYTES {
        return Err("The GitHub release response exceeded the 1 MiB size limit.".to_owned());
    }

    Ok(body.as_bytes().to_vec())
}

fn fetch_with_wget() -> Result<Vec<u8>, String> {
    let output = wget_command()
        .args([
            "--quiet",
            "--timeout=15",
            "--tries=1",
            "--max-redirect=5",
            "--user-agent",
            concat!("Jpeg-Viewer/", env!("CARGO_PKG_VERSION")),
            "--header=Accept: application/vnd.github+json",
            "--header=X-GitHub-Api-Version: 2022-11-28",
            "--output-document=-",
            LATEST_RELEASE_API,
        ])
        .output()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                "Could not check for updates because neither `curl` nor `wget` is installed or available on PATH. Open the official GitHub Releases page to check manually.".to_owned()
            } else {
                format!("Could not start wget for the update check: {error}")
            }
        })?;

    if !output.status.success() {
        let details = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if details.is_empty() {
            format!("The HTTPS request through wget failed ({})", output.status)
        } else {
            format!("The HTTPS request through wget failed: {details}")
        });
    }

    if output.stdout.len() > MAX_RELEASE_RESPONSE_BYTES {
        return Err("The GitHub release response exceeded the 1 MiB size limit.".to_owned());
    }

    Ok(output.stdout)
}

#[cfg(windows)]
fn wget_command() -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new("wget");
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

#[cfg(not(windows))]
fn wget_command() -> Command {
    Command::new("wget")
}

fn valid_release_asset(name: &str, download_url: &str) -> bool {
    // Never execute or install an asset hosted outside the official repository's
    // GitHub release-download namespace.
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && download_url
            .starts_with("https://github.com/MobinWeekend/Jpeg-Viewer/releases/download/")
}

fn parse_release_response(body: &[u8]) -> Result<ReleaseInfo, String> {
    let value: serde_json::Value = serde_json::from_slice(body)
        .map_err(|error| format!("Could not parse the GitHub release response: {error}"))?;

    if value.get("draft").and_then(serde_json::Value::as_bool) == Some(true)
        || value.get("prerelease").and_then(serde_json::Value::as_bool) == Some(true)
    {
        return Err("GitHub did not return a stable release.".to_owned());
    }

    let tag_name = value
        .get("tag_name")
        .and_then(serde_json::Value::as_str)
        .filter(|tag| !tag.trim().is_empty())
        .ok_or_else(|| "GitHub's release response did not contain a version tag.".to_owned())?
        .to_owned();
    let version_text = tag_name
        .strip_prefix('v')
        .or_else(|| tag_name.strip_prefix('V'))
        .unwrap_or(&tag_name);
    let version = Version::parse(version_text).map_err(|error| {
        format!("The GitHub release tag `{tag_name}` is not a valid stable version: {error}")
    })?;

    let url = value
        .get("html_url")
        .and_then(serde_json::Value::as_str)
        .filter(|url| url.starts_with(OFFICIAL_RELEASE_PREFIX))
        .ok_or_else(|| "GitHub returned an unexpected release URL.".to_owned())?
        .to_owned();

    let title = value
        .get("name")
        .and_then(serde_json::Value::as_str)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(&tag_name)
        .to_owned();
    let published_at = value
        .get("published_at")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    // GitHub returns an array of asset objects. Cached release metadata stores
    // the same verified assets as a filename-to-URL map, so accept both shapes.
    let assets = if let Some(release_assets) =
        value.get("assets").and_then(serde_json::Value::as_array)
    {
        release_assets
            .iter()
            .filter_map(|asset| {
                let name = asset.get("name")?.as_str()?.trim();
                let download_url = asset.get("browser_download_url")?.as_str()?;
                valid_release_asset(name, download_url)
                    .then(|| (name.to_owned(), download_url.to_owned()))
            })
            .collect()
    } else if let Some(cached_assets) = value.get("assets").and_then(serde_json::Value::as_object) {
        cached_assets
            .iter()
            .filter_map(|(name, download_url)| {
                let name = name.trim();
                let download_url = download_url.as_str()?;
                valid_release_asset(name, download_url)
                    .then(|| (name.to_owned(), download_url.to_owned()))
            })
            .collect()
    } else {
        HashMap::new()
    };
    let (digests, sizes) = parse_asset_integrity(&value);

    Ok(ReleaseInfo {
        version,
        tag_name,
        title,
        url,
        published_at,
        assets,
        digests,
        sizes,
    })
}

/// Reads per-asset integrity data from either GitHub's asset array or the
/// filename-keyed maps written by `ReleaseInfo::to_settings_json`.
fn parse_asset_integrity(
    value: &serde_json::Value,
) -> (HashMap<String, String>, HashMap<String, u64>) {
    let mut digests = HashMap::new();
    let mut sizes = HashMap::new();
    if let Some(assets) = value.get("assets").and_then(serde_json::Value::as_array) {
        for asset in assets {
            let Some(name) = asset.get("name").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let name = name.trim();
            if let Some(digest) = asset.get("digest").and_then(sha256_digest) {
                digests.insert(name.to_owned(), digest);
            }
            if let Some(size) = asset.get("size").and_then(serde_json::Value::as_u64) {
                sizes.insert(name.to_owned(), size);
            }
        }
    } else {
        if let Some(cached) = value.get("digests").and_then(serde_json::Value::as_object) {
            for (name, digest) in cached {
                if let Some(digest) = sha256_digest(digest) {
                    digests.insert(name.clone(), digest);
                }
            }
        }
        if let Some(cached) = value.get("sizes").and_then(serde_json::Value::as_object) {
            for (name, size) in cached {
                if let Some(size) = size.as_u64() {
                    sizes.insert(name.clone(), size);
                }
            }
        }
    }
    (digests, sizes)
}

/// Accepts GitHub's `sha256:<hex>` form and the bare cached hexadecimal form.
fn sha256_digest(value: &serde_json::Value) -> Option<String> {
    let text = value.as_str()?;
    let hex = text.strip_prefix("sha256:").unwrap_or(text);
    (hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| hex.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::parse_release_response;

    #[test]
    fn parses_a_tagged_stable_release() {
        let response = br#"{
            "tag_name": "v1.2.3",
            "name": "JPEG Viewer 1.2.3",
            "html_url": "https://github.com/MobinWeekend/Jpeg-Viewer/releases/tag/v1.2.3",
            "published_at": "2026-11-20T12:00:00Z",
            "assets": [{
                "name": "JPEG-Viewer-Windows-x64.exe",
                "browser_download_url": "https://github.com/MobinWeekend/Jpeg-Viewer/releases/download/v1.2.3/JPEG-Viewer-Windows-x64.exe"
            }],
            "draft": false,
            "prerelease": false
        }"#;

        let release = parse_release_response(response).expect("valid release should parse");
        assert_eq!(release.version.to_string(), "1.2.3");
        assert_eq!(release.tag_name, "v1.2.3");
        assert_eq!(release.title, "JPEG Viewer 1.2.3");
        assert_eq!(
            release
                .assets
                .get("JPEG-Viewer-Windows-x64.exe")
                .map(String::as_str),
            Some(
                "https://github.com/MobinWeekend/Jpeg-Viewer/releases/download/v1.2.3/JPEG-Viewer-Windows-x64.exe"
            )
        );
    }

    #[test]
    fn cached_release_reference_round_trips() {
        let response = br#"{
            "tag_name": "v1.2.3",
            "name": "JPEG Viewer 1.2.3",
            "html_url": "https://github.com/MobinWeekend/Jpeg-Viewer/releases/tag/v1.2.3",
            "assets": [{
                "name": "JPEG-Viewer-Linux-x64.AppImage",
                "browser_download_url": "https://github.com/MobinWeekend/Jpeg-Viewer/releases/download/v1.2.3/JPEG-Viewer-Linux-x64.AppImage"
            }],
            "draft": false,
            "prerelease": false
        }"#;
        let release = parse_release_response(response).expect("valid release should parse");
        let cached = release.to_settings_json();
        let restored = parse_release_response(cached.as_bytes())
            .expect("saved release reference should parse again");

        assert_eq!(restored.version, release.version);
        assert_eq!(restored.url, release.url);
        assert_eq!(restored.assets, release.assets);
    }

    #[test]
    fn asset_digest_and_size_survive_the_settings_cache() {
        let digest = "a".repeat(64);
        let response = format!(
            r#"{{
                "tag_name": "v1.2.3",
                "html_url": "https://github.com/MobinWeekend/Jpeg-Viewer/releases/tag/v1.2.3",
                "assets": [{{
                    "name": "app.zip",
                    "browser_download_url": "https://github.com/MobinWeekend/Jpeg-Viewer/releases/download/v1.2.3/app.zip",
                    "digest": "sha256:{digest}",
                    "size": 42
                }}]
            }}"#
        );
        let release = parse_release_response(response.as_bytes()).expect("should parse");
        let restored = parse_release_response(release.to_settings_json().as_bytes())
            .expect("cache should parse");
        assert_eq!(restored.digests.get("app.zip"), Some(&digest));
        assert_eq!(restored.sizes.get("app.zip"), Some(&42));
    }

    #[test]
    fn rejects_non_github_release_urls() {
        let response = br#"{
            "tag_name": "v1.2.3",
            "html_url": "https://example.com/releases/v1.2.3",
            "draft": false,
            "prerelease": false
        }"#;

        let error = parse_release_response(response).expect_err("external URL must be rejected");
        assert!(error.contains("unexpected release URL"));
    }

    #[test]
    fn rejects_prereleases() {
        let response = br#"{
            "tag_name": "v1.2.3-rc.1",
            "html_url": "https://github.com/MobinWeekend/Jpeg-Viewer/releases/tag/v1.2.3-rc.1",
            "draft": false,
            "prerelease": true
        }"#;

        let error = parse_release_response(response).expect_err("prerelease must be rejected");
        assert!(error.contains("stable release"));
    }
}
