use crate::ui::{output::Output, progress::ProgressManager};
use anyhow::{Context, Result};
use reqwest::{Client, Url, redirect};
use sha2::{Digest, Sha256};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::path::Path;
use tokio::fs::File;
use tokio::io::AsyncWriteExt;

pub struct Downloader {
    client: Client,
    progress_manager: ProgressManager,
}

impl Downloader {
    pub fn new(output: Output) -> Result<Self> {
        let client = safe_http_client("pkmgr/1.0.0", std::time::Duration::from_secs(300))?;

        Ok(Self {
            client,
            progress_manager: output.progress_manager(),
        })
    }

    pub async fn download_file(&self, url: &str, dest: &Path) -> Result<()> {
        validate_public_url(url).await?;
        let response = self
            .client
            .get(url)
            .send()
            .await
            .context("Failed to send download request")?;
        let response = response
            .error_for_status()
            .context("Download server returned an unsuccessful status")?;

        let total_size = response.content_length().unwrap_or(0);

        let pb = self.progress_manager.create_download_bar(
            total_size,
            dest.file_name()
                .unwrap_or_default()
                .to_str()
                .unwrap_or("file"),
        );

        let staged = create_download_stage(dest)?;
        let mut file = File::from_std(staged.reopen()?);

        let mut downloaded = 0u64;
        let started = std::time::Instant::now();
        let mut stream = response.bytes_stream();

        use futures_util::StreamExt;

        while let Some(chunk) = stream.next().await {
            let chunk = chunk.context("Failed to download chunk")?;
            file.write_all(&chunk)
                .await
                .context("Failed to write chunk to file")?;

            downloaded += chunk.len() as u64;
            self.progress_manager.update_download_bar(
                &pb,
                dest.file_name()
                    .unwrap_or_default()
                    .to_str()
                    .unwrap_or("file"),
                downloaded,
                total_size,
                downloaded,
                started,
            );
        }

        file.flush().await?;
        file.sync_all().await?;
        drop(file);
        staged
            .persist(dest)
            .map_err(|error| error.error)
            .context("Failed to install completed download")?;
        pb.finish_with_message("Download complete");
        Ok(())
    }

    pub async fn download_with_checksum(
        &self,
        url: &str,
        dest: &Path,
        expected_checksum: Option<&str>,
    ) -> Result<()> {
        self.download_file(url, dest).await?;

        if let Some(expected) = expected_checksum {
            let actual = self.calculate_sha256(dest).await?;
            if actual != expected {
                anyhow::bail!("Checksum mismatch: expected {}, got {}", expected, actual);
            }
        }

        Ok(())
    }

    async fn calculate_sha256(&self, path: &Path) -> Result<String> {
        let mut file = tokio::fs::File::open(path).await?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0; 8192];

        use tokio::io::AsyncReadExt;

        loop {
            let n = file.read(&mut buffer).await?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
        }

        Ok(format!("{:x}", hasher.finalize()))
    }
}

pub fn safe_http_client(user_agent: &str, timeout: std::time::Duration) -> Result<Client> {
    Ok(Client::builder()
        .user_agent(user_agent)
        .timeout(timeout)
        .redirect(redirect::Policy::custom(|attempt| {
            if is_public_url_target(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("Redirect destination is not a public HTTP(S) host")
            }
        }))
        .build()?)
}

pub async fn validate_public_url(value: &str) -> Result<()> {
    let url = Url::parse(value).context("Invalid download URL")?;
    if !is_safe_url_shape(&url) {
        anyhow::bail!("Download URL must use HTTP(S) and a public host without credentials");
    }
    let host = url.host_str().context("Download URL has no host")?;
    let port = url
        .port_or_known_default()
        .context("Download URL has no valid port")?;
    if let Ok(address) = host.parse::<IpAddr>() {
        if is_public_ip(address) {
            return Ok(());
        }
        anyhow::bail!("Download URL resolves to a private or reserved address");
    }
    let addresses = tokio::net::lookup_host((host, port))
        .await
        .context("Could not resolve download host")?
        .collect::<Vec<_>>();
    if addresses.is_empty() || addresses.iter().any(|address| !is_public_ip(address.ip())) {
        anyhow::bail!("Download URL resolves to a private or reserved address");
    }
    Ok(())
}

fn is_public_url_target(url: &Url) -> bool {
    if !is_safe_url_shape(url) {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    if let Ok(address) = host.parse::<IpAddr>() {
        return is_public_ip(address);
    }
    let Some(port) = url.port_or_known_default() else {
        return false;
    };
    let Ok(addresses) = (host, port).to_socket_addrs() else {
        return false;
    };
    let addresses = addresses.collect::<Vec<_>>();
    !addresses.is_empty() && addresses.iter().all(|address| is_public_ip(address.ip()))
}

fn is_safe_url_shape(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    !(host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host.ends_with(".home")
        || host.ends_with(".lan")
        || host.ends_with(".test")
        || host.ends_with(".invalid")
        || host.ends_with(".example")
        || !host.contains('.') && host.parse::<IpAddr>().is_err())
}

fn is_public_ip(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_ipv4(address),
        IpAddr::V6(address) => is_public_ipv6(address),
    }
}

fn is_public_ipv4(address: Ipv4Addr) -> bool {
    let [first, second, third, _] = address.octets();
    !(first == 0
        || first == 10
        || first == 127
        || first >= 224
        || first == 169 && second == 254
        || first == 172 && (16..=31).contains(&second)
        || first == 192 && second == 168
        || first == 100 && (64..=127).contains(&second)
        || first == 192 && second == 0
        || first == 192 && second == 88 && third == 99
        || first == 198 && (18..=19).contains(&second)
        || first == 198 && second == 51 && third == 100
        || first == 203 && second == 0 && third == 113)
}

fn is_public_ipv6(address: Ipv6Addr) -> bool {
    if let Some(mapped) = address.to_ipv4_mapped() {
        return is_public_ipv4(mapped);
    }
    let segments = address.segments();
    segments[0] & 0xe000 == 0x2000 && !(segments[0] == 0x2001 && segments[1] == 0x0db8)
}

fn create_download_stage(dest: &Path) -> Result<tempfile::NamedTempFile> {
    let parent = dest
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    tempfile::Builder::new()
        .prefix(".pkmgr-download-")
        .tempfile_in(parent)
        .context("Failed to create temporary download file")
}

#[cfg(test)]
mod public_url_tests {
    use super::{is_public_ip, is_public_url_target};
    use reqwest::Url;
    use std::net::IpAddr;

    #[test]
    fn blocks_private_loopback_and_reserved_addresses() {
        for value in [
            "127.0.0.1",
            "10.1.2.3",
            "169.254.169.254",
            "192.168.1.1",
            "100.64.0.1",
            "::1",
            "fc00::1",
            "fe80::1",
        ] {
            assert!(!is_public_ip(value.parse::<IpAddr>().unwrap()), "{value}");
        }
        assert!(is_public_ip("8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn redirect_targets_reject_local_names_and_private_ip_literals() {
        for value in [
            "http://localhost/file",
            "http://127.0.0.1/file",
            "http://10.0.0.1/file",
        ] {
            assert!(
                !is_public_url_target(&Url::parse(value).unwrap()),
                "{value}"
            );
        }
        assert!(is_public_url_target(
            &Url::parse("https://8.8.8.8/file").unwrap()
        ));
    }
}

pub struct GitHubRelease {
    pub tag_name: String,
    pub name: String,
    pub prerelease: bool,
    pub assets: Vec<GitHubAsset>,
}

pub struct GitHubAsset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
}

pub struct GitHubClient {
    client: Client,
}

impl GitHubClient {
    pub fn new() -> Result<Self> {
        let client = safe_http_client("pkmgr/1.0.0", std::time::Duration::from_secs(30))?;

        Ok(Self { client })
    }

    pub async fn get_latest_release(&self, owner: &str, repo: &str) -> Result<GitHubRelease> {
        let url = format!(
            "https://api.github.com/repos/{}/{}/releases/latest",
            owner, repo
        );

        validate_public_url(&url).await?;
        let response = self
            .client
            .get(&url)
            .send()
            .await?
            .error_for_status()
            .context("GitHub release request failed")?
            .json::<serde_json::Value>()
            .await?;

        self.parse_release(response)
    }

    pub async fn get_releases(&self, owner: &str, repo: &str) -> Result<Vec<GitHubRelease>> {
        let url = format!("https://api.github.com/repos/{}/{}/releases", owner, repo);

        validate_public_url(&url).await?;
        let response = self
            .client
            .get(&url)
            .send()
            .await?
            .error_for_status()
            .context("GitHub releases request failed")?
            .json::<Vec<serde_json::Value>>()
            .await?;

        response
            .into_iter()
            .map(|r| self.parse_release(r))
            .collect()
    }

    fn parse_release(&self, value: serde_json::Value) -> Result<GitHubRelease> {
        let tag_name = value["tag_name"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing tag_name"))?
            .to_string();

        let name = value["name"].as_str().unwrap_or(&tag_name).to_string();

        let prerelease = value["prerelease"].as_bool().unwrap_or(false);

        let assets = value["assets"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("Missing assets"))?
            .iter()
            .filter_map(|asset| {
                Some(GitHubAsset {
                    name: asset["name"].as_str()?.to_string(),
                    browser_download_url: asset["browser_download_url"].as_str()?.to_string(),
                    size: asset["size"].as_u64()?,
                })
            })
            .collect();

        Ok(GitHubRelease {
            tag_name,
            name,
            prerelease,
            assets,
        })
    }

    pub fn select_asset<'a>(
        &self,
        release: &'a GitHubRelease,
        platform: &str,
        arch: &str,
    ) -> Option<&'a GitHubAsset> {
        // Priority order for asset selection
        let patterns = vec![
            format!("{}-{}-static", platform, arch),
            format!("{}-{}-musl", platform, arch),
            format!("{}_{}", platform, arch),
            format!("{}-{}", platform, arch),
            platform.to_string(),
        ];

        for pattern in patterns {
            if let Some(asset) = release
                .assets
                .iter()
                .find(|a| a.name.to_lowercase().contains(&pattern.to_lowercase()))
            {
                return Some(asset);
            }
        }

        // Fallback: try to find any binary that might work
        release.assets.iter().find(|a| {
            let name = a.name.to_lowercase();
            !name.ends_with(".txt")
                && !name.ends_with(".md")
                && !name.ends_with(".sha256")
                && !name.ends_with(".sig")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> GitHubClient {
        GitHubClient::new().expect("construct GitHub client")
    }

    #[test]
    fn dropping_an_incomplete_download_removes_its_staging_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let destination = directory.path().join("archive.tar.gz");
        let staged = create_download_stage(&destination).expect("staging file is created");
        let staged_path = staged.path().to_path_buf();
        assert!(staged_path.exists());

        drop(staged);

        assert!(!staged_path.exists());
        assert!(!destination.exists());
    }

    #[test]
    fn parses_release_metadata_and_skips_incomplete_assets() {
        let release = client()
            .parse_release(serde_json::json!({
                "tag_name": "v1.2.3",
                "name": "Release 1.2.3",
                "prerelease": false,
                "assets": [
                    {"name": "tool-linux-x86_64", "browser_download_url": "https://example.test/tool", "size": 12},
                    {"name": "ignored", "size": 9}
                ]
            }))
            .expect("parse release");
        assert_eq!(release.tag_name, "v1.2.3");
        assert_eq!(release.name, "Release 1.2.3");
        assert!(!release.prerelease);
        assert_eq!(release.assets.len(), 1);
        assert_eq!(release.assets[0].size, 12);
    }

    #[test]
    fn parses_missing_release_name_and_prerelease_defaults() {
        let release = client()
            .parse_release(serde_json::json!({
                "tag_name": "v2.0",
                "assets": []
            }))
            .expect("parse release defaults");
        assert_eq!(release.name, "v2.0");
        assert!(!release.prerelease);
    }

    #[test]
    fn release_parser_requires_tag_and_assets() {
        assert!(
            client()
                .parse_release(serde_json::json!({"assets": []}))
                .is_err()
        );
        assert!(
            client()
                .parse_release(serde_json::json!({"tag_name": "v1"}))
                .is_err()
        );
    }

    #[test]
    fn selects_platform_assets_before_fallback_and_skips_documents() {
        let client = client();
        let release = GitHubRelease {
            tag_name: "v1".to_string(),
            name: "v1".to_string(),
            prerelease: false,
            assets: vec![
                GitHubAsset {
                    name: "release-notes.md".to_string(),
                    browser_download_url: String::new(),
                    size: 0,
                },
                GitHubAsset {
                    name: "app-linux-x86_64-musl.tar.gz".to_string(),
                    browser_download_url: String::new(),
                    size: 0,
                },
            ],
        };
        assert_eq!(
            client
                .select_asset(&release, "linux", "x86_64")
                .map(|asset| asset.name.as_str()),
            Some("app-linux-x86_64-musl.tar.gz")
        );

        let docs_only = GitHubRelease {
            tag_name: "v1".to_string(),
            name: "v1".to_string(),
            prerelease: false,
            assets: vec![GitHubAsset {
                name: "release-notes.md".to_string(),
                browser_download_url: String::new(),
                size: 0,
            }],
        };
        assert!(
            client
                .select_asset(&docs_only, "windows", "amd64")
                .is_none()
        );
    }
}
