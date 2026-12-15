use std::time::Duration;

use semver::Version;
use serde::Deserialize;

pub const URL: &str = "https://github.com/builtbyshnk/radianite_val/releases";

#[derive(Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    pub body: Option<String>,
}

pub async fn check() -> Result<Option<Release>, String> {
    let current = Version::parse(env!("CARGO_PKG_VERSION")).map_err(|err| err.to_string())?;
    let release = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("Radianite")
        .build()
        .map_err(|err| err.to_string())?
        .get("https://api.github.com/repos/builtbyshnk/radianite_val/releases/latest")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|err| err.to_string())?
        .json::<Release>()
        .await
        .map_err(|err| err.to_string())?;
    let latest =
        Version::parse(release.tag_name.trim_start_matches('v')).map_err(|err| err.to_string())?;
    Ok((latest > current).then_some(release))
}
