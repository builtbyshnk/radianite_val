#[cfg(any(all(windows, target_arch = "x86_64"), test))]
mod signed;

#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) use signed::{download, DownloadProgress};

use std::time::Duration;

#[cfg(not(all(windows, target_arch = "x86_64")))]
use semver::Version;
use serde::Deserialize;

pub const CAN_INSTALL: bool = cfg!(all(windows, target_arch = "x86_64"));
pub const URL: &str = "https://github.com/builtbyshnk/radianite_val/releases";

#[derive(Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    pub body: Option<String>,
    #[cfg(all(windows, target_arch = "x86_64"))]
    #[serde(skip)]
    pub(crate) installer: Option<signed::Installer>,
    pub published_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
pub async fn check() -> Result<Option<Release>, String> {
    let current = Version::parse(env!("CARGO_PKG_VERSION")).map_err(|err| err.to_string())?;
    let release = fetch("latest").await?;
    let latest =
        Version::parse(release.tag_name.trim_start_matches('v')).map_err(|err| err.to_string())?;
    Ok((latest > current).then_some(release))
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub async fn check() -> Result<Option<Release>, String> {
    signed::check().await
}

pub async fn notes() -> Result<Release, String> {
    fetch(concat!("tags/v", env!("CARGO_PKG_VERSION"))).await
}

async fn fetch(path: &str) -> Result<Release, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("Radianite")
        .build()
        .map_err(|err| err.to_string())?
        .get(format!(
            "https://api.github.com/repos/builtbyshnk/radianite_val/releases/{path}"
        ))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|err| err.to_string())?
        .json::<Release>()
        .await
        .map_err(|err| err.to_string())
}
