use crate::ui::output::Output;
use anyhow::{Context, Result};
use sha2::{Digest, Sha256, Sha512};
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::Command;

pub struct IsoVerifier {
    output: Output,
}

impl IsoVerifier {
    pub fn new(output: Output) -> Self {
        Self { output }
    }

    /// Verify an ISO against any published checksum and signature files provided.
    pub async fn verify(
        &self,
        iso_path: &Path,
        checksum_path: Option<&Path>,
        signature_path: Option<&Path>,
    ) -> Result<bool> {
        self.verify_with_checksum_filename(iso_path, checksum_path, signature_path, None)
            .await
    }

    pub async fn verify_with_checksum_filename(
        &self,
        iso_path: &Path,
        checksum_path: Option<&Path>,
        signature_path: Option<&Path>,
        checksum_filename: Option<&str>,
    ) -> Result<bool> {
        self.output
            .verify_start(iso_path.display().to_string().as_str());

        let mut verified = false;
        if let Some(checksum_path) = checksum_path {
            let checksum_valid = self
                .verify_checksum(iso_path, checksum_path, checksum_filename)
                .await?;
            if !checksum_valid {
                self.output.error(&crate::common::i18n::text(
                    "domain.isos.verification.checksum.verification.failed",
                ));
                return Ok(false);
            }
            self.output.success(&crate::common::i18n::text(
                "domain.isos.verification.checksum.verified",
            ));
            verified = true;
        }

        if let Some(signature_path) = signature_path {
            let signed_file = checksum_path.unwrap_or(iso_path);
            self.output.progress(&crate::common::i18n::text(
                "domain.isos.verification.verifying.gpg.signature",
            ));
            if !self.verify_signature(signed_file, signature_path).await? {
                self.output.error(&crate::common::i18n::text(
                    "domain.isos.verification.signature.verification.failed",
                ));
                return Ok(false);
            }
            self.output.success(&crate::common::i18n::text(
                "domain.isos.verification.signature.verified",
            ));
            verified = true;
        }

        if verified {
            self.output.success(&crate::common::i18n::text(
                "domain.isos.verification.iso.verification.complete",
            ));
        } else {
            self.output.warn(&crate::common::i18n::text(
                "domain.isos.verification.no.published.checksum.or.signature.w",
            ));
        }
        Ok(verified)
    }

    async fn verify_checksum(
        &self,
        iso_path: &Path,
        checksum_path: &Path,
        checksum_filename: Option<&str>,
    ) -> Result<bool> {
        // Read the checksums file
        let checksums = self.parse_checksum_file(checksum_path)?;

        // Get the ISO filename
        let iso_filename = match checksum_filename {
            Some(filename) => filename,
            None => iso_path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| {
                    anyhow::anyhow!(crate::common::i18n::text("messages.iso_invalid_filename"))
                })?,
        };

        // Find the checksum for our ISO
        let expected_checksum = checksums.get(iso_filename).ok_or_else(|| {
            anyhow::anyhow!(crate::common::i18n::text_with(
                "messages.iso_checksum_missing",
                &[("file", iso_filename)],
            ))
        })?;

        // Calculate the actual checksum
        let actual_checksum = self.output.with_spinner_sync(
            &crate::common::i18n::text("domain.isos.verification.verifying.iso.checksum"),
            || self.calculate_checksum(iso_path, expected_checksum.len()),
        )?;

        // Compare checksums
        Ok(actual_checksum.to_lowercase() == expected_checksum.to_lowercase())
    }

    async fn verify_signature(&self, file_path: &Path, signature_path: &Path) -> Result<bool> {
        let result = Command::new("gpgv")
            .arg(signature_path)
            .arg(file_path)
            .output()
            .context(crate::common::i18n::text(
                "domain.isos.verification.could.not.run.gpgv.to.verify.the.published.signature",
            ))?;
        if !result.status.success() {
            self.output.debug(&String::from_utf8_lossy(&result.stderr));
        }
        Ok(result.status.success())
    }

    fn parse_checksum_file(
        &self,
        checksum_path: &Path,
    ) -> Result<std::collections::HashMap<String, String>> {
        let file = File::open(checksum_path).context(crate::common::i18n::text(
            "domain.isos.verification.failed.to.open.checksum.file",
        ))?;
        let reader = BufReader::new(file);

        let mut checksums = std::collections::HashMap::new();

        for line in reader.lines() {
            let line = line?;
            let line = line.trim();

            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            // Parse checksum format: "hash  filename" or "hash *filename"
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                let hash = parts[0];
                let filename = parts[1].trim_start_matches('*');
                if matches!(hash.len(), 64 | 128)
                    && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
                {
                    checksums.insert(filename.to_string(), hash.to_string());
                }
            }
        }

        Ok(checksums)
    }

    fn calculate_checksum(&self, path: &Path, expected_length: usize) -> Result<String> {
        let mut file = File::open(path)?;
        let mut buffer = vec![0; 8192];
        match expected_length {
            64 => {
                let mut hasher = Sha256::new();
                loop {
                    let read = file.read(&mut buffer)?;
                    if read == 0 {
                        break;
                    }
                    hasher.update(&buffer[..read]);
                }
                Ok(format!("{:x}", hasher.finalize()))
            }
            128 => {
                let mut hasher = Sha512::new();
                loop {
                    let read = file.read(&mut buffer)?;
                    if read == 0 {
                        break;
                    }
                    hasher.update(&buffer[..read]);
                }
                Ok(format!("{:x}", hasher.finalize()))
            }
            _ => anyhow::bail!(
                "{}",
                crate::common::i18n::text(
                    "domain.isos.verification.published.checksum.uses.an.unsupported.algorithm"
                )
            ),
        }
    }
}

/// Handle missing checksums according to spec
pub async fn handle_missing_checksums(output: &Output) -> Result<bool> {
    output.warn(&crate::common::i18n::text(
        "domain.isos.verification.warning.no.checksums.available.for.t",
    ));
    output.warn(&crate::common::i18n::text(
        "domain.isos.verification.this.iso.cannot.be.verified.for.inte",
    ));
    output.warn(&crate::common::i18n::text(
        "domain.isos.verification.download.may.be.corrupted.or.tampere",
    ));

    // According to spec: "Offer to continue anyway"
    let prompt = output.prompt();

    prompt.confirm(&crate::common::i18n::text(
        "domain.isos.verification.continue.without.verification",
    ))
}

/// Handle failed verification according to spec
pub async fn handle_failed_verification(
    iso_path: &Path,
    output: &Output,
    retry_count: u32,
) -> Result<bool> {
    output.error(&crate::common::i18n::text_with(
        "domain.isos.verification.verification.failed.for",
        &[("value0", &format!("{}", iso_path.display()))],
    ));

    if retry_count < 2 {
        output.info(&crate::common::i18n::text_with(
            "domain.isos.verification.retry.attempt.of.2",
            &[("value0", &format!("{}", retry_count + 1))],
        ));

        // Delete corrupted file
        if iso_path.exists() {
            tokio::fs::remove_file(iso_path).await?;
            output.info(&crate::common::i18n::text(
                "domain.isos.verification.deleted.corrupted.file",
            ));
        }

        // Return true to retry download
        Ok(true)
    } else {
        output.error(&crate::common::i18n::text(
            "domain.isos.verification.maximum.retry.attempts.reached",
        ));
        output.error(&crate::common::i18n::text(
            "domain.isos.verification.failed.to.download.and.verify.iso",
        ));
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Digest;

    fn output() -> Output {
        Output::new("never".to_string(), false)
    }

    #[tokio::test]
    async fn verifies_checksum_using_upstream_filename_alias() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let iso_path = temp.path().join("local-image-name.iso");
        let checksum_path = temp.path().join("image.sha256");
        let bytes = b"verified image contents";
        std::fs::write(&iso_path, bytes).expect("write image");
        let checksum = format!("{:x}", Sha256::digest(bytes));
        std::fs::write(&checksum_path, format!("{checksum}  upstream-image.iso\n"))
            .expect("write checksum");

        let verifier = IsoVerifier::new(output());
        let verified = verifier
            .verify_with_checksum_filename(
                &iso_path,
                Some(&checksum_path),
                None,
                Some("upstream-image.iso"),
            )
            .await
            .expect("verify image");

        assert!(verified);
    }

    #[tokio::test]
    async fn verifies_sha512_published_checksums() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let iso_path = temp.path().join("image.iso");
        let checksum_path = temp.path().join("image.sha512");
        let bytes = b"verified image contents";
        std::fs::write(&iso_path, bytes).expect("write image");
        let checksum = format!("{:x}", Sha512::digest(bytes));
        std::fs::write(&checksum_path, format!("{checksum}  image.iso\n")).expect("write checksum");

        assert!(
            IsoVerifier::new(output())
                .verify(&iso_path, Some(&checksum_path), None)
                .await
                .expect("verify image")
        );
    }

    #[tokio::test]
    async fn rejects_checksum_mismatch_and_missing_verification_data() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let iso_path = temp.path().join("image.iso");
        let checksum_path = temp.path().join("image.sha256");
        std::fs::write(&iso_path, b"actual image").expect("write image");
        std::fs::write(&checksum_path, format!("{}  image.iso\n", "0".repeat(64)))
            .expect("write checksum");

        let verifier = IsoVerifier::new(output());
        assert!(
            !verifier
                .verify(&iso_path, Some(&checksum_path), None)
                .await
                .expect("verify checksum")
        );
        assert!(
            !verifier
                .verify(&iso_path, None, None)
                .await
                .expect("missing verification data is unverified")
        );
    }

    #[test]
    fn checksum_parser_ignores_comments_and_malformed_hashes() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let checksum_path = temp.path().join("checksums.txt");
        std::fs::write(
            &checksum_path,
            format!(
                "# published sums\n{} *image.iso\n{} image-sha512.iso\nnot-a-hash other.iso\n\n",
                "a".repeat(64),
                "b".repeat(128)
            ),
        )
        .expect("write checksum file");

        let checksums = IsoVerifier::new(output())
            .parse_checksum_file(&checksum_path)
            .expect("parse checksums");
        assert_eq!(checksums.len(), 2);
        assert_eq!(checksums.get("image.iso"), Some(&"a".repeat(64)));
    }
}
