//! Asks GitHub for the newest release, and downloads its installer. Nothing about this PC is sent.

use std::time::Duration;

use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

const ANSWER: Duration = Duration::from_secs(30);
const DOWNLOAD: Duration = Duration::from_secs(15 * 60);

/// Where releases come from.
pub struct Source {
    /// The address of the repository, without a slash at the end.
    pub repository: String,
    /// What `tauri signer generate` wrote into the `.pub` file.
    pub public_key: String,
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum Failure {
    #[error("WTFSONOS could not find out about new versions. It asks again later.")]
    NoAnswer,
    #[error("{0}")]
    Refused(String),
}

impl Source {
    /// The releases of this project, and the key in `tauri.conf.json`.
    pub fn published<R: Runtime>(app: &AppHandle<R>) -> Self {
        Self {
            repository: env!("CARGO_PKG_REPOSITORY").to_owned(),
            public_key: public_key(app).to_owned(),
        }
    }

    /// The newest release, if it is newer than this version. GitHub's `latest` address skips drafts
    /// and pre-releases.
    pub async fn newest<R: Runtime>(&self, app: &AppHandle<R>) -> Result<Option<Release>, Failure> {
        let address = format!("{}/releases/latest/download/latest.json", self.repository);
        let secure = address.starts_with("https:");
        let find = async {
            app.updater_builder()
                .endpoints(vec![address.parse()?])?
                .pubkey(&self.public_key)
                .timeout(ANSWER)
                // Also refuses to be sent on to an address that is not encrypted.
                .configure_client(move |client| client.https_only(secure))
                .version_comparator(|current, release| {
                    release.version > current && release.version.pre.is_empty()
                })
                .build()?
                .check()
                .await
        };
        let found: Result<Option<Update>, Error> = find.await;
        let Some(mut update) = found.map_err(no_answer)? else { return Ok(None) };
        update.timeout = Some(DOWNLOAD);
        let expected = format!("{}/releases/download/v{}/", self.repository, update.version);
        if !update.download_url.as_str().starts_with(&expected) {
            return Err(Failure::Refused(format!(
                "Version {} was refused, because it is not a release of this project.",
                update.version
            )));
        }
        Ok(Some(Release(update)))
    }
}

/// Being offline is no news. A release that cannot be read is a mistake of ours, so it goes to the log.
fn no_answer(error: Error) -> Failure {
    if !matches!(error, Error::Reqwest(_) | Error::ReleaseNotFound) {
        tracing::warn!("the newest release cannot be read: {error}");
    }
    Failure::NoAnswer
}

/// Empty until the owner of the repository has made a key.
pub fn public_key<R: Runtime>(app: &AppHandle<R>) -> &str {
    let updater = app.config().plugins.0.get("updater");
    updater.and_then(|updater| updater["pubkey"].as_str()).unwrap_or_default()
}

/// A newer version.
pub struct Release(Update);

impl Release {
    pub fn version(&self) -> &str {
        &self.0.version
    }

    /// The installer, after its signature proved right for this version.
    pub async fn download(&self) -> Result<Vec<u8>, Failure> {
        self.0.download(|_, _| {}, || {}).await.map_err(|error| match error {
            Error::Network(_) | Error::Reqwest(_) => Failure::NoAnswer,
            // The signature is wrong, or made for another version.
            _ => Failure::Refused(format!(
                "Version {} was refused, because its signature is not right.",
                self.version()
            )),
        })
    }
}
