use crate::core::process::Command as AsyncCommand;
use crate::ui::output::Output;
use crate::utils::download::{safe_http_client, validate_public_url};
use anyhow::{Context, Result, bail};
use std::path::Path;

pub(super) struct GpgManager {
    output: Output,
}

impl GpgManager {
    pub(super) fn new(output: Output) -> Self {
        Self { output }
    }

    /// Import a GPG key from a URL
    pub(super) async fn import_key_from_url(&self, url: &str) -> Result<String> {
        validate_public_url(url).await?;

        // Download the key
        let client = safe_http_client("pkmgr/1.0.0", std::time::Duration::from_secs(30))?;
        let key_data = self
            .output
            .with_spinner("Downloading repository signing key", async {
                let response = client
                    .get(url)
                    .send()
                    .await
                    .context("Failed to download GPG key")?;

                if !response.status().is_success() {
                    bail!("Failed to download GPG key: HTTP {}", response.status());
                }

                response
                    .bytes()
                    .await
                    .context("Failed to read downloaded GPG key")
            })
            .await?;

        // Import the key
        self.import_key_from_bytes(&key_data).await
    }

    /// Import a GPG key from bytes
    async fn import_key_from_bytes(&self, key_data: &[u8]) -> Result<String> {
        // Save to temporary file
        let temp_dir = tempfile::tempdir()?;
        let key_file = temp_dir.path().join("key.asc");
        std::fs::write(&key_file, key_data)?;

        self.import_key_from_file(&key_file).await
    }

    /// Import a GPG key from a file
    async fn import_key_from_file(&self, key_path: &Path) -> Result<String> {
        self.output
            .with_spinner(
                "Importing repository signing key",
                self.import_key_from_file_inner(key_path),
            )
            .await
    }

    async fn import_key_from_file_inner(&self, key_path: &Path) -> Result<String> {
        #[cfg(target_os = "linux")]
        {
            // For APT-based systems
            if Path::new("/usr/bin/apt-key").exists() {
                let output = AsyncCommand::new("apt-key")
                    .arg("add")
                    .arg(key_path)
                    .output()
                    .await
                    .context("Failed to import GPG key with apt-key")?;

                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    bail!("Failed to import GPG key: {}", stderr);
                }

                return self.get_key_fingerprint_from_file(key_path).await;
            }

            // For DNF/YUM-based systems
            if Path::new("/usr/bin/rpm").exists() {
                let output = AsyncCommand::new("rpm")
                    .arg("--import")
                    .arg(key_path)
                    .output()
                    .await
                    .context("Failed to import GPG key with rpm")?;

                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    bail!("Failed to import GPG key: {}", stderr);
                }

                return self.get_key_fingerprint_from_file(key_path).await;
            }

            // For Pacman-based systems
            if Path::new("/usr/bin/pacman-key").exists() {
                let output = AsyncCommand::new("pacman-key")
                    .arg("--add")
                    .arg(key_path)
                    .output()
                    .await
                    .context("Failed to import GPG key with pacman-key")?;

                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    bail!("Failed to import GPG key: {}", stderr);
                }

                let fingerprint = self.get_key_fingerprint_from_file(key_path).await?;
                let signing = AsyncCommand::new("pacman-key")
                    .arg("--lsign-key")
                    .arg(&fingerprint)
                    .output()
                    .await
                    .context("Failed to locally trust the imported GPG key")?;
                if !signing.status.success() {
                    bail!(
                        "Failed to locally trust GPG key {fingerprint}: {}",
                        String::from_utf8_lossy(&signing.stderr).trim()
                    );
                }

                return Ok(fingerprint);
            }
        }

        // Fallback to gpg command
        let output = AsyncCommand::new("gpg")
            .arg("--import")
            .arg(key_path)
            .output()
            .await
            .context("Failed to import GPG key with gpg")?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            bail!("Failed to import GPG key: {}", stderr);
        }

        self.get_key_fingerprint_from_file(key_path).await
    }

    /// Get fingerprint from a key file
    async fn get_key_fingerprint_from_file(&self, key_path: &Path) -> Result<String> {
        let output = AsyncCommand::new("gpg")
            .arg("--with-fingerprint")
            .arg("--with-colons")
            .arg(key_path)
            .output()
            .await
            .context("Failed to get key fingerprint")?;

        let output_str = String::from_utf8_lossy(&output.stdout);

        Self::parse_gpg_fingerprint(&output_str)
    }

    fn parse_gpg_fingerprint(output: &str) -> Result<String> {
        for line in output.lines() {
            if line.starts_with("fpr:") {
                let fingerprint = line.split(':').nth(9).unwrap_or_default();
                if !fingerprint.is_empty()
                    && fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit())
                {
                    return Ok(fingerprint.to_ascii_uppercase());
                }
            }
        }
        for line in output.lines() {
            let lowercase = line.to_ascii_lowercase();
            if let Some((_, suffix)) = lowercase.split_once("fingerprint") {
                let fingerprint: String = suffix.chars().filter(char::is_ascii_hexdigit).collect();
                if matches!(fingerprint.len(), 32 | 40 | 64) {
                    return Ok(fingerprint.to_ascii_uppercase());
                }
            }
        }
        bail!("Could not extract a valid fingerprint from key")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manager() -> GpgManager {
        GpgManager::new(Output::new("never".to_string(), false))
    }

    #[tokio::test]
    async fn key_download_rejects_private_hosts_before_request() {
        let error = manager()
            .import_key_from_url("http://127.0.0.1/key.asc")
            .await
            .expect_err("private hosts must be rejected before fetching a key");
        assert!(error.to_string().contains("private or reserved"));
    }

    #[test]
    fn fingerprint_parser_accepts_colon_and_human_formats_but_rejects_short_values() {
        assert_eq!(
            GpgManager::parse_gpg_fingerprint(
                "fpr:::::::::0123456789abcdef0123456789abcdef01234567:"
            )
            .unwrap(),
            "0123456789ABCDEF0123456789ABCDEF01234567"
        );
        assert_eq!(
            GpgManager::parse_gpg_fingerprint(
                "Key fingerprint = 0123 4567 89AB CDEF 0123 4567 89AB CDEF 0123 4567"
            )
            .unwrap(),
            "0123456789ABCDEF0123456789ABCDEF01234567"
        );
        assert!(GpgManager::parse_gpg_fingerprint("fingerprint: ff").is_err());
        assert!(GpgManager::parse_gpg_fingerprint("no key metadata").is_err());
    }
}
