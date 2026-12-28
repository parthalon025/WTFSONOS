//! Asks GitHub for the newest release, and downloads its installer. Nothing about this PC is sent.
//!
//! There is no signing key: the installer must have the SHA-256 checksum that the release names,
//! and both come over HTTPS from the one repository that is compiled in.

use std::time::Duration;

use reqwest::{Client, Response, StatusCode};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};

const ANSWER: Duration = Duration::from_secs(30);
const DOWNLOAD: Duration = Duration::from_secs(15 * 60);
/// Many times the size of the installer. What is larger is not one.
const LARGEST_PACKAGE: usize = 200 * 1024 * 1024;
const LARGEST_MANIFEST: usize = 64 * 1024;

/// Where releases come from.
pub struct Source {
    /// The address of the repository, without a slash at the end.
    pub repository: String,
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum Failure {
    #[error("WTFSONOS could not find out about new versions. It asks again later.")]
    NoAnswer,
    #[error("{0}")]
    Refused(String),
}

/// `latest.json` of a release, which `scripts/release-manifest.mjs` writes.
#[derive(Deserialize)]
struct Manifest {
    version: Version,
    url: String,
    sha256: String,
}

impl Source {
    /// The releases of this project.
    pub fn published() -> Self {
        Self { repository: env!("CARGO_PKG_REPOSITORY").to_owned() }
    }

    /// The newest release, if it is newer than this version. GitHub's `latest` address skips drafts
    /// and pre-releases.
    pub async fn newest(&self) -> Result<Option<Release>, Failure> {
        let client = Client::builder()
            // Also refuses to be sent on to an address that is not encrypted.
            .https_only(self.repository.starts_with("https:"))
            .user_agent("wtfsonos-updater")
            .build()
            .map_err(|error| unreadable(&error))?;
        let address = format!("{}/releases/latest/download/latest.json", self.repository);
        let answer = client.get(address).timeout(ANSWER).send().await;
        let answer = answer.map_err(|_| Failure::NoAnswer)?;
        // No release yet.
        if answer.status() != StatusCode::OK {
            return Err(Failure::NoAnswer);
        }
        let body = read(answer, LARGEST_MANIFEST).await?.ok_or_else(|| unreadable(&"too long"))?;
        let manifest: Manifest =
            serde_json::from_slice(&body).map_err(|error| unreadable(&error))?;

        let current = Version::parse(super::VERSION).map_err(|error| unreadable(&error))?;
        if manifest.version <= current || !manifest.version.pre.is_empty() {
            return Ok(None);
        }
        let expected = format!("{}/releases/download/v{}/", self.repository, manifest.version);
        let file = manifest.url.strip_prefix(&expected);
        if !file.is_some_and(|file| !file.is_empty() && !file.contains(['/', '\\', '?', '#', '%']))
        {
            return Err(Failure::Refused(format!(
                "Version {} was refused, because it is not a release of this project.",
                manifest.version
            )));
        }
        Ok(Some(Release {
            version: manifest.version.to_string(),
            url: manifest.url,
            sha256: manifest.sha256.to_ascii_lowercase(),
            client,
        }))
    }
}

/// Being offline is no news. A release that cannot be read is a mistake of ours, so it goes to the log.
fn unreadable(error: &dyn std::fmt::Display) -> Failure {
    tracing::warn!("the newest release cannot be read: {error}");
    Failure::NoAnswer
}

/// The whole answer, or None when it is larger than that.
async fn read(mut answer: Response, largest: usize) -> Result<Option<Vec<u8>>, Failure> {
    let mut body = Vec::new();
    while let Some(part) = answer.chunk().await.map_err(|_| Failure::NoAnswer)? {
        if body.len() + part.len() > largest {
            return Ok(None);
        }
        body.extend_from_slice(&part);
    }
    Ok(Some(body))
}

/// A newer version.
pub struct Release {
    version: String,
    url: String,
    sha256: String,
    client: Client,
}

impl Release {
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The installer, after its checksum proved to be the one of this release.
    pub async fn download(&self) -> Result<Vec<u8>, Failure> {
        let answer = self.client.get(&self.url).timeout(DOWNLOAD).send().await;
        let answer = answer.map_err(|_| Failure::NoAnswer)?;
        if answer.status() != StatusCode::OK {
            return Err(Failure::NoAnswer);
        }
        let package = read(answer, LARGEST_PACKAGE).await?;
        package.filter(|package| checksum(package) == self.sha256).ok_or_else(|| {
            Failure::Refused(format!(
                "Version {} was refused, because its checksum is not right.",
                self.version
            ))
        })
    }
}

/// SHA-256 in lower-case hexadecimal, as in `SHA256SUMS.txt`.
fn checksum(package: &[u8]) -> String {
    Sha256::digest(package).iter().map(|byte| format!("{byte:02x}")).collect()
}
