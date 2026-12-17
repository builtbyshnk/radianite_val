use std::{collections::HashMap, io::Read};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use minisign_verify::{PublicKey, Signature};
use reqwest::Url;
use semver::Version;
use serde::Deserialize;

// The same trust root as the previous Windows updater.
const PUBLIC_KEY: &str = "RWRt/G7KUkOaBTRdydz+ZJz/vk9RuEQgjHetuYW08vyJYnuqzQqrSB8I";
const ASSET_PREFIX: &str = "/repos/builtbyshnk/radianite_val/releases/assets/";
const WINDOWS_PLATFORM: &str = "windows-x86_64";
const MAX_INSTALLER_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Deserialize)]
struct Manifest {
    version: String,
    notes: Option<String>,
    pub_date: Option<chrono::DateTime<chrono::Utc>>,
    platforms: HashMap<String, Installer>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct Installer {
    url: String,
    signature: String,
}

fn newer_installer(
    mut manifest: Manifest,
    current: &Version,
) -> Result<Option<(super::Release, Installer)>, String> {
    let version = parse_version(&manifest.version)?;
    if !version.cmp_precedence(current).is_gt() {
        return Ok(None);
    }

    let installer = manifest
        .platforms
        .remove(WINDOWS_PLATFORM)
        .ok_or("The release has no signed Windows x64 installer.")?;
    let url = Url::parse(&installer.url).map_err(|error| error.to_string())?;
    let github_release = url.host_str() == Some("github.com")
        && url.path().starts_with(&format!(
            "/builtbyshnk/radianite_val/releases/download/v{version}/"
        ))
        && url.path().ends_with(".exe");
    let github_asset = url.host_str() == Some("api.github.com")
        && url
            .path()
            .strip_prefix(ASSET_PREFIX)
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()));
    if url.scheme() != "https"
        || !(github_release || github_asset)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("The update manifest contains an invalid installer URL.".into());
    }
    decode_signature(&installer.signature)?;

    Ok(Some((
        super::Release {
            tag_name: format!("v{version}"),
            body: manifest.notes,
            published_at: manifest.pub_date,
            #[cfg(all(windows, target_arch = "x86_64"))]
            installer: None,
        },
        installer,
    )))
}

fn parse_version(value: &str) -> Result<Version, String> {
    Version::parse(value.trim_start_matches('v')).map_err(|error| error.to_string())
}

fn decode_signature(encoded: &str) -> Result<Signature, String> {
    let bytes = STANDARD
        .decode(encoded.trim())
        .map_err(|error| error.to_string())?;
    let lines = std::str::from_utf8(&bytes).map_err(|error| error.to_string())?;
    Signature::decode(lines).map_err(|error| error.to_string())
}

fn verify(
    mut reader: impl Read,
    key: &PublicKey,
    signature: &Signature,
    version: &Version,
) -> Result<(), String> {
    let mut verifier = key
        .verify_stream(signature)
        .map_err(|error| error.to_string())?;
    let mut buffer = [0; 64 * 1024];
    let mut size = 0;
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        size += count as u64;
        if size > MAX_INSTALLER_BYTES {
            return Err("The update installer is too large.".into());
        }
        verifier.update(&buffer[..count]);
    }
    verifier.finalize().map_err(|error| error.to_string())?;

    // The trusted comment is authenticated by minisign's global signature.
    let signed_version = signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"))
        .ok_or("The installer signature has no release version.")?;
    if parse_version(signed_version)? != *version {
        return Err("The installer signature is for a different release version.".into());
    }
    Ok(())
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod windows {
    use std::{
        fs::{File, OpenOptions},
        io::Write,
        os::windows::fs::OpenOptionsExt as _,
        process::{self, Command},
        time::{Duration, Instant},
    };

    use tempfile::{Builder, TempPath};
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

    use super::*;

    const MANIFEST_URL: &str =
        "https://github.com/builtbyshnk/radianite_val/releases/latest/download/latest.json";
    const MAX_MANIFEST_BYTES: usize = 1024 * 1024;

    fn client(timeout: Duration) -> Result<reqwest::Client, String> {
        reqwest::Client::builder()
            .https_only(true)
            .user_agent("Radianite")
            .connect_timeout(Duration::from_secs(12))
            .read_timeout(Duration::from_secs(20))
            .timeout(timeout)
            .build()
            .map_err(|error| error.to_string())
    }

    pub(crate) async fn check() -> Result<Option<crate::releases::Release>, String> {
        let mut response = client(Duration::from_secs(20))?
            .get(MANIFEST_URL)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|error| error.to_string())?;
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
            if body.len() + chunk.len() > MAX_MANIFEST_BYTES {
                return Err("The update manifest is too large.".into());
            }
            body.extend_from_slice(&chunk);
        }
        let manifest = serde_json::from_slice(&body).map_err(|error| error.to_string())?;
        let current = parse_version(env!("CARGO_PKG_VERSION"))?;
        Ok(
            newer_installer(manifest, &current)?.map(|(mut release, installer)| {
                release.installer = Some(installer);
                release
            }),
        )
    }

    pub(crate) enum DownloadProgress {
        Receiving { bytes: u64, total: Option<u64> },
        Verifying,
    }

    pub(crate) struct VerifiedInstaller {
        // Keep the verified file open without write or delete sharing through CreateProcess.
        _locked_file: File,
        path: TempPath,
    }

    impl VerifiedInstaller {
        pub(crate) fn launch(mut self) -> Result<(), String> {
            Command::new(&*self.path)
                .args(["/UPDATE", "/P", "/R"])
                .arg(format!("/WAITPID={}", process::id()))
                .spawn()
                .map_err(|error| error.to_string())?;
            self.path.disable_cleanup(true);
            Ok(())
        }
    }

    pub(crate) async fn download(
        release: crate::releases::Release,
        mut report: impl FnMut(DownloadProgress),
    ) -> Result<VerifiedInstaller, String> {
        let version = parse_version(&release.tag_name)?;
        let installer = release
            .installer
            .ok_or("No signed installer is available.")?;
        let signature = decode_signature(&installer.signature)?;
        let key = PublicKey::from_base64(PUBLIC_KEY).map_err(|error| error.to_string())?;
        let mut response = client(Duration::from_secs(15 * 60))?
            .get(installer.url)
            .header(reqwest::header::ACCEPT, "application/octet-stream")
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|error| error.to_string())?;
        let total = response.content_length();
        let mut bytes = 0;
        let mut report_at = Instant::now();
        let mut file = Builder::new()
            .prefix("radianite-update-")
            .suffix(".exe")
            .tempfile()
            .map_err(|error| error.to_string())?;
        while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
            bytes += chunk.len() as u64;
            if bytes > MAX_INSTALLER_BYTES {
                return Err("The update installer is too large.".into());
            }
            file.write_all(&chunk).map_err(|error| error.to_string())?;
            if report_at.elapsed() >= Duration::from_millis(100) {
                report(DownloadProgress::Receiving { bytes, total });
                report_at = Instant::now();
            }
        }

        report(DownloadProgress::Verifying);
        let path = file.into_temp_path();
        tokio::task::spawn_blocking(move || {
            let mut locked_file = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(&path)
                .map_err(|error| error.to_string())?;
            verify(&mut locked_file, &key, &signature, &version)?;
            Ok(VerifiedInstaller {
                path,
                _locked_file: locked_file,
            })
        })
        .await
        .map_err(|error| error.to_string())?
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) use windows::{check, download, DownloadProgress};

#[cfg(test)]
mod tests {
    use super::*;

    // Generated with the CLI signer and a disposable key, using --app-version 9.8.7.
    const TEST_KEY: &str = "RWTA2pMsZasH2KZzjU3PzChIk0WQRKqaVU8dgnvhV/Kjy4CqkD0FX7XM";
    const TEST_SIGNATURE: &str = concat!(
        "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUQTJw",
        "TXNaYXNIMk1IM2Eva3hXdmFBeXF0aUZrenIwdlFncmNvOXJ6WlNHVHAxWHJkYUwrUFAzaTdsZVJ3",
        "eDVKTFdxemxIQ3JheHZZWDQrd1A3N0llNWlFT1RidkN4ZkFNPQp0cnVzdGVkIGNvbW1lbnQ6IHRp",
        "bWVzdGFtcDoxNzk3NDI1ODUwCWZpbGU6YXJ0aWZhY3QuZXhlCXZlcnNpb246OS44LjcKOFZnOXN2",
        "WURQZW1wazVkTWRXQUZUa1MxbmJOMWdPdWk0c1FpY2pEaEVMMDZ4Mzd2WnFnLzBqN2pMcFd4ZDRx",
        "LyswK2l1cllwRDA2ZXB6MG1jZ0hYQUE9PQo=",
    );
    const PAYLOAD: &[u8] = b"Radianite updater test payload\n";

    #[test]
    fn verifies_both_installer_content_and_release_version() {
        let key = PublicKey::from_base64(TEST_KEY).unwrap();
        let signature = decode_signature(TEST_SIGNATURE).unwrap();
        let version = Version::new(9, 8, 7);
        verify(PAYLOAD, &key, &signature, &version).unwrap();
        assert!(verify(&b"modified installer"[..], &key, &signature, &version).is_err());
        assert!(verify(PAYLOAD, &key, &signature, &Version::new(9, 8, 8)).is_err());
        let production_key = PublicKey::from_base64(PUBLIC_KEY).unwrap();
        assert!(verify(PAYLOAD, &production_key, &signature, &version).is_err());
    }

    #[test]
    fn only_offers_newer_releases_with_a_valid_windows_installer_entry() {
        let manifest = |version: &str, platform: &str, url: &str, signature: &str| {
            serde_json::from_value(serde_json::json!({
                "version": version,
                "notes": "Update notes",
                "pub_date": "2026-12-10T17:50:39Z",
                "platforms": { (platform): { "url": url, "signature": signature } }
            }))
            .unwrap()
        };
        let valid = "https://api.github.com/repos/builtbyshnk/radianite_val/releases/assets/123";
        let current = Version::new(9, 8, 6);
        let (release, installer) = newer_installer(
            manifest("9.8.7", WINDOWS_PLATFORM, valid, TEST_SIGNATURE),
            &current,
        )
        .unwrap()
        .unwrap();
        assert_eq!(release.tag_name, "v9.8.7");
        assert_eq!(release.body.as_deref(), Some("Update notes"));
        assert_eq!(installer.url, valid);

        for version in ["9.8.5", "9.8.6", "9.8.6+rebuild"] {
            assert!(newer_installer(
                manifest(version, WINDOWS_PLATFORM, valid, TEST_SIGNATURE),
                &current
            )
            .unwrap()
            .is_none());
        }
        assert!(newer_installer(
            manifest("9.8.7", "linux-x86_64", valid, TEST_SIGNATURE),
            &current
        )
        .is_err());
        assert!(newer_installer(manifest("9.8.7", WINDOWS_PLATFORM, valid, ""), &current).is_err());
        for invalid in [
            "http://api.github.com/repos/builtbyshnk/radianite_val/releases/assets/123",
            "https://github.com/builtbyshnk/radianite_val/releases/download/v9.8.6/setup.exe",
            "https://api.github.com/repos/other/project/releases/assets/123",
            "https://example.com/setup.exe",
        ] {
            assert!(newer_installer(
                manifest("9.8.7", WINDOWS_PLATFORM, invalid, TEST_SIGNATURE),
                &current
            )
            .is_err());
        }
    }

    #[test]
    #[ignore = "requires a signed release installer and its detached signature"]
    fn verifies_release_artifact_with_the_pinned_key() {
        let path = std::env::var("SETUP").expect("SETUP installer path");
        let version =
            parse_version(&std::env::var("VERSION").expect("VERSION release version")).unwrap();
        let key = PublicKey::from_base64(PUBLIC_KEY).unwrap();
        let signature =
            decode_signature(&std::fs::read_to_string(format!("{path}.sig")).unwrap()).unwrap();
        verify(
            std::fs::File::open(path).unwrap(),
            &key,
            &signature,
            &version,
        )
        .unwrap();
    }
}
