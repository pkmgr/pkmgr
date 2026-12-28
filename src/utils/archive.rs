use crate::common::i18n::{text, text_with};
use anyhow::{Context, Result};
use bzip2_rs::DecoderReader;
use flate2::read::GzDecoder;
use std::fs::File;
use std::path::Path;
use tar::Archive;
use zip::ZipArchive;

pub enum ArchiveType {
    TarGz,
    TarBz2,
    Tar,
    Zip,
    Unknown,
}

impl ArchiveType {
    pub fn from_path(path: &Path) -> Self {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_lowercase();

        if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
            ArchiveType::TarGz
        } else if name.ends_with(".tar.bz2") || name.ends_with(".tbz2") {
            ArchiveType::TarBz2
        } else if name.ends_with(".tar") {
            ArchiveType::Tar
        } else if name.ends_with(".zip") {
            ArchiveType::Zip
        } else {
            ArchiveType::Unknown
        }
    }
}

pub struct Extractor;

impl Extractor {
    pub fn new() -> Self {
        Self
    }

    pub async fn extract(&self, archive_path: &Path, dest_dir: &Path) -> Result<()> {
        tokio::fs::create_dir_all(dest_dir)
            .await
            .context(text("errors.archive.create_destination"))?;

        let archive_type = ArchiveType::from_path(archive_path);

        match archive_type {
            ArchiveType::TarGz => self.extract_tar_gz(archive_path, dest_dir).await,
            ArchiveType::TarBz2 => self.extract_tar_bz2(archive_path, dest_dir).await,
            ArchiveType::Tar => self.extract_tar(archive_path, dest_dir).await,
            ArchiveType::Zip => self.extract_zip(archive_path, dest_dir).await,
            ArchiveType::Unknown => {
                // Try to detect by file content
                self.extract_auto(archive_path, dest_dir).await
            }
        }
    }

    async fn extract_tar_gz(&self, archive_path: &Path, dest_dir: &Path) -> Result<()> {
        let file = File::open(archive_path).context(text("errors.archive.open"))?;
        let decoder = GzDecoder::new(file);
        let mut archive = Archive::new(decoder);

        archive
            .unpack(dest_dir)
            .context(text("errors.archive.extract_tar_gz"))?;

        Ok(())
    }

    async fn extract_tar_bz2(&self, archive_path: &Path, dest_dir: &Path) -> Result<()> {
        let file = File::open(archive_path).context(text("errors.archive.open"))?;
        let decoder = DecoderReader::new(file);
        let mut archive = Archive::new(decoder);

        archive
            .unpack(dest_dir)
            .context(text("errors.archive.extract_tar_bz2"))?;

        Ok(())
    }

    async fn extract_tar(&self, archive_path: &Path, dest_dir: &Path) -> Result<()> {
        let file = File::open(archive_path).context(text("errors.archive.open"))?;
        let mut archive = Archive::new(file);

        archive
            .unpack(dest_dir)
            .context(text("errors.archive.extract_tar"))?;

        Ok(())
    }

    async fn extract_zip(&self, archive_path: &Path, dest_dir: &Path) -> Result<()> {
        let file = File::open(archive_path).context(text("errors.archive.open"))?;
        let mut archive = ZipArchive::new(file).context(text("errors.archive.read_zip"))?;

        for i in 0..archive.len() {
            let mut file = archive
                .by_index(i)
                .context(text("errors.archive.access_zip_entry"))?;

            let relative_path = file.enclosed_name().ok_or_else(|| {
                anyhow::anyhow!(text("errors.archive.zip_path_escapes_destination"))
            })?;
            let outpath = dest_dir.join(relative_path);

            if file.is_dir() {
                std::fs::create_dir_all(&outpath)
                    .context(text("errors.archive.create_directory"))?;
            } else {
                if let Some(p) = outpath.parent()
                    && !p.exists()
                {
                    std::fs::create_dir_all(p)
                        .context(text("errors.archive.create_parent_directory"))?;
                }

                let mut outfile =
                    File::create(&outpath).context(text("errors.archive.create_output_file"))?;

                std::io::copy(&mut file, &mut outfile)
                    .context(text("errors.archive.extract_file"))?;
            }

            // Set permissions on Unix
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Some(mode) = file.unix_mode() {
                    std::fs::set_permissions(
                        &outpath,
                        std::fs::Permissions::from_mode(mode & 0o777),
                    )
                    .context(text("errors.archive.set_permissions"))?;
                }
            }
        }

        Ok(())
    }

    async fn extract_auto(&self, archive_path: &Path, dest_dir: &Path) -> Result<()> {
        // Try different extraction methods
        if self.extract_tar_gz(archive_path, dest_dir).await.is_ok() {
            return Ok(());
        }

        if self.extract_zip(archive_path, dest_dir).await.is_ok() {
            return Ok(());
        }

        if self.extract_tar(archive_path, dest_dir).await.is_ok() {
            return Ok(());
        }

        anyhow::bail!(text("errors.archive.unknown_format"))
    }

    pub async fn extract_single_binary(
        &self,
        archive_path: &Path,
        binary_name: &str,
        dest: &Path,
    ) -> Result<()> {
        let temp_dir = tempfile::tempdir().context(text("errors.archive.create_temp_directory"))?;

        self.extract(archive_path, temp_dir.path()).await?;

        // Find the binary in the extracted files
        let binary_path = self.find_binary(temp_dir.path(), binary_name)?;

        // Copy the binary to the destination
        tokio::fs::copy(binary_path, dest)
            .await
            .context(text("errors.archive.copy_binary"))?;

        // Make it executable on Unix
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = tokio::fs::metadata(dest).await?.permissions();
            perms.set_mode(0o755);
            tokio::fs::set_permissions(dest, perms).await?;
        }

        Ok(())
    }

    fn find_binary(&self, dir: &Path, name: &str) -> Result<std::path::PathBuf> {
        use walkdir::WalkDir;

        for entry in WalkDir::new(dir) {
            let entry = entry?;
            let path = entry.path();

            if let Some(file_name) = path.file_name()
                && let Some(file_name_str) = file_name.to_str()
                && (file_name_str == name || file_name_str.starts_with(name))
            {
                // Check if it's an executable file (not a directory)
                if path.is_file() {
                    return Ok(path.to_path_buf());
                }
            }
        }

        anyhow::bail!(text_with(
            "errors.archive.binary_missing",
            &[("name", name)],
        ))
    }
}

impl Default for Extractor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{ArchiveType, Extractor};
    use std::io::Write;
    use std::path::Path;
    use tempfile::tempdir;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    fn create_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = std::fs::File::create(path).expect("create zip file");
        let mut zip = ZipWriter::new(file);
        for (name, contents) in entries {
            zip.start_file(*name, SimpleFileOptions::default())
                .expect("start zip entry");
            zip.write_all(contents).expect("write zip entry");
        }
        zip.finish().expect("finish zip archive");
    }

    #[test]
    fn archive_type_matches_case_insensitive_extensions() {
        let cases = [
            ("release.tar.gz", true),
            ("release.TGZ", true),
            ("release.tar.bz2", true),
            ("release.TBZ2", true),
            ("release.tar", true),
            ("release.ZIP", true),
            ("release.gz", false),
            ("release.tar.xz", false),
            ("release", false),
        ];

        for (name, recognized) in cases {
            assert_eq!(
                !matches!(
                    ArchiveType::from_path(Path::new(name)),
                    ArchiveType::Unknown
                ),
                recognized,
                "archive type for {name}"
            );
        }
    }

    #[tokio::test]
    async fn extract_zip_writes_nested_files_with_contents() {
        let temp = tempdir().expect("temporary directory");
        let archive = temp.path().join("package.zip");
        let destination = temp.path().join("out");
        create_zip(&archive, &[("nested/tool", b"binary payload")]);

        Extractor::new()
            .extract(&archive, &destination)
            .await
            .expect("extract valid zip");

        assert_eq!(
            std::fs::read(destination.join("nested/tool")).expect("read extracted file"),
            b"binary payload"
        );
    }

    #[tokio::test]
    async fn extract_zip_rejects_path_traversal_without_writing_outside_destination() {
        let temp = tempdir().expect("temporary directory");
        let archive = temp.path().join("unsafe.zip");
        let destination = temp.path().join("out");
        let escaped = temp.path().join("escape.txt");
        create_zip(&archive, &[("../escape.txt", b"must not escape")]);

        let result = Extractor::new().extract(&archive, &destination).await;

        assert!(result.is_err(), "unsafe archive entry must fail");
        assert!(
            !escaped.exists(),
            "archive must not write outside destination"
        );
    }

    #[tokio::test]
    async fn extract_unknown_extension_detects_zip_contents() {
        let temp = tempdir().expect("temporary directory");
        let archive = temp.path().join("package.data");
        let destination = temp.path().join("out");
        create_zip(&archive, &[("tool", b"payload")]);

        Extractor::new()
            .extract(&archive, &destination)
            .await
            .expect("detect zip by contents");

        assert_eq!(
            std::fs::read(destination.join("tool")).expect("read extracted file"),
            b"payload"
        );
    }

    #[tokio::test]
    async fn extract_single_binary_finds_prefixed_nested_file() {
        let temp = tempdir().expect("temporary directory");
        let archive = temp.path().join("package.zip");
        let destination = temp.path().join("installed-tool");
        create_zip(&archive, &[("release/bin/tool-v2", b"executable")]);

        Extractor::new()
            .extract_single_binary(&archive, "tool", &destination)
            .await
            .expect("extract matching binary");

        assert_eq!(
            std::fs::read(&destination).expect("read installed binary"),
            b"executable"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(destination)
                .expect("read binary metadata")
                .permissions()
                .mode();
            assert_ne!(mode & 0o111, 0, "installed binary should be executable");
        }
    }

    #[test]
    fn find_binary_requires_a_matching_file() {
        let temp = tempdir().expect("temporary directory");
        std::fs::create_dir_all(temp.path().join("tool-dir")).expect("create directory");
        std::fs::write(temp.path().join("other"), b"content").expect("create unrelated file");

        let result = Extractor::new().find_binary(temp.path(), "tool");

        assert!(result.is_err());
        assert!(
            result
                .expect_err("missing binary must return an error")
                .to_string()
                .contains("not found in archive")
        );
    }
}
