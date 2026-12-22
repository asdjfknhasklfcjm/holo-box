//! Stable GitHub releases only. No API tokens, feed configuration or user data.
use semver::Version;
use serde::{Deserialize, Serialize};
use std::time::Duration;

const REPO: &str = "asdjfknhasklfcjm/holo-box";
const BAD: &str = "release";
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    current: String,
    latest: String,
    newer: bool,
    notes: String,
    download: Option<String>,
    size: u64,
    verified_download: bool,
    #[serde(skip)]
    digest: Option<String>,
}
fn asset(os: &str) -> &'static str {
    match os {
        "macos" => "Holo-Box-macOS-arm64.zip",
        "windows" => "Holo-Box-Windows-x64-Setup.exe",
        "android" => "Holo-Box-Android.apk",
        "ios" => "Holo-Box-iPhone-unsigned.ipa",
        _ => "",
    }
}
fn select(release: Release, os: &str, current: &str) -> Result<Check, &'static str> {
    let tag = release.tag_name;
    let latest = Version::parse(tag.strip_prefix('v').ok_or(BAD)?).map_err(|_| BAD)?;
    if release.draft || release.prerelease || !latest.pre.is_empty() || !latest.build.is_empty() {
        return Err(BAD);
    }
    let newer = latest > Version::parse(current).map_err(|_| BAD)?;
    let name = asset(os);
    let file = release.assets.into_iter().find(|a| {
        newer
            && !name.is_empty()
            && a.name == name
            && a.state == "uploaded"
            && (1..=1_073_741_824).contains(&a.size)
    });
    let size = file.as_ref().map_or(0, |a| a.size);
    let digest = file
        .as_ref()
        .and_then(|a| a.digest.as_deref()?.strip_prefix("sha256:"))
        .filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase);
    let root = format!("https://github.com/{REPO}/releases");
    Ok(Check {
        current: current.into(),
        latest: latest.to_string(),
        newer,
        notes: format!("{root}/tag/{tag}"),
        download: file.map(|_| format!("{root}/download/{tag}/{name}")),
        size,
        verified_download: digest.is_some() && matches!(os, "windows" | "macos"),
        digest,
    })
}

#[tauri::command]
pub async fn check_release() -> Result<Check, &'static str> {
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Holo-Box-Updates")
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| BAD)?;
    let response = client
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases/latest"
        ))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|_| "offline")?;
    if matches!(response.status().as_u16(), 403 | 429) {
        // Shared Internet connections can exhaust GitHub’s anonymous API quota.
        // The public latest link is version-only. Never infer a file or digest.
        let redirect = client
            .get(format!("https://github.com/{REPO}/releases/latest"))
            .send()
            .await
            .map_err(|_| "limit")?;
        if !redirect.status().is_redirection() {
            return Err("limit");
        }
        let tag = redirect
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix(&format!("https://github.com/{REPO}/releases/tag/")))
            .ok_or("limit")?;
        return select(
            Release {
                tag_name: tag.into(),
                draft: false,
                prerelease: false,
                assets: Vec::new(),
            },
            std::env::consts::OS,
            env!("CARGO_PKG_VERSION"),
        );
    }
    if !response.status().is_success() {
        return Err(BAD);
    }
    let bytes = crate::response::limited(response, 1024 * 1024, BAD)
        .await
        .map_err(|_| BAD)?;
    select(
        serde_json::from_slice(&bytes).map_err(|_| BAD)?,
        std::env::consts::OS,
        env!("CARGO_PKG_VERSION"),
    )
}

// Recheck after consent. Never trust a caller-supplied URL or run the binary.
#[tauri::command]
pub async fn download_release(
    gui: tauri::AppHandle,
    version: String,
) -> Result<String, &'static str> {
    use sha2::{Digest, Sha256};
    use tauri::Manager;
    use tokio::io::AsyncWriteExt;
    let check = check_release().await?;
    if version != check.latest || !check.verified_download {
        return Err(BAD);
    }
    let digest = check.digest.ok_or(BAD)?;
    let mut response = reqwest::Client::builder()
        .https_only(true)
        .user_agent("Holo-Box-Updates")
        .timeout(Duration::from_secs(600))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() < 4
                && matches!(
                    attempt.url().host_str(),
                    Some(
                        "github.com"
                            | "release-assets.githubusercontent.com"
                            | "objects.githubusercontent.com"
                    )
                )
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|_| BAD)?
        .get(check.download.ok_or(BAD)?)
        .send()
        .await
        .map_err(|_| "offline")?;
    if !response.status().is_success() {
        return Err(BAD);
    }
    let nonce = getrandom::u64().map_err(|_| BAD)?;
    let dir = gui
        .path()
        .download_dir()
        .map_err(|_| BAD)?
        .join(format!("Holo Box {version} - {nonce:08x}"));
    tokio::fs::create_dir(&dir).await.map_err(|_| "disk")?;
    let temp = dir.join("download.part");
    let file = dir.join(asset(std::env::consts::OS));
    let outcome = async {
        let mut f = tokio::fs::File::create_new(&temp)
            .await
            .map_err(|_| "disk")?;
        let mut len = 0u64;
        let mut hash = Sha256::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| "offline")? {
            len += chunk.len() as u64;
            if len > check.size {
                return Err("checksum");
            }
            hash.update(&chunk);
            f.write_all(&chunk).await.map_err(|_| "disk")?;
        }
        if len != check.size || hex::encode(hash.finalize()) != digest {
            return Err("checksum");
        }
        f.sync_all().await.map_err(|_| "disk")?;
        drop(f);
        tokio::fs::rename(&temp, &file).await.map_err(|_| "disk")?;
        Ok(file.to_string_lossy().into_owned())
    }
    .await;
    if outcome.is_err() {
        let _ = tokio::fs::remove_file(temp).await;
        let _ = tokio::fs::remove_dir(dir).await;
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(tag: &str) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                name: asset("android").into(),
                state: "uploaded".into(),
                size: 64,
                digest: None,
            }],
        }
    }
    #[test]
    fn stable_exact_asset_no_downgrades() {
        let result = select(sample("v1.10.0"), "android", "1.9.0").unwrap();
        assert!(
            result.newer
                && result
                    .download
                    .unwrap()
                    .ends_with("/v1.10.0/Holo-Box-Android.apk")
        );
        assert!(select(sample("v2.0.0"), "ios", "1.9.0")
            .unwrap()
            .download
            .is_none());
        for bad in ["v1.0.0", "v1.9.0"] {
            assert!(!select(sample(bad), "android", "1.9.0").unwrap().newer)
        }
        for bad in ["v2.0.0-rc.1", "v9.0.0/other", "v3.0.0+dev", "1.2"] {
            assert!(select(sample(bad), "android", "1.9.0").is_err())
        }
        let mut draft = sample("v2.0.0");
        draft.draft = true;
        assert!(select(draft, "android", "1.9.0").is_err());
    }
    #[tokio::test]
    #[ignore = "online check for the official public feed"]
    async fn online() {
        let result = check_release().await.unwrap();
        println!("latest {} current {}", result.latest, result.current);
    }
}
