use crate::common::i18n::{text, text_with};
use crate::ui::{output::Output, progress::ProgressManager};
use anyhow::{Context, Result, bail};
use reqwest::{Client, Response, Url, header::HeaderMap, redirect};
use sha2::{Digest, Sha256};
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;
use tokio::fs::File;
use tokio::io::AsyncWriteExt;

pub struct Downloader {
    client: SafeHttpClient,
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
        let response = self
            .client
            .get(url)
            .send()
            .await
            .context(text("errors.download.send_request"))?;
        let response = response
            .error_for_status()
            .context(text("errors.download.unsuccessful_status"))?;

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
            let chunk = chunk.context(text("errors.download.chunk"))?;
            file.write_all(&chunk)
                .await
                .context(text("errors.download.write_chunk"))?;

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
            .context(text("errors.download.install_completed"))?;
        pb.finish_with_message(text("progress.download.complete"));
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
                anyhow::bail!(text_with(
                    "errors.download.checksum_mismatch",
                    &[("expected", expected), ("actual", &actual)],
                ));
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

pub fn safe_http_client(user_agent: &str, timeout: std::time::Duration) -> Result<SafeHttpClient> {
    Ok(SafeHttpClient {
        user_agent: user_agent.to_owned(),
        timeout,
    })
}

pub async fn validate_public_url(value: &str) -> Result<()> {
    let url = Url::parse(value).context(text("errors.download.invalid_url"))?;
    resolve_public_url(&url).await?;
    Ok(())
}

#[derive(Clone)]
pub struct SafeHttpClient {
    user_agent: String,
    timeout: std::time::Duration,
}

impl SafeHttpClient {
    pub fn get(&self, url: &str) -> SafeGetRequest {
        SafeGetRequest {
            user_agent: self.user_agent.clone(),
            timeout: self.timeout,
            url: url.to_owned(),
            headers: HeaderMap::new(),
            header_error: None,
        }
    }
}

pub struct SafeGetRequest {
    user_agent: String,
    timeout: std::time::Duration,
    url: String,
    headers: HeaderMap,
    header_error: Option<anyhow::Error>,
}

impl SafeGetRequest {
    pub fn header(mut self, name: &str, value: impl AsRef<str>) -> Self {
        match reqwest::header::HeaderName::from_bytes(name.as_bytes()) {
            Ok(name) => match reqwest::header::HeaderValue::from_str(value.as_ref()) {
                Ok(value) => {
                    self.headers.append(name, value);
                }
                Err(error) => self.header_error = Some(error.into()),
            },
            Err(error) => self.header_error = Some(error.into()),
        }
        self
    }

    pub async fn send(mut self) -> Result<Response> {
        if let Some(error) = self.header_error {
            return Err(error);
        }

        let mut url = Url::parse(&self.url).context(text("errors.download.invalid_url"))?;
        for redirect_count in 0..=MAX_REDIRECTS {
            let addresses = resolve_public_url(&url).await?;
            let client = pinned_http_client(&url, &addresses, &self.user_agent, self.timeout)?;
            let response = client
                .get(url.clone())
                .headers(self.headers.clone())
                .send()
                .await
                .context(text("errors.download.send_http_request"))?;

            if !is_redirect_status(response.status()) {
                return Ok(response);
            }

            let Some(location) = response.headers().get(reqwest::header::LOCATION) else {
                return Ok(response);
            };
            if redirect_count == MAX_REDIRECTS {
                bail!(text("errors.download.redirect_limit"));
            }
            let location = location
                .to_str()
                .context(text("errors.download.redirect_location"))?;
            let next_url = url
                .join(location)
                .context(text("errors.download.redirect_destination"))?;
            if next_url.origin() != url.origin() {
                self.headers.clear();
            }
            url = next_url;
        }

        bail!(text("errors.download.redirect_limit"))
    }
}

const MAX_REDIRECTS: usize = 10;

fn is_redirect_status(status: reqwest::StatusCode) -> bool {
    matches!(
        status,
        reqwest::StatusCode::MOVED_PERMANENTLY
            | reqwest::StatusCode::FOUND
            | reqwest::StatusCode::SEE_OTHER
            | reqwest::StatusCode::TEMPORARY_REDIRECT
            | reqwest::StatusCode::PERMANENT_REDIRECT
    )
}

async fn resolve_public_url(url: &Url) -> Result<Vec<SocketAddr>> {
    resolve_public_url_with(url, |host, port| async move {
        tokio::net::lookup_host((host.as_str(), port))
            .await
            .context(text("errors.download.resolve_host"))
            .map(Iterator::collect)
    })
    .await
}

async fn resolve_public_url_with<F, Fut>(url: &Url, resolver: F) -> Result<Vec<SocketAddr>>
where
    F: FnOnce(String, u16) -> Fut,
    Fut: Future<Output = Result<Vec<SocketAddr>>>,
{
    if !is_safe_url_shape(url) {
        bail!(text("errors.download.unsafe_url_shape"));
    }
    let Some(host) = url.host_str() else {
        bail!(text("errors.download.missing_host"));
    };
    let Some(port) = url.port_or_known_default() else {
        bail!(text("errors.download.invalid_port"));
    };
    if let Ok(address) = host.parse::<IpAddr>() {
        if !is_public_ip(address) {
            bail!(text("errors.download.private_address"));
        }
        return Ok(vec![SocketAddr::new(address, port)]);
    }
    let addresses = resolver(host.to_owned(), port).await?;
    validate_resolved_addresses(&addresses)?;
    Ok(addresses)
}

fn validate_resolved_addresses(addresses: &[SocketAddr]) -> Result<()> {
    if addresses.is_empty() || addresses.iter().any(|address| !is_public_ip(address.ip())) {
        bail!(text("errors.download.private_address"));
    }
    Ok(())
}

fn pinned_http_client(
    url: &Url,
    addresses: &[SocketAddr],
    user_agent: &str,
    timeout: std::time::Duration,
) -> Result<Client> {
    let host = url
        .host_str()
        .context(text("errors.download.missing_host"))?;
    let mut builder = super::http_client::builder()?
        .user_agent(user_agent)
        .timeout(timeout)
        .redirect(redirect::Policy::none())
        .no_proxy();
    if host.parse::<IpAddr>().is_err() {
        builder = builder.resolve_to_addrs(host, addresses);
    }
    Ok(builder.build()?)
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
        .context(crate::common::i18n::text("utils.download.create_temp_file"))
}

#[cfg(test)]
mod public_url_tests {
    use super::{is_public_ip, is_safe_url_shape, resolve_public_url, resolve_public_url_with};
    use reqwest::Url;
    use std::net::{IpAddr, SocketAddr};
    use std::sync::atomic::{AtomicUsize, Ordering};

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
    fn url_shape_rejects_local_names() {
        for value in [
            "http://localhost/file",
            "http://host.local/file",
            "http://host.internal/file",
        ] {
            let url = Url::parse(value).unwrap();
            assert!(!is_safe_url_shape(&url), "{value}");
        }
        assert!(is_safe_url_shape(
            &Url::parse("https://8.8.8.8/file").unwrap()
        ));
    }

    #[tokio::test]
    async fn private_ip_literals_are_rejected() {
        for value in ["http://127.0.0.1/file", "http://10.0.0.1/file"] {
            assert!(
                resolve_public_url(&Url::parse(value).unwrap())
                    .await
                    .is_err()
            );
        }
    }

    #[tokio::test]
    async fn pinned_resolution_never_uses_a_later_private_dns_answer() {
        let resolver_calls = AtomicUsize::new(0);
        let first_answer: SocketAddr = "8.8.8.8:443".parse().unwrap();
        let later_private_answer: SocketAddr = "127.0.0.1:443".parse().unwrap();
        let url = Url::parse("https://public.example.net/file").unwrap();

        let pinned = resolve_public_url_with(&url, |_, _| {
            let attempt = resolver_calls.fetch_add(1, Ordering::SeqCst);
            async move {
                Ok(vec![if attempt == 0 {
                    first_answer
                } else {
                    later_private_answer
                }])
            }
        })
        .await
        .expect("public initial DNS answer is accepted");

        assert_eq!(resolver_calls.load(Ordering::SeqCst), 1);
        assert_eq!(pinned, vec![first_answer]);
        assert!(!pinned.contains(&later_private_answer));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
