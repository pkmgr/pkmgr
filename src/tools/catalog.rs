use crate::binary::Repository;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCategory {
    Developer,
    Infrastructure,
    Security,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub struct CatalogEntry {
    pub name: &'static str,
    pub description: &'static str,
    pub category: ToolCategory,
    pub repository: &'static str,
    pub executable: &'static str,
    pub companions: &'static [&'static str],
    pub configuration: Option<&'static str>,
}

impl CatalogEntry {
    pub fn source(&self) -> anyhow::Result<Repository> {
        Repository::parse(self.repository)
    }
}

macro_rules! entry {
    ($name:literal, $description:literal, $category:ident, $repo:literal, $exe:literal) => {
        CatalogEntry {
            name: $name,
            description: $description,
            category: ToolCategory::$category,
            repository: $repo,
            executable: $exe,
            companions: &[],
            configuration: None,
        }
    };
}

macro_rules! configured_entry {
    ($name:literal, $description:literal, $category:ident, $repo:literal, $exe:literal, $configuration:literal) => {
        CatalogEntry {
            name: $name,
            description: $description,
            category: ToolCategory::$category,
            repository: $repo,
            executable: $exe,
            companions: &[],
            configuration: Some($configuration),
        }
    };
}

macro_rules! companion_entry {
    ($name:literal, $description:literal, $category:ident, $repo:literal, $exe:literal, [$($companion:literal),+ $(,)?]) => {
        CatalogEntry {
            name: $name,
            description: $description,
            category: ToolCategory::$category,
            repository: $repo,
            executable: $exe,
            companions: &[$($companion),+],
            configuration: None,
        }
    };
}

const CATALOG: &[CatalogEntry] = &[
    entry!(
        "atuin",
        "Shell history sync and search",
        Developer,
        "atuinsh/atuin",
        "atuin"
    ),
    companion_entry!(
        "age",
        "Modern file encryption tool",
        Security,
        "FiloSottile/age",
        "age",
        ["age-keygen"]
    ),
    entry!(
        "act",
        "Run GitHub Actions locally",
        Developer,
        "nektos/act",
        "act"
    ),
    entry!(
        "bat",
        "A cat clone with syntax highlighting",
        Developer,
        "sharkdp/bat",
        "bat"
    ),
    entry!(
        "bottom",
        "System process and resource monitor",
        Developer,
        "ClementTsang/bottom",
        "btm"
    ),
    entry!(
        "delta",
        "Syntax highlighting pager for Git",
        Developer,
        "dandavison/delta",
        "delta"
    ),
    entry!(
        "dust",
        "Disk usage visualizer",
        Developer,
        "bootandy/dust",
        "dust"
    ),
    entry!("duf", "Disk usage utility", Developer, "muesli/duf", "duf"),
    entry!(
        "eza",
        "Modern ls replacement",
        Developer,
        "eza-community/eza",
        "eza"
    ),
    entry!(
        "fd",
        "Simple and fast file finder",
        Developer,
        "sharkdp/fd",
        "fd"
    ),
    entry!(
        "fastfetch",
        "System information display",
        Developer,
        "fastfetch-cli/fastfetch",
        "fastfetch"
    ),
    entry!(
        "fzf",
        "Command-line fuzzy finder",
        Developer,
        "junegunn/fzf",
        "fzf"
    ),
    entry!(
        "gh",
        "GitHub command-line client",
        Developer,
        "cli/cli",
        "gh"
    ),
    entry!(
        "gitleaks",
        "Detect secrets in Git repositories",
        Security,
        "gitleaks/gitleaks",
        "gitleaks"
    ),
    entry!(
        "glow",
        "Markdown reader for the terminal",
        Developer,
        "charmbracelet/glow",
        "glow"
    ),
    configured_entry!(
        "garage",
        "Self-hosted S3-compatible object storage",
        Infrastructure,
        "deuxfleurs-org/garage",
        "garage",
        "Garage creates its config and data directories on first run; review bind addresses and replication settings before starting it."
    ),
    entry!(
        "jq",
        "Command-line JSON processor",
        Developer,
        "jqlang/jq",
        "jq"
    ),
    entry!(
        "just",
        "Command runner for project recipes",
        Developer,
        "casey/just",
        "just"
    ),
    entry!(
        "helm",
        "Kubernetes package manager",
        Infrastructure,
        "helm/helm",
        "helm"
    ),
    entry!(
        "lazygit",
        "Terminal UI for Git",
        Developer,
        "jesseduffield/lazygit",
        "lazygit"
    ),
    configured_entry!(
        "minikube",
        "Local Kubernetes development cluster",
        Infrastructure,
        "kubernetes/minikube",
        "minikube",
        "Install kubectl separately, then run `minikube start` to create a local cluster."
    ),
    configured_entry!(
        "mise",
        "Polyglot development tool and runtime manager",
        Developer,
        "jdx/mise",
        "mise",
        "Run `mise activate` for your shell and install runtimes with `mise use --global <tool>@<version>`."
    ),
    configured_entry!(
        "ollama",
        "Run large language models locally",
        Developer,
        "ollama/ollama",
        "ollama",
        "Run `ollama serve` to start the local service, then `ollama pull <model>` to download a model."
    ),
    entry!(
        "procs",
        "Modern process viewer",
        Developer,
        "dalance/procs",
        "procs"
    ),
    entry!(
        "ripgrep",
        "Fast recursive text search",
        Developer,
        "BurntSushi/ripgrep",
        "rg"
    ),
    configured_entry!(
        "sops",
        "Encrypted file editor for secrets",
        Security,
        "getsops/sops",
        "sops",
        "Configure a supported age, PGP, or cloud KMS key before encrypting files."
    ),
    entry!(
        "shellcheck",
        "Static analysis for shell scripts",
        Developer,
        "koalaman/shellcheck",
        "shellcheck"
    ),
    entry!(
        "shfmt",
        "Shell script formatter",
        Developer,
        "mvdan/sh",
        "shfmt"
    ),
    entry!(
        "starship",
        "Cross-shell prompt",
        Developer,
        "starship/starship",
        "starship"
    ),
    configured_entry!(
        "tilt",
        "Local Kubernetes development workflow",
        Infrastructure,
        "tilt-dev/tilt",
        "tilt",
        "Create a Tiltfile for the project, then run `tilt up` from its directory."
    ),
    entry!(
        "yq",
        "Command-line YAML, JSON, and XML processor",
        Developer,
        "mikefarah/yq",
        "yq"
    ),
    entry!(
        "uv",
        "Fast Python package and project manager",
        Developer,
        "astral-sh/uv",
        "uv"
    ),
    entry!(
        "zoxide",
        "Smarter directory navigation",
        Developer,
        "ajeetdsouza/zoxide",
        "zoxide"
    ),
];

pub fn catalog() -> &'static [CatalogEntry] {
    CATALOG
}

pub fn lookup(name: &str) -> Option<&'static CatalogEntry> {
    CATALOG
        .iter()
        .find(|entry| entry.name.eq_ignore_ascii_case(name.trim()))
}

pub fn search(query: &str) -> Vec<&'static CatalogEntry> {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return catalog().iter().collect();
    }
    CATALOG
        .iter()
        .filter(|entry| {
            entry.name.contains(&query)
                || entry.description.to_ascii_lowercase().contains(&query)
                || format!("{:?}", entry.category)
                    .to_ascii_lowercase()
                    .contains(&query)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_sources_parse_and_executable_names_are_safe() {
        assert!(catalog().len() >= 10);
        for entry in catalog() {
            assert_eq!(
                entry.source().expect("catalog source parses").path,
                entry.repository
            );
            assert!(crate::binary::safe_binary_name(entry.executable).is_ok());
        }
    }

    #[test]
    fn lookup_is_case_insensitive_and_search_matches_description() {
        assert_eq!(lookup("RIPGREP").unwrap().executable, "rg");
        assert!(
            search("directory navigation")
                .iter()
                .any(|entry| entry.name == "zoxide")
        );
        assert!(lookup("not-a-curated-tool").is_none());
    }

    #[test]
    fn age_catalog_entry_declares_its_companion_executable() {
        assert_eq!(lookup("age").unwrap().companions, &["age-keygen"]);
    }
}
