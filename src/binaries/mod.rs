use crate::utils::download::{SafeHttpClient, safe_http_client};
use anyhow::{Context, Result, bail};
use reqwest::Url;
use serde_json::Value;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Provider {
    GitHub,
    GitLab,
    Gitea,
}

impl Provider {
    pub fn name(&self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
            Self::Gitea => "Gitea",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Repository {
    pub provider: Provider,
    pub base_url: String,
    pub path: String,
}

impl Repository {
    pub fn parse(input: &str) -> Result<Self> {
        let input = input.trim();
        if input.is_empty() || input.chars().any(char::is_control) {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.binaries.mod.a.repository.url.or.owner.repository.path.is.required"
                )
            );
        }

        let (hint, value) = if let Some((provider, value)) = input.split_once(':') {
            match provider.to_ascii_lowercase().as_str() {
                "github" | "gitlab" | "gitea" if value.contains("://") || !value.contains(':') => {
                    (Some(provider.to_ascii_lowercase()), value)
                }
                _ => (None, input),
            }
        } else {
            (None, input)
        };

        if value.contains("://") {
            return Self::parse_url(value, hint.as_deref());
        }

        if hint.as_deref() == Some("gitea") {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.binaries.mod.gitea.repositories.must.include.the.instance.url.for.ex"
                )
            );
        }

        let path = clean_project_path(value)?;
        let provider = match hint.as_deref() {
            Some("gitlab") => Provider::GitLab,
            Some("github") | None => Provider::GitHub,
            Some(_) => unreachable!(),
        };
        if provider == Provider::GitHub && path.split('/').count() != 2 {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.binaries.mod.github.repositories.must.use.owner.repository.format"
                )
            );
        }
        if path.split('/').count() < 2 {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.binaries.mod.repository.path.must.include.an.owner.and.repository.na"
                )
            );
        }

        Ok(Self {
            base_url: match provider {
                Provider::GitHub => "https://github.com".to_owned(),
                Provider::GitLab => "https://gitlab.com".to_owned(),
                Provider::Gitea => unreachable!(),
            },
            provider,
            path,
        })
    }

    fn parse_url(value: &str, hint: Option<&str>) -> Result<Self> {
        let url = Url::parse(value).context(crate::common::i18n::text(
            "domain.binaries.mod.invalid.repository.url",
        ))?;
        if !matches!(url.scheme(), "http" | "https") {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.binaries.mod.repository.urls.must.use.http.or.https"
                )
            );
        }
        if !url.username().is_empty() || url.password().is_some() {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.binaries.mod.repository.urls.must.not.contain.credentials"
                )
            );
        }
        if url.query().is_some() || url.fragment().is_some() {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.binaries.mod.repository.urls.must.not.contain.query.strings.or.fragm"
                )
            );
        }

        let host = url
            .host_str()
            .ok_or_else(|| {
                anyhow::anyhow!(crate::common::i18n::text(
                    "domain.binaries.mod.invalid.repository.url"
                ))
            })?
            .to_ascii_lowercase();
        let segments = url
            .path_segments()
            .ok_or_else(|| {
                anyhow::anyhow!(crate::common::i18n::text(
                    "domain.binaries.mod.repository.path.must.include.an.owner.and.repository.name"
                ))
            })?
            .filter(|part| !part.is_empty())
            .map(percent_decode)
            .collect::<Vec<_>>();

        let provider = match hint {
            Some("github") => Provider::GitHub,
            Some("gitlab") => Provider::GitLab,
            Some("gitea") => Provider::Gitea,
            _ if host == "github.com" => Provider::GitHub,
            _ if host == "gitlab.com" => Provider::GitLab,
            _ => Provider::Gitea,
        };

        let (base_url, project_segments) = match provider {
            Provider::GitHub | Provider::GitLab => (url.origin().ascii_serialization(), segments),
            Provider::Gitea => {
                if segments.len() < 2 {
                    bail!(
                        "{}",
                        crate::common::i18n::text(
                            "domain.binaries.mod.gitea.repository.url.must.include.owner.and.repository"
                        )
                    );
                }
                let split = segments.len() - 2;
                let prefix = segments[..split].join("/");
                let base = if prefix.is_empty() {
                    url.origin().ascii_serialization()
                } else {
                    format!(
                        "{}/{}",
                        url.origin().ascii_serialization(),
                        encode_path(&prefix)
                    )
                };
                (base, segments[split..].to_vec())
            }
        };

        let path = clean_project_path(&project_segments.join("/"))?;
        let count = path.split('/').count();
        if count < 2 || (provider == Provider::GitHub && count != 2) {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.binaries.mod.repository.url.must.include.a.valid.owner.and.repositor"
                )
            );
        }

        Ok(Self {
            provider,
            base_url,
            path,
        })
    }

    pub fn web_url(&self) -> String {
        format!(
            "{}/{}",
            self.base_url.trim_end_matches('/'),
            encode_path(&self.path)
        )
    }

    fn release_api_url(&self) -> String {
        let base = self.base_url.trim_end_matches('/');
        match self.provider {
            Provider::GitHub => format!(
                "https://api.github.com/repos/{}/releases?per_page=100",
                self.path
            ),
            Provider::GitLab => format!(
                "{base}/api/v4/projects/{}/releases?per_page=100",
                encode_component(&self.path)
            ),
            Provider::Gitea => format!(
                "{base}/api/v1/repos/{}/releases?limit=50",
                encode_path(&self.path)
            ),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub digest: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Release {
    pub tag: String,
    pub name: String,
    pub prerelease: bool,
    pub draft: bool,
    pub published_at: String,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchResult {
    pub provider: String,
    pub repository: String,
    pub url: String,
    pub description: String,
    pub stars: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SearchSource {
    AllPublic,
    GitHub,
    GitLab,
    Gitea(String),
}

impl SearchSource {
    pub fn parse(value: Option<&str>) -> Result<Self> {
        match value.map(str::trim).filter(|value| !value.is_empty()) {
            None | Some("all") => Ok(Self::AllPublic),
            Some("github") => Ok(Self::GitHub),
            Some("gitlab") => Ok(Self::GitLab),
            Some(value) if value.starts_with("gitea=") => {
                let base = value.trim_start_matches("gitea=").trim_end_matches('/');
                let parsed = Url::parse(base).context(crate::common::i18n::text(
                    "domain.binaries.mod.invalid.gitea.instance.url",
                ))?;
                if !matches!(parsed.scheme(), "http" | "https")
                    || !parsed.username().is_empty()
                    || parsed.password().is_some()
                    || parsed.query().is_some()
                    || parsed.fragment().is_some()
                {
                    bail!(
                        "{}",
                        crate::common::i18n::text(
                            "domain.binaries.mod.gitea.instance.must.be.an.http.s.url.without.credential"
                        )
                    );
                }
                Ok(Self::Gitea(base.to_owned()))
            }
            Some(_) => bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.binaries.mod.source.must.be.all.github.gitlab.or.gitea.https.instanc"
                )
            ),
        }
    }
}

pub struct ReleaseClient {
    client: SafeHttpClient,
}

impl ReleaseClient {
    pub fn new() -> Result<Self> {
        Ok(Self {
            client: safe_http_client("pkmgr/1.0.0", std::time::Duration::from_secs(30))?,
        })
    }

    pub async fn releases(&self, repository: &Repository) -> Result<Vec<Release>> {
        let url = repository.release_api_url();
        let response = self
            .client
            .get(&url)
            .header("Accept", "application/json")
            .send()
            .await
            .context(crate::common::i18n::text(
                "domain.binaries.mod.release.service.request.failed",
            ))?;
        let status = response.status();
        if !status.is_success() {
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.binaries.mod.release.request.failed.with.http.status",
                    &[
                        ("value0", repository.provider.name()),
                        ("status", &format!("{}", status))
                    ]
                )
            );
        }

        let value = response
            .json::<Value>()
            .await
            .context(crate::common::i18n::text(
                "domain.binaries.mod.release.service.returned.invalid.json",
            ))?;
        parse_releases(repository, value)
    }

    pub async fn search(&self, query: &str, source: &SearchSource) -> Result<Vec<SearchResult>> {
        let query = query.trim();
        if query.is_empty() || query.len() > 200 || query.chars().any(char::is_control) {
            bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.binaries.mod.search.query.must.contain.1.to.200.printable.characters"
                )
            );
        }

        let mut results = Vec::new();
        match source {
            SearchSource::AllPublic | SearchSource::GitHub => {
                results.extend(self.search_github(query).await?);
            }
            _ => {}
        }
        match source {
            SearchSource::AllPublic | SearchSource::GitLab => {
                results.extend(self.search_gitlab(query).await?);
            }
            _ => {}
        }
        if let SearchSource::Gitea(base) = source {
            results.extend(self.search_gitea(base, query).await?);
        }
        results.sort_by(|left, right| {
            right
                .stars
                .cmp(&left.stars)
                .then_with(|| left.provider.cmp(&right.provider))
                .then_with(|| left.repository.cmp(&right.repository))
        });
        results.dedup_by(|left, right| left.url.eq_ignore_ascii_case(&right.url));
        results.truncate(40);
        Ok(results)
    }

    async fn search_github(&self, query: &str) -> Result<Vec<SearchResult>> {
        let url = format!(
            "https://api.github.com/search/repositories?q={}&per_page=20&sort=stars&order=desc",
            encode_query(query)
        );
        let value = self.request_json(&url).await?;
        Ok(value["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let repository = item["full_name"].as_str()?.to_owned();
                Some(SearchResult {
                    provider: "GitHub".to_owned(),
                    url: item["html_url"].as_str().unwrap_or("").to_owned(),
                    repository,
                    description: item["description"].as_str().unwrap_or("").to_owned(),
                    stars: item["stargazers_count"].as_u64().unwrap_or_default(),
                })
            })
            .collect())
    }

    async fn search_gitlab(&self, query: &str) -> Result<Vec<SearchResult>> {
        let url = format!(
            "https://gitlab.com/api/v4/projects?search={}&simple=true&per_page=20&order_by=star_count&sort=desc",
            encode_query(query)
        );
        let value = self.request_json(&url).await?;
        Ok(value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let repository = item["path_with_namespace"].as_str()?.to_owned();
                Some(SearchResult {
                    provider: "GitLab".to_owned(),
                    url: item["web_url"].as_str().unwrap_or("").to_owned(),
                    repository,
                    description: item["description"].as_str().unwrap_or("").to_owned(),
                    stars: item["star_count"].as_u64().unwrap_or_default(),
                })
            })
            .collect())
    }

    async fn search_gitea(&self, base: &str, query: &str) -> Result<Vec<SearchResult>> {
        let url = format!(
            "{}/api/v1/repos/search?q={}&limit=20",
            base.trim_end_matches('/'),
            encode_query(query)
        );
        let value = self.request_json(&url).await?;
        Ok(value["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let repository = item["full_name"].as_str()?.to_owned();
                Some(SearchResult {
                    provider: "Gitea".to_owned(),
                    url: item["html_url"].as_str().unwrap_or("").to_owned(),
                    repository,
                    description: item["description"].as_str().unwrap_or("").to_owned(),
                    stars: item["stars_count"].as_u64().unwrap_or_default(),
                })
            })
            .collect())
    }

    async fn request_json(&self, url: &str) -> Result<Value> {
        let response = self
            .client
            .get(url)
            .header("Accept", "application/json")
            .send()
            .await
            .context(crate::common::i18n::text(
                "domain.binaries.mod.release.service.request.failed",
            ))?;
        let status = response.status();
        if !status.is_success() {
            bail!(
                "{}",
                crate::common::i18n::text_with(
                    "domain.binaries.release.search.http_failure",
                    &[("status", &status.as_u16().to_string())]
                )
            );
        }
        response
            .json::<Value>()
            .await
            .context(crate::common::i18n::text(
                "domain.binaries.mod.release.service.returned.invalid.json",
            ))
    }
}

pub fn parse_releases(repository: &Repository, value: Value) -> Result<Vec<Release>> {
    let items = value.as_array().ok_or_else(|| {
        anyhow::anyhow!(crate::common::i18n::text(
            "domain.binaries.mod.release.service.request.failed"
        ))
    })?;
    items
        .iter()
        .map(|item| parse_release(&repository.provider, item))
        .collect()
}

fn parse_release(provider: &Provider, value: &Value) -> Result<Release> {
    let tag = value["tag_name"]
        .as_str()
        .ok_or_else(|| {
            anyhow::anyhow!(crate::common::i18n::text(
                "domain.binaries.mod.release.service.returned.invalid.json"
            ))
        })?
        .to_owned();
    let name = value["name"].as_str().unwrap_or(&tag).to_owned();
    let published_at = value["published_at"]
        .as_str()
        .or_else(|| value["created_at"].as_str())
        .unwrap_or("")
        .to_owned();
    let assets_value = match provider {
        Provider::GitHub => value["assets"].as_array(),
        Provider::GitLab => value["assets"]["links"].as_array(),
        Provider::Gitea => value["assets"].as_array(),
    }
    .ok_or_else(|| {
        anyhow::anyhow!(crate::common::i18n::text(
            "domain.binaries.mod.release.service.returned.invalid.json"
        ))
    })?;

    let assets = assets_value
        .iter()
        .filter_map(|asset| {
            let url = asset["browser_download_url"]
                .as_str()
                .or_else(|| asset["direct_asset_url"].as_str())
                .or_else(|| asset["url"].as_str())?;
            if !url.starts_with("https://") {
                return None;
            }
            let name = asset["name"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| url.rsplit('/').next().map(str::to_owned))?;
            Some(ReleaseAsset {
                name,
                url: url.to_owned(),
                size: asset["size"].as_u64().unwrap_or_default(),
                digest: asset["digest"].as_str().map(str::to_owned),
            })
        })
        .collect();

    Ok(Release {
        tag,
        name,
        prerelease: value["prerelease"].as_bool().unwrap_or(false),
        draft: value["draft"].as_bool().unwrap_or(false),
        published_at,
        assets,
    })
}

pub fn choose_release<'a>(
    releases: &'a [Release],
    version: Option<&str>,
    include_prerelease: bool,
) -> Option<&'a Release> {
    if let Some(version) = version {
        let wanted = version.trim().trim_start_matches('v');
        return releases.iter().find(|release| {
            !release.draft
                && (include_prerelease || !release.prerelease)
                && (release.tag.trim_start_matches('v') == wanted || release.tag == version)
        });
    }

    releases
        .iter()
        .filter(|release| !release.draft && (include_prerelease || !release.prerelease))
        .max_by(|left, right| left.published_at.cmp(&right.published_at))
}

pub fn select_asset<'a>(
    assets: &'a [ReleaseAsset],
    operating_system: &str,
    architecture: &str,
) -> Option<&'a ReleaseAsset> {
    let operating_system = normalize_os(operating_system);
    let architecture = normalize_arch(architecture);
    let mut candidates = assets
        .iter()
        .filter_map(|asset| {
            let name = asset.name.to_ascii_lowercase();
            if !is_supported_asset(&name, &operating_system) {
                return None;
            }

            let os_aliases = os_aliases(&operating_system);
            let arch_aliases = arch_aliases(&architecture);
            let os_matches = os_aliases.iter().any(|alias| contains_token(&name, alias));
            let arch_matches = arch_aliases
                .iter()
                .any(|alias| contains_token(&name, alias));
            let any_os = all_os_aliases()
                .iter()
                .any(|alias| contains_token(&name, alias));
            let any_arch = all_arch_aliases()
                .iter()
                .any(|alias| contains_token(&name, alias));

            if any_os && !os_matches || any_arch && !arch_matches {
                return None;
            }

            let score = (os_matches as u8) * 4
                + (arch_matches as u8) * 4
                + (!any_os as u8)
                + (!any_arch as u8);
            Some((score, asset))
        })
        .collect::<Vec<_>>();
    candidates.sort_by(|(left_score, left), (right_score, right)| {
        right_score.cmp(left_score).then_with(|| {
            left.name
                .to_ascii_lowercase()
                .cmp(&right.name.to_ascii_lowercase())
        })
    });
    candidates.first().map(|(_, asset)| *asset)
}

pub fn asset_checksum(release: &Release, target: &ReleaseAsset) -> Option<(ChecksumKind, String)> {
    if let Some(digest) = target.digest.as_deref()
        && let Some((kind, value)) = parse_digest(digest)
    {
        return Some((kind, value.to_owned()));
    }

    let expected_name = target.name.to_ascii_lowercase();
    for asset in &release.assets {
        let name = asset.name.to_ascii_lowercase();
        let kind =
            if name.ends_with(".sha512") || name.contains("sha512sum") || name == "sha512.txt" {
                ChecksumKind::Sha512
            } else if name.ends_with(".sha256")
                || name.contains("sha256sum")
                || name == "checksums.txt"
                || name == "sha256.txt"
            {
                ChecksumKind::Sha256
            } else {
                continue;
            };

        if name.ends_with(".sha256") || name.ends_with(".sha512") {
            let sidecar_target = name.trim_end_matches(".sha256").trim_end_matches(".sha512");
            if sidecar_target != expected_name {
                continue;
            }
        }
        return Some((kind, asset.url.clone()));
    }
    None
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChecksumKind {
    Sha256,
    Sha512,
}

pub fn parse_checksum_manifest(text: &str, asset_name: &str, kind: ChecksumKind) -> Option<String> {
    let expected_len = match kind {
        ChecksumKind::Sha256 => 64,
        ChecksumKind::Sha512 => 128,
    };
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let Some((hash, filename)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let hash = hash.trim();
        let filename = filename.trim().trim_start_matches('*');
        if hash.len() == expected_len
            && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            && filename.rsplit('/').next() == Some(asset_name)
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn parse_digest(digest: &str) -> Option<(ChecksumKind, &str)> {
    let (algorithm, value) = digest.split_once(':')?;
    let kind = match algorithm.to_ascii_lowercase().as_str() {
        "sha256" => ChecksumKind::Sha256,
        "sha512" => ChecksumKind::Sha512,
        _ => return None,
    };
    let valid_len = match kind {
        ChecksumKind::Sha256 => 64,
        ChecksumKind::Sha512 => 128,
    };
    (value.len() == valid_len && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then_some((kind, value))
}

pub fn asset_is_archive(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".tar", ".zip"]
        .iter()
        .any(|suffix| name.ends_with(suffix))
}

pub fn safe_binary_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.len() > 100
        || name.chars().any(|ch| {
            ch.is_control() || !(ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
        })
    {
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.binaries.mod.binary.name.contains.unsupported.characters"
            )
        );
    }
    Ok(name.to_owned())
}

pub fn safe_version_component(version: &str) -> Result<String> {
    if version.is_empty()
        || version.len() > 120
        || version.starts_with('.')
        || version.ends_with('.')
        || !version
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | '+'))
    {
        bail!(
            "{}",
            crate::common::i18n::text(
                "domain.binaries.mod.release.version.cannot.be.used.as.an.installation.direc"
            )
        );
    }
    Ok(version.to_owned())
}

fn is_supported_asset(name: &str, operating_system: &str) -> bool {
    let forbidden = [
        ".sha256", ".sha512", ".md5", ".sig", ".asc", ".sbom", ".spdx", ".txt", ".md", ".json",
        ".yaml", ".yml", ".deb", ".rpm", ".pkg", ".msi", ".dmg", ".iso",
    ];
    if forbidden.iter().any(|suffix| name.ends_with(suffix))
        || ["source", "sources", "checksum", "checksums", "signature"]
            .iter()
            .any(|term| contains_token(name, term))
    {
        return false;
    }

    let archive = asset_is_archive(name);
    if operating_system == "windows" {
        archive || name.ends_with(".exe")
    } else {
        archive || name.ends_with(".appimage") || !name.contains('.')
    }
}

fn normalize_os(value: &str) -> String {
    match value.to_ascii_lowercase().as_str() {
        "macos" | "macosx" | "osx" | "darwin" => "macos".to_owned(),
        "windows" | "win32" | "win64" | "win" => "windows".to_owned(),
        "freebsd" => "freebsd".to_owned(),
        "openbsd" => "openbsd".to_owned(),
        "netbsd" => "netbsd".to_owned(),
        _ => "linux".to_owned(),
    }
}

fn normalize_arch(value: &str) -> String {
    match value.to_ascii_lowercase().as_str() {
        "x86_64" | "amd64" | "x64" => "x86_64".to_owned(),
        "aarch64" | "arm64" => "aarch64".to_owned(),
        other => other.to_owned(),
    }
}

fn os_aliases(value: &str) -> &'static [&'static str] {
    match value {
        "macos" => &["darwin", "macos", "macosx", "osx"],
        "windows" => &["windows", "win32", "win64", "win"],
        "freebsd" => &["freebsd"],
        "openbsd" => &["openbsd"],
        "netbsd" => &["netbsd"],
        _ => &["linux"],
    }
}

fn arch_aliases(value: &str) -> &'static [&'static str] {
    match value {
        "x86_64" => &["x86_64", "amd64", "x64"],
        "aarch64" => &["aarch64", "arm64"],
        "armv7" => &["armv7", "armv7l", "armhf"],
        "i686" | "i386" => &["i686", "i386", "i386", "386"],
        "ppc64le" => &["ppc64le", "powerpc64le"],
        "s390x" => &["s390x"],
        "riscv64" => &["riscv64"],
        _ => &[],
    }
}

fn all_os_aliases() -> Vec<&'static str> {
    [
        "linux", "darwin", "macos", "macosx", "osx", "windows", "win32", "win64", "win", "freebsd",
        "openbsd", "netbsd",
    ]
    .to_vec()
}

fn all_arch_aliases() -> Vec<&'static str> {
    [
        "x86_64",
        "amd64",
        "x64",
        "aarch64",
        "arm64",
        "armv7",
        "armv7l",
        "armhf",
        "i686",
        "i386",
        "386",
        "ppc64le",
        "powerpc64le",
        "s390x",
        "riscv64",
    ]
    .to_vec()
}

fn contains_token(value: &str, token: &str) -> bool {
    value.match_indices(token).any(|(start, matched)| {
        let end = start + matched.len();
        let before = value[..start].chars().next_back();
        let after = value[end..].chars().next();
        before.is_none_or(|ch| !ch.is_ascii_alphanumeric())
            && after.is_none_or(|ch| !ch.is_ascii_alphanumeric())
    })
}

fn clean_project_path(value: &str) -> Result<String> {
    let path = value.trim().trim_matches('/').trim_end_matches(".git");
    if path.is_empty()
        || path.len() > 500
        || path.split('/').any(|part| {
            part.is_empty() || part == "." || part == ".." || part.chars().any(|ch| ch.is_control())
        })
    {
        bail!(
            "{}",
            crate::common::i18n::text("domain.binaries.mod.repository.path.is.invalid")
        );
    }
    Ok(path.to_owned())
}

fn encode_path(path: &str) -> String {
    path.split('/')
        .map(encode_component)
        .collect::<Vec<_>>()
        .join("/")
}

fn encode_component(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn encode_query(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                (byte as char).to_string()
            } else if byte == b' ' {
                "+".to_owned()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
        {
            decoded.push((high << 4) | low);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn hex_value(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ChecksumKind, Provider, Release, ReleaseAsset, Repository, SearchSource, asset_checksum,
        asset_is_archive, choose_release, parse_checksum_manifest, safe_binary_name,
        safe_version_component, select_asset,
    };

    fn asset(name: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.to_owned(),
            url: format!("https://example.invalid/{name}"),
            size: 1,
            digest: None,
        }
    }

    fn release(tag: &str, prerelease: bool, published_at: &str) -> Release {
        Release {
            tag: tag.to_owned(),
            name: tag.to_owned(),
            prerelease,
            draft: false,
            published_at: published_at.to_owned(),
            assets: Vec::new(),
        }
    }

    #[test]
    fn parses_provider_urls_and_shorthand() {
        let github = Repository::parse("owner/tool").expect("GitHub shorthand");
        assert_eq!(github.provider, Provider::GitHub);
        assert_eq!(github.web_url(), "https://github.com/owner/tool");

        let gitlab = Repository::parse("gitlab:group/subgroup/tool").expect("GitLab shorthand");
        assert_eq!(gitlab.provider, Provider::GitLab);
        assert_eq!(gitlab.path, "group/subgroup/tool");

        let gitea = Repository::parse("https://git.example.org/owner/tool").expect("Gitea URL");
        assert_eq!(gitea.provider, Provider::Gitea);
        assert_eq!(gitea.base_url, "https://git.example.org");
        assert_eq!(gitea.path, "owner/tool");
    }

    #[test]
    fn rejects_credentialed_or_traversing_repository_inputs() {
        assert!(Repository::parse("https://user:secret@git.example/owner/tool").is_err());
        assert!(Repository::parse("owner/../tool").is_err());
        assert!(Repository::parse("owner").is_err());
    }

    #[test]
    fn search_source_accepts_public_providers_and_configured_gitea() {
        assert_eq!(
            SearchSource::parse(None).expect("default"),
            SearchSource::AllPublic
        );
        assert_eq!(
            SearchSource::parse(Some("gitlab")).expect("GitLab"),
            SearchSource::GitLab
        );
        assert_eq!(
            SearchSource::parse(Some("gitea=https://git.example.org")).expect("configured Gitea"),
            SearchSource::Gitea("https://git.example.org".to_owned())
        );
        assert!(SearchSource::parse(Some("gitea=https://user:secret@git.example")).is_err());
    }

    #[test]
    fn release_selection_respects_explicit_versions_and_prerelease_policy() {
        let releases = [
            release("v2.0.0-rc1", true, "2026-10-03T00:00:00Z"),
            release("v1.9.0", false, "2026-09-01T00:00:00Z"),
            release("v2.0.0", false, "2026-10-01T00:00:00Z"),
        ];
        assert_eq!(
            choose_release(&releases, None, false).unwrap().tag,
            "v2.0.0"
        );
        assert_eq!(
            choose_release(&releases, None, true).unwrap().tag,
            "v2.0.0-rc1"
        );
        assert_eq!(
            choose_release(&releases, Some("2.0.0"), false).unwrap().tag,
            "v2.0.0"
        );
        assert_eq!(
            choose_release(&releases, Some("2.0.0-rc1"), true)
                .unwrap()
                .tag,
            "v2.0.0-rc1"
        );
        assert!(choose_release(&releases, Some("9.0.0"), false).is_none());
    }

    #[test]
    fn chooses_platform_and_architecture_specific_assets() {
        let assets = [
            asset("tool-linux-arm64.tar.gz"),
            asset("tool-linux-amd64.tar.gz"),
            asset("tool-windows-amd64.exe"),
            asset("tool-darwin-arm64.zip"),
            asset("tool-SHA256SUMS.txt"),
            asset("tool-linux-amd64.deb"),
        ];
        assert_eq!(
            select_asset(&assets, "linux", "x86_64").unwrap().name,
            "tool-linux-amd64.tar.gz"
        );
        assert_eq!(
            select_asset(&assets, "windows", "amd64").unwrap().name,
            "tool-windows-amd64.exe"
        );
        assert_eq!(
            select_asset(&assets, "macos", "aarch64").unwrap().name,
            "tool-darwin-arm64.zip"
        );
        assert!(select_asset(&assets, "freebsd", "x86_64").is_none());
    }

    #[test]
    fn checksum_manifest_matches_exact_asset_basename_and_length() {
        let text = format!(
            "{}  tool-linux-amd64.tar.gz\n{}  other.tar.gz\n",
            "a".repeat(64),
            "b".repeat(64)
        );
        assert_eq!(
            parse_checksum_manifest(&text, "tool-linux-amd64.tar.gz", ChecksumKind::Sha256),
            Some("a".repeat(64))
        );
        assert!(parse_checksum_manifest("abc  tool", "tool", ChecksumKind::Sha256).is_none());
    }

    #[test]
    fn checksum_manifest_selection_prefers_api_digest() {
        let release = Release {
            tag: "v1".to_owned(),
            name: "v1".to_owned(),
            prerelease: false,
            draft: false,
            published_at: String::new(),
            assets: vec![asset("SHA256SUMS"), asset("tool.tar.gz")],
        };
        let mut target = release.assets[1].clone();
        target.digest = Some(format!("sha256:{}", "c".repeat(64)));
        assert_eq!(
            asset_checksum(&release, &target),
            Some((ChecksumKind::Sha256, "c".repeat(64)))
        );
    }

    #[test]
    fn archive_and_managed_name_checks_are_restrictive() {
        assert!(asset_is_archive("tool.tar.gz"));
        assert!(asset_is_archive("tool.zip"));
        assert!(!asset_is_archive("tool.tar.xz"));
        assert_eq!(safe_binary_name("tool_name-1").unwrap(), "tool_name-1");
        assert!(safe_binary_name("../tool").is_err());
        assert_eq!(
            safe_version_component("v1.2.3+build.4").unwrap(),
            "v1.2.3+build.4"
        );
        assert!(safe_version_component("../../etc").is_err());
    }
}
