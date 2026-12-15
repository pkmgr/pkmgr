use super::{Repository, RepositoryType, TrustLevel, get_known_repositories};
use std::fs;

pub struct RepositoryDetector;

impl RepositoryDetector {
    pub fn new() -> Self {
        Self
    }

    /// Auto-detect package that needs a repository
    pub fn detect_required_repository(&self, package: &str) -> Option<Repository> {
        let _known_repos = get_known_repositories();
        let package_lower = package.to_lowercase();

        // Docker packages
        if package_lower == "docker-ce"
            || package_lower == "docker-ce-cli"
            || package_lower.starts_with("containerd")
        {
            return self.create_docker_repository();
        }

        // PostgreSQL packages
        if package_lower.starts_with("postgresql-")
            && package_lower.contains(|c: char| c.is_ascii_digit())
        {
            return self.create_postgresql_repository();
        }

        // MongoDB packages
        if package_lower.starts_with("mongodb") {
            return self.create_mongodb_repository();
        }

        // Microsoft packages
        if package_lower == "code"
            || package_lower == "vscode"
            || package_lower == "microsoft-edge-stable"
            || package_lower.starts_with("dotnet")
            || package_lower == "powershell"
        {
            return self.create_microsoft_repository();
        }

        // HashiCorp packages
        if package_lower == "terraform"
            || package_lower == "vault"
            || package_lower == "consul"
            || package_lower == "nomad"
            || package_lower == "packer"
        {
            return self.create_hashicorp_repository();
        }

        // Kubernetes packages
        if package_lower == "kubectl" || package_lower == "kubeadm" || package_lower == "kubelet" {
            return self.create_kubernetes_repository();
        }

        None
    }

    /// Create Docker repository configuration
    fn create_docker_repository(&self) -> Option<Repository> {
        let os = self.detect_os_type()?;
        let codename = self.get_os_codename();

        let url = match os {
            OsType::Debian | OsType::Ubuntu => {
                format!(
                    "https://download.docker.com/linux/{}",
                    if os == OsType::Ubuntu {
                        "ubuntu"
                    } else {
                        "debian"
                    }
                )
            }
            OsType::Fedora | OsType::RedHat | OsType::CentOS => {
                "https://download.docker.com/linux/centos".to_string()
            }
            _ => return None,
        };

        let mut repo = Repository::new(
            "docker-ce".to_string(),
            url.clone(),
            self.get_repo_type_for_os(&os),
        );

        repo.metadata.vendor = Some("Docker Inc.".to_string());
        repo.metadata.description = Some("Docker CE repository".to_string());
        repo.metadata.is_verified = true;
        repo.metadata.trust_level = TrustLevel::Verified;

        if let Some(codename) = codename {
            repo.suites = vec![codename];
        }
        repo.components = vec!["stable".to_string()];

        // Add GPG key info
        if let Some(known) = get_known_repositories().iter().find(|k| k.name == "docker")
            && let Some(fingerprint) = known.gpg_fingerprint
        {
            repo.gpg_key = Some(super::GpgKeyInfo {
                fingerprint: fingerprint.to_string(),
                key_id: fingerprint[fingerprint.len() - 8..].to_string(),
                key_server: None,
                key_url: known.gpg_key_url.map(|s| s.to_string()),
                trusted: false,
                expires: None,
                last_refreshed: None,
            });
        }

        Some(repo)
    }

    /// Create PostgreSQL repository configuration
    fn create_postgresql_repository(&self) -> Option<Repository> {
        let os = self.detect_os_type()?;
        let codename = self.get_os_codename();

        let url = match os {
            OsType::Debian | OsType::Ubuntu => {
                "https://apt.postgresql.org/pub/repos/apt".to_string()
            }
            OsType::Fedora | OsType::RedHat | OsType::CentOS => {
                "https://download.postgresql.org/pub/repos/yum".to_string()
            }
            _ => return None,
        };

        let mut repo = Repository::new("pgdg".to_string(), url, self.get_repo_type_for_os(&os));

        repo.metadata.vendor = Some("PostgreSQL Global Development Group".to_string());
        repo.metadata.description = Some("PostgreSQL PGDG repository".to_string());
        repo.metadata.is_verified = true;
        repo.metadata.trust_level = TrustLevel::Verified;

        if let Some(codename) = codename {
            repo.suites = vec![format!("{}-pgdg", codename)];
        }
        repo.components = vec!["main".to_string()];

        Some(repo)
    }

    /// Create MongoDB repository configuration
    fn create_mongodb_repository(&self) -> Option<Repository> {
        let os = self.detect_os_type()?;
        let _version = "7.0"; // Default to latest stable

        let url = match os {
            OsType::Ubuntu => "https://repo.mongodb.org/apt/ubuntu".to_string(),
            OsType::Debian => "https://repo.mongodb.org/apt/debian".to_string(),
            OsType::RedHat | OsType::CentOS => "https://repo.mongodb.org/yum/redhat".to_string(),
            _ => return None,
        };

        let mut repo = Repository::new("mongodb".to_string(), url, self.get_repo_type_for_os(&os));

        repo.metadata.vendor = Some("MongoDB Inc.".to_string());
        repo.metadata.description = Some("MongoDB official repository".to_string());
        repo.metadata.is_verified = true;
        repo.metadata.trust_level = TrustLevel::Verified;

        Some(repo)
    }

    /// Create Microsoft repository configuration
    fn create_microsoft_repository(&self) -> Option<Repository> {
        let os = self.detect_os_type()?;
        let arch = self.detect_architecture();

        let url = match os {
            OsType::Ubuntu => "https://packages.microsoft.com/ubuntu/22.04/prod".to_string(),
            OsType::Debian => "https://packages.microsoft.com/debian/12/prod".to_string(),
            OsType::Fedora => "https://packages.microsoft.com/fedora/39/prod".to_string(),
            OsType::RedHat | OsType::CentOS => {
                "https://packages.microsoft.com/rhel/9/prod".to_string()
            }
            _ => return None,
        };

        let mut repo =
            Repository::new("microsoft".to_string(), url, self.get_repo_type_for_os(&os));

        repo.metadata.vendor = Some("Microsoft Corporation".to_string());
        repo.metadata.description = Some("Microsoft package repository".to_string());
        repo.metadata.is_verified = true;
        repo.metadata.trust_level = TrustLevel::Verified;
        repo.architectures = vec![arch];

        Some(repo)
    }

    /// Create HashiCorp repository configuration
    fn create_hashicorp_repository(&self) -> Option<Repository> {
        let os = self.detect_os_type()?;

        let url = match os {
            OsType::Debian | OsType::Ubuntu => "https://apt.releases.hashicorp.com".to_string(),
            OsType::Fedora | OsType::RedHat | OsType::CentOS => {
                "https://rpm.releases.hashicorp.com".to_string()
            }
            _ => return None,
        };

        let mut repo =
            Repository::new("hashicorp".to_string(), url, self.get_repo_type_for_os(&os));

        repo.metadata.vendor = Some("HashiCorp".to_string());
        repo.metadata.description = Some("HashiCorp official repository".to_string());
        repo.metadata.is_verified = true;
        repo.metadata.trust_level = TrustLevel::Verified;

        Some(repo)
    }

    /// Create Kubernetes repository configuration
    fn create_kubernetes_repository(&self) -> Option<Repository> {
        let os = self.detect_os_type()?;

        let url = match os {
            OsType::Debian | OsType::Ubuntu => "https://packages.cloud.google.com/apt".to_string(),
            OsType::Fedora | OsType::RedHat | OsType::CentOS => {
                "https://packages.cloud.google.com/yum".to_string()
            }
            _ => return None,
        };

        let mut repo = Repository::new(
            "kubernetes".to_string(),
            url,
            self.get_repo_type_for_os(&os),
        );

        repo.metadata.vendor = Some("Kubernetes".to_string());
        repo.metadata.description = Some("Kubernetes official repository".to_string());
        repo.metadata.is_verified = true;
        repo.metadata.trust_level = TrustLevel::Verified;
        repo.suites = vec!["kubernetes-xenial".to_string()];
        repo.components = vec!["main".to_string()];

        Some(repo)
    }

    /// Detect if a URL is a mirror of a known repository
    pub fn detect_mirror(&self, url: &str) -> Option<String> {
        // Common mirror patterns
        let mirror_patterns = vec![
            // China mirrors
            ("mirrors.aliyun.com", "Aliyun Mirror"),
            ("mirrors.tuna.tsinghua.edu.cn", "TUNA Mirror"),
            ("mirrors.ustc.edu.cn", "USTC Mirror"),
            ("mirrors.cloud.tencent.com", "Tencent Cloud Mirror"),
            // CDN mirrors
            ("cloudfront.net", "CloudFront CDN"),
            ("fastly.net", "Fastly CDN"),
            ("azureedge.net", "Azure CDN"),
            // University mirrors
            ("mirror.mit.edu", "MIT Mirror"),
            ("mirrors.kernel.org", "Kernel.org Mirror"),
        ];

        for (pattern, name) in mirror_patterns {
            if url.contains(pattern) {
                // Try to detect what it's mirroring
                let known_repos = get_known_repositories();
                for known in known_repos {
                    for known_pattern in known.patterns {
                        if url.contains(known_pattern) || url.contains(known.name) {
                            return Some(format!("{} of {}", name, known.vendor));
                        }
                    }
                }
                return Some(name.to_string());
            }
        }

        None
    }

    /// Get repository type for OS
    fn get_repo_type_for_os(&self, os: &OsType) -> RepositoryType {
        match os {
            OsType::Debian | OsType::Ubuntu => RepositoryType::Apt,
            OsType::Fedora => RepositoryType::Dnf,
            OsType::RedHat | OsType::CentOS if self.has_command("dnf") => RepositoryType::Dnf,
            OsType::RedHat | OsType::CentOS => RepositoryType::Yum,
            OsType::Arch => RepositoryType::Pacman,
            OsType::OpenSuse => RepositoryType::Zypper,
            _ => RepositoryType::Custom("Unknown".to_string()),
        }
    }

    /// Detect OS type
    fn detect_os_type(&self) -> Option<OsType> {
        #[cfg(target_os = "linux")]
        if let Ok(os_release) = fs::read_to_string("/etc/os-release") {
            return Some(parse_os_type(&os_release));
        }
        None
    }

    /// Get OS codename (for Debian/Ubuntu)
    fn get_os_codename(&self) -> Option<String> {
        #[cfg(target_os = "linux")]
        {
            if let Ok(os_release) = fs::read_to_string("/etc/os-release") {
                return parse_os_codename(&os_release);
            }

            // Try lsb_release
            if let Ok(output) = std::process::Command::new("lsb_release")
                .arg("-cs")
                .output()
            {
                let codename = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !codename.is_empty() {
                    return Some(codename);
                }
            }
        }

        None
    }

    /// Detect system architecture
    fn detect_architecture(&self) -> String {
        #[cfg(target_arch = "x86_64")]
        return "amd64".to_string();

        #[cfg(target_arch = "aarch64")]
        return "arm64".to_string();

        #[cfg(target_arch = "x86")]
        return "i386".to_string();

        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "x86")))]
        return "unknown".to_string();
    }

    /// Check if a command exists
    fn has_command(&self, cmd: &str) -> bool {
        std::process::Command::new("which")
            .arg(cmd)
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    }
}

fn parse_os_type(os_release: &str) -> OsType {
    let fields: std::collections::HashMap<_, _> = os_release
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key, value.trim_matches('"').to_ascii_lowercase()))
        .collect();
    let id = fields.get("ID").map(String::as_str).unwrap_or_default();
    let like = fields
        .get("ID_LIKE")
        .map(String::as_str)
        .unwrap_or_default();
    let identifiers = std::iter::once(id).chain(like.split_whitespace());
    for identifier in identifiers {
        match identifier {
            "ubuntu" => return OsType::Ubuntu,
            "debian" => return OsType::Debian,
            "fedora" => return OsType::Fedora,
            "rhel" | "redhat" => return OsType::RedHat,
            "centos" => return OsType::CentOS,
            "arch" | "manjaro" => return OsType::Arch,
            "opensuse" | "opensuse-leap" | "opensuse-tumbleweed" | "suse" => {
                return OsType::OpenSuse;
            }
            _ => {}
        }
    }
    OsType::Other
}

fn parse_os_codename(os_release: &str) -> Option<String> {
    os_release.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key == "VERSION_CODENAME")
            .then(|| value.trim().trim_matches('"').to_string())
            .filter(|value| !value.is_empty())
    })
}

impl Default for RepositoryDetector {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, PartialEq)]
enum OsType {
    Ubuntu,
    Debian,
    Fedora,
    RedHat,
    CentOS,
    Arch,
    OpenSuse,
    Other,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_release_parser_uses_distribution_ids_and_compatible_families() {
        for (value, expected) in [
            ("ID=ubuntu\n", OsType::Ubuntu),
            ("ID=debian\n", OsType::Debian),
            ("ID=fedora\n", OsType::Fedora),
            ("ID=rhel\n", OsType::RedHat),
            ("ID=centos\n", OsType::CentOS),
            ("ID=arch\n", OsType::Arch),
            ("ID=opensuse-tumbleweed\n", OsType::OpenSuse),
            ("ID=linuxmint\nID_LIKE=ubuntu debian\n", OsType::Ubuntu),
            (
                "ID=example\nPRETTY_NAME=Debian-like system\n",
                OsType::Other,
            ),
        ] {
            assert_eq!(parse_os_type(value), expected, "{value}");
        }
    }

    #[test]
    fn os_release_codename_parser_requires_a_nonempty_codename() {
        assert_eq!(
            parse_os_codename("NAME=Example\nVERSION_CODENAME=bookworm\n"),
            Some("bookworm".to_string())
        );
        assert_eq!(parse_os_codename("VERSION_CODENAME=\n"), None);
        assert_eq!(parse_os_codename("VERSION=1.0\n"), None);
    }

    #[test]
    fn mirror_detection_recognizes_known_and_generic_cdn_sources() {
        let detector = RepositoryDetector::new();
        assert_eq!(
            detector.detect_mirror("https://mirrors.aliyun.com/ubuntu"),
            Some("Aliyun Mirror".to_string())
        );
        assert_eq!(
            detector.detect_mirror("https://cloudfront.net/repo"),
            Some("CloudFront CDN".to_string())
        );
        assert_eq!(detector.detect_mirror("https://unknown.example/repo"), None);
        assert!(
            RepositoryDetector::new()
                .detect_required_repository("ordinary-app")
                .is_none()
        );
    }
}
