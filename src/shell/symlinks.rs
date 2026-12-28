use crate::ui::output::Output;
use anyhow::{Context, Result, bail};
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;
#[cfg(windows)]
use std::os::windows::fs::symlink_file as symlink;
use std::path::{Path, PathBuf};

/// Language command symlinks manager
pub struct SymlinkManager {
    output: Output,
}

impl SymlinkManager {
    pub fn new(output: Output) -> Self {
        Self { output }
    }

    /// Set up all language command symlinks
    pub fn setup_symlinks(&self, install_dir: Option<PathBuf>) -> Result<()> {
        let pkmgr_binary = self.find_pkmgr_binary()?;
        let symlink_dir = self.get_symlink_directory(install_dir)?;
        self.setup_symlinks_at(&pkmgr_binary, &symlink_dir)?;
        self.check_path_configuration(&symlink_dir)?;
        Ok(())
    }

    fn setup_symlinks_at(&self, pkmgr_binary: &Path, symlink_dir: &Path) -> Result<()> {
        // Ensure the symlink directory exists
        fs::create_dir_all(symlink_dir).context(crate::common::i18n::text_with(
            "shell.symlinks.create_directory_failed",
            &[("path", &symlink_dir.display().to_string())],
        ))?;

        self.output
            .section(&crate::common::i18n::text("shell.symlinks.setup_title"));

        // Define all the symlinks to create according to CLAUDE.md spec
        let symlinks = vec![
            // Python
            ("python", "🐍"),
            ("python3", "🐍"),
            ("pip", "🐍"),
            ("pip3", "🐍"),
            // Node.js
            ("node", "📦"),
            ("npm", "📦"),
            ("npx", "📦"),
            ("yarn", "📦"),
            // Ruby
            ("ruby", "💎"),
            ("gem", "💎"),
            ("bundle", "💎"),
            ("irb", "💎"),
            // Rust
            ("cargo", "🦀"),
            ("rustc", "🦀"),
            ("rustup", "🦀"),
            // Go
            ("go", "🐹"),
            ("gofmt", "🐹"),
            // Java
            ("java", "☕"),
            ("javac", "☕"),
            ("jar", "☕"),
            // .NET
            ("dotnet", "🔷"),
            // PHP
            ("php", "🐘"),
            ("composer", "🐘"),
        ];

        let mut created_count = 0;
        let mut skipped_count = 0;

        for (command, emoji) in symlinks {
            let symlink_path = symlink_dir.join(command);

            // Check if symlink already exists and points to our binary
            if symlink_path.exists() {
                if let Ok(target) = fs::read_link(&symlink_path) {
                    if target == pkmgr_binary {
                        self.output.info(&crate::common::i18n::text_with(
                            "shell.symlinks.already_exists",
                            &[
                                ("emoji", emoji),
                                ("command", command),
                                ("path", &target.display().to_string()),
                            ],
                        ));
                        skipped_count += 1;
                        continue;
                    } else {
                        self.output.warn(&crate::common::i18n::text_with(
                            "shell.symlinks.replacing_target",
                            &[
                                ("emoji", emoji),
                                ("command", command),
                                ("path", &target.display().to_string()),
                            ],
                        ));
                        fs::remove_file(&symlink_path)?;
                    }
                } else {
                    self.output.warn(&crate::common::i18n::text_with(
                        "shell.symlinks.replacing_non_link",
                        &[("emoji", emoji), ("command", command)],
                    ));
                    fs::remove_file(&symlink_path)?;
                }
            }

            // Create the symlink
            symlink(pkmgr_binary, &symlink_path).context(crate::common::i18n::text_with(
                "shell.symlinks.create_failed",
                &[
                    ("link", &symlink_path.display().to_string()),
                    ("target", &pkmgr_binary.display().to_string()),
                ],
            ))?;

            self.output.success(&crate::common::i18n::text_with(
                "shell.symlinks.created",
                &[
                    ("emoji", emoji),
                    ("command", command),
                    ("path", &pkmgr_binary.display().to_string()),
                ],
            ));
            created_count += 1;
        }

        // Summary
        if created_count > 0 {
            self.output.success(&crate::common::i18n::plural(
                "shell.symlinks.created_count",
                created_count as f64,
                &[("count", &self.output.format_count(created_count as u64))],
            ));
        }
        if skipped_count > 0 {
            self.output.info(&crate::common::i18n::plural(
                "shell.symlinks.skipped_count",
                skipped_count as f64,
                &[("count", &self.output.format_count(skipped_count as u64))],
            ));
        }

        Ok(())
    }

    /// Remove all language command symlinks
    pub fn remove_symlinks(&self, install_dir: Option<PathBuf>) -> Result<()> {
        let pkmgr_binary = self.find_pkmgr_binary()?;
        let symlink_dir = self.get_symlink_directory(install_dir)?;
        self.remove_symlinks_at(&pkmgr_binary, &symlink_dir)
    }

    fn remove_symlinks_at(&self, pkmgr_binary: &Path, symlink_dir: &Path) -> Result<()> {
        self.output
            .section(&crate::common::i18n::text("shell.symlinks.remove_title"));

        if !symlink_dir.exists() {
            self.output.info(&crate::common::i18n::text(
                "shell.symlinks.directory_missing",
            ));
            return Ok(());
        }

        let mut removed_count = 0;

        // Read directory and find symlinks pointing to pkmgr
        for entry in fs::read_dir(symlink_dir)? {
            let entry = entry?;
            let path = entry.path();

            if path.is_symlink()
                && let Ok(target) = fs::read_link(&path)
                && target == pkmgr_binary
            {
                fs::remove_file(&path)?;
                self.output.success(&crate::common::i18n::text_with(
                    "shell.symlinks.removed",
                    &[("name", &path.file_name().unwrap().to_string_lossy())],
                ));
                removed_count += 1;
            }
        }

        if removed_count > 0 {
            self.output.success(&crate::common::i18n::plural(
                "shell.symlinks.removed_count",
                removed_count as f64,
                &[("count", &self.output.format_count(removed_count as u64))],
            ));
        } else {
            self.output
                .info(&crate::common::i18n::text("shell.symlinks.none_to_remove"));
        }

        Ok(())
    }

    /// Find the pkmgr binary path
    fn find_pkmgr_binary(&self) -> Result<PathBuf> {
        // First, try to find pkmgr in PATH
        if let Ok(pkmgr_path) = which::which("pkmgr") {
            return Ok(pkmgr_path);
        }

        // Try common installation locations
        let possible_paths = vec![
            "/usr/local/bin/pkmgr",
            "/usr/bin/pkmgr",
            "~/.local/bin/pkmgr",
            "./target/release/pkmgr", // For development
        ];

        for path_str in possible_paths {
            let path = if path_str.starts_with('~') {
                if let Some(home) = dirs::home_dir() {
                    home.join(&path_str[2..]) // Remove "~/"
                } else {
                    continue;
                }
            } else {
                PathBuf::from(path_str)
            };

            if path.exists() && path.is_file() {
                return Ok(path);
            }
        }

        bail!(
            "{}",
            crate::common::i18n::text("shell.symlinks.binary_not_found")
        )
    }

    /// Get the directory where symlinks should be created
    fn get_symlink_directory(&self, install_dir: Option<PathBuf>) -> Result<PathBuf> {
        if let Some(dir) = install_dir {
            return Ok(dir.join("bin"));
        }

        // Use ~/.local/bin as default (per CLAUDE.md spec)
        if let Some(home) = dirs::home_dir() {
            Ok(home.join(".local/bin"))
        } else {
            bail!(
                "{}",
                crate::common::i18n::text("shell.symlinks.home_not_found")
            )
        }
    }

    /// Check if the symlink directory is in PATH
    fn check_path_configuration(&self, symlink_dir: &Path) -> Result<()> {
        let path_env = std::env::var("PATH").unwrap_or_default();
        let path_dirs: Vec<&str> = path_env.split(':').collect();

        let symlink_dir_str = symlink_dir.to_string_lossy();

        if path_dirs.contains(&symlink_dir_str.as_ref()) {
            self.output.success(&crate::common::i18n::text_with(
                "shell.symlinks.in_path",
                &[("path", &symlink_dir.display().to_string())],
            ));
        } else {
            self.output.warn(&crate::common::i18n::text_with(
                "shell.symlinks.not_in_path",
                &[("path", &symlink_dir.display().to_string())],
            ));
            self.output.info(&crate::common::i18n::text_with(
                "shell.symlinks.add_path_hint",
                &[("path", &symlink_dir.display().to_string())],
            ));
            self.output.info(&crate::common::i18n::text(
                "shell.symlinks.add_path_command",
            ));
        }

        Ok(())
    }

    /// List current symlinks
    pub fn list_symlinks(&self, install_dir: Option<PathBuf>) -> Result<()> {
        let pkmgr_binary = self.find_pkmgr_binary()?;
        let symlink_dir = self.get_symlink_directory(install_dir)?;
        self.list_symlinks_at(&pkmgr_binary, &symlink_dir)
    }

    fn list_symlinks_at(&self, pkmgr_binary: &Path, symlink_dir: &Path) -> Result<()> {
        self.output
            .section(&crate::common::i18n::text("shell.symlinks.list_title"));

        if !symlink_dir.exists() {
            self.output.info(&crate::common::i18n::text(
                "shell.symlinks.directory_missing",
            ));
            return Ok(());
        }

        let mut symlinks = Vec::new();

        // Read directory and find symlinks pointing to pkmgr
        for entry in fs::read_dir(symlink_dir)? {
            let entry = entry?;
            let path = entry.path();

            if path.is_symlink()
                && let Ok(target) = fs::read_link(&path)
                && target == pkmgr_binary
            {
                symlinks.push(path.file_name().unwrap().to_string_lossy().to_string());
            }
        }

        if symlinks.is_empty() {
            self.output
                .info(&crate::common::i18n::text("shell.symlinks.none_found"));
            self.output
                .info(&crate::common::i18n::text("shell.symlinks.create_hint"));
        } else {
            symlinks.sort();
            self.output.info(&crate::common::i18n::plural(
                "shell.symlinks.found_count",
                symlinks.len() as f64,
                &[
                    ("count", &symlinks.len().to_string()),
                    ("path", &symlink_dir.display().to_string()),
                ],
            ));

            for symlink in symlinks {
                self.output.info(&crate::common::i18n::text_with(
                    "shell.symlinks.entry",
                    &[("name", &symlink)],
                ));
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn manager() -> SymlinkManager {
        SymlinkManager::new(Output::new("never".to_string(), false))
    }

    fn binary(dir: &Path) -> PathBuf {
        let path = dir.join("pkmgr");
        fs::write(&path, b"test binary").expect("create test binary");
        path
    }

    #[test]
    fn explicit_install_directory_uses_its_bin_subdirectory() {
        let temp = crate::test_support::tempdir();
        let manager = manager();

        assert_eq!(
            manager
                .get_symlink_directory(Some(temp.path().to_path_buf()))
                .expect("symlink directory"),
            temp.path().join("bin")
        );
    }

    #[test]
    fn setup_creates_all_language_links_and_skips_ones_already_managed() {
        let temp = crate::test_support::tempdir();
        let executable = binary(temp.path());
        let links = temp.path().join("bin");
        let manager = manager();

        manager
            .setup_symlinks_at(&executable, &links)
            .expect("create language symlinks");
        let first_count = fs::read_dir(&links)
            .expect("read symlink directory")
            .count();
        manager
            .setup_symlinks_at(&executable, &links)
            .expect("repeat symlink setup");

        assert_eq!(first_count, 23);
        assert_eq!(
            fs::read_dir(&links)
                .expect("read symlink directory")
                .count(),
            23
        );
        for command in [
            "python", "pip3", "node", "npm", "ruby", "cargo", "go", "java", "dotnet", "php",
        ] {
            assert_eq!(
                fs::read_link(links.join(command)).expect("read link"),
                executable
            );
        }
    }

    #[test]
    fn setup_replaces_conflicting_links_and_files_without_touching_unrelated_links() {
        let temp = crate::test_support::tempdir();
        let executable = binary(temp.path());
        let other = temp.path().join("other");
        fs::write(&other, b"other target").expect("create unrelated target");
        let links = temp.path().join("bin");
        fs::create_dir_all(&links).expect("create symlink directory");
        symlink(&other, links.join("python")).expect("create conflicting symlink");
        fs::write(links.join("node"), b"existing file").expect("create conflicting file");
        symlink(&other, links.join("unrelated")).expect("create unrelated symlink");

        manager()
            .setup_symlinks_at(&executable, &links)
            .expect("replace conflicting paths");

        assert_eq!(
            fs::read_link(links.join("python")).expect("read python link"),
            executable
        );
        assert_eq!(
            fs::read_link(links.join("node")).expect("read node link"),
            executable
        );
        assert_eq!(
            fs::read_link(links.join("unrelated")).expect("read unrelated link"),
            other
        );
    }

    #[test]
    fn list_and_remove_only_handle_links_to_the_pkmgr_binary() {
        let temp = crate::test_support::tempdir();
        let executable = binary(temp.path());
        let other = temp.path().join("other");
        fs::write(&other, b"other target").expect("create unrelated target");
        let links = temp.path().join("bin");
        fs::create_dir_all(&links).expect("create symlink directory");
        symlink(&executable, links.join("python")).expect("create managed link");
        symlink(&executable, links.join("node")).expect("create managed link");
        symlink(&other, links.join("unrelated")).expect("create unrelated link");
        fs::write(links.join("plain-file"), b"not a link").expect("create regular file");

        manager()
            .list_symlinks_at(&executable, &links)
            .expect("list managed links");
        manager()
            .remove_symlinks_at(&executable, &links)
            .expect("remove managed links");

        assert!(!links.join("python").exists());
        assert!(!links.join("node").exists());
        assert_eq!(
            fs::read_link(links.join("unrelated")).expect("read unrelated link"),
            other
        );
        assert_eq!(
            fs::read(links.join("plain-file")).expect("read regular file"),
            b"not a link"
        );
    }

    #[test]
    fn list_and_remove_handle_a_missing_directory() {
        let temp = crate::test_support::tempdir();
        let executable = binary(temp.path());
        let links = temp.path().join("missing");

        manager()
            .list_symlinks_at(&executable, &links)
            .expect("list missing directory");
        manager()
            .remove_symlinks_at(&executable, &links)
            .expect("remove from missing directory");
        assert!(!links.exists());
    }
}
