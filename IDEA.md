## Project description

pkmgr (CasjaysDev Package Manager) gives developers and system users one
consistent command-line interface for common software-management tasks across
different operating systems. It builds on the package managers and trusted
release sources users already rely on, while providing related tools for
language versions, standalone binaries, Linux installation media, and system
diagnostics.

The project aims to make these tasks easier to discover and safer to carry out
without replacing native package managers or requiring a hosted service. It
also provides one clear, consistent terminal experience across native tools
whose own output and progress displays differ. The same application supports
scripted command use and interactive terminal workflows; available operations
depend on the platform and its installed tools.

## Project variables

project_name:     pkmgr
project_org:      pkmgr
# STABLE — initialized from project_name; change only on an explicit rename or fork reset
internal_name:    pkmgr
# STABLE — initialized from project_org; change only on an explicit rename or fork reset
internal_org:     pkmgr
app_name:         CasjaysDev Package Manager
crate_name:       pkmgr
maintainer_name:  Jason Hempstead
maintainer_email: jason@casjaysdev.pro

## Business logic

**Target users:**
- People who manage software on Linux, macOS, Windows, or BSD systems.
- Developers who need to manage language runtimes and development binaries
  across projects or machines.

**Surfaces:**
- GUI: no.
- TUI: yes, for interactive terminal workflows such as prompts and the USB
  setup wizard.
- CLI: yes, for direct commands and scripting.

**Features:**
- **System packages:** Search, inspect, install, remove, and update packages
  through available native managers, including APT, DNF, pacman, Homebrew,
  winget, Chocolatey, and Scoop.
- **Language runtimes and packages:** Select and manage versions of Python,
  Node.js, Ruby, Go, Rust, PHP, Java, .NET, Perl, and Lua, including
  project-specific version selection where supported. Provide a common interface
  to the installed runtime package tools, including pip, npm/Yarn, RubyGems,
  CPAN, Go modules, Cargo, and LuaRocks where available.
- **Localization:** Translate user-facing CLI and TUI text, including help,
  into Arabic, Belarusian, Bengali, Chinese, English, French, German, Italian,
  Japanese, Korean, Persian, Polish, Portuguese, Russian, Spanish, Thai, and
  Ukrainian. Select message language through `LANG`, `LC_ALL`, and
  `LC_MESSAGES`; use `LC_NUMERIC` for number formatting and `LC_TIME` for date
  and time formatting. Use `TZ` when valid and otherwise the operating-system
  time zone.
- **Curated developer tools:** Install, configure, update, and remove a
  maintained catalog of developer, infrastructure, cloud, security, and AI
  tools. Record which tools pkmgr installed and support user-level and
  explicitly requested system-level destinations.
- **Standalone releases:** Search and inspect public releases; select a
  compatible asset by operating system and architecture; install, update, list,
  and remove managed tools from GitHub, GitLab, and Gitea-compatible sources.
  Handle single binaries and supported archives, including tools with companion
  files.
- **Installation media:** Discover current or pinned images for supported Linux
  distributions and other supported operating systems, download with retry and
  resume support, verify against available published checksums or signatures,
  and write an image to removable USB media. Support release pages, mirrors,
  and torrent fallback when available and configured.
- **Repositories:** Manage supported third-party package repositories and
  their signing keys when needed for package installation.
- **Diagnostics and recovery:** Inspect common package-manager problems and
  offer known corrective actions.
- **Profiles and shell integration:** Save or restore package selections and
  integrate language commands and completions with supported shells.
- **Package history and recovery:** Record searchable snapshots of installed
  package and managed-tool state around package-changing operations. Snapshots
  include exact versions and dependency relationships when the owning manager
  exposes them. Users can compare snapshots and restore a previous whole-system
  package state or selected packages through the relevant native managers.
- **Desired-state profiles:** Save package and tool selections with requested
  versions and sources where available, compare a profile with the current
  system, and apply the resulting plan to recreate or sync an environment.
- **Package insight and update planning:** Explain why a package is installed,
  show reverse dependencies where the manager exposes them, and preview update
  versions, sources, and planned package changes before applying them.
- **Package provenance and platform capabilities:** Show source and available
  checksum or signature verification details for packages and releases, and
  explain which operations are supported by the current platform and installed
  managers.
- **Package maintenance:** Manage package signing-key recovery, package cache
  maintenance, and package-list import/export through explicit commands and
  the platform's native tools.
- **Local configuration and cache:** Keep user preferences, managed-tool
  records, profiles, catalog selections, and reusable downloads available
  between runs.
- **Consistent terminal output:** Present pkmgr-owned status, prompts, errors,
  spinners, and progress bars in a shared application style. Summarize native
  tool activity in that style instead of passing through each tool's unrelated
  presentation; retain useful command details for diagnosis.

### Commands

| Command | Arguments | Flags | Description |
|---------|-----------|-------|-------------|
| `info` | `<package>` | - | Show package details, source, and available verification information |
| `update` | `[packages...]` | `--dry-run` | Preview package updates without applying them, or apply the updates |
| `history` | `[query]` | `--package <name>` · `--source <manager>` · `--since <timestamp>` · `--until <timestamp>` | Search package snapshots and operation history |
| `history compare` | `<older> <newer>` | - | Compare two package snapshots |
| `restore` | `[snapshot]` | `--package <name>...` (repeatable) | Restore the newest recovery snapshot by default, or a selected snapshot or package subset |
| `why` | `<package>` | `--reverse {boolean}=false` | Explain why a package is installed and, when requested, show packages that depend on it |
| `capabilities` | - | - | Show package operations supported by the current platform and installed managers |
| `profile sync` | `<name>` | - | Compare and apply a desired-state profile to the current system |

Snapshot arguments accept a newest-first ordinal or a `%Y%m%d%H%M` timestamp.
The default `restore` target and `restore 1` are the same newest recovery
snapshot. Command names are lowercase; nested commands use a space. Command
flags use long names and follow AI.md's boolean and completion rules.

**Data models:**
- **Package:** A package name and its source manager; the native package manager
  or language registry remains authoritative for installed state and package
  metadata.
- **Managed tool:** Catalog or release source, selected version and asset,
  installation scope, installed paths, and any supported configuration state
  for a tool installed through pkmgr.
- **Language selection:** A requested runtime and version, resolved from
  project or user preferences and available installations.
- **Profile:** A user-managed record of package selections for later export or
  restoration.
- **ISO image:** Distribution and version metadata, local image path, and
  verification information for downloaded media.
- **Configuration and cache:** Per-user preferences and reusable downloaded
  data. No hosted account or remote user database is part of the product.
- **Package snapshot:** A timestamped observation of installed package and
  managed-tool names, versions, manager/source, architecture, and explicit or
  dependency-installed status when available. A snapshot also records the
  package-changing operation and its result. Package managers remain the owners
  of installed state and dependency metadata.
- **Restore plan:** The package additions, removals, upgrades, and downgrades
  needed to match a selected snapshot, with unavailable versions identified
  before restore.
- **Desired-state profile:** A portable selection of packages and tools,
  including version and source constraints where supported.

**User flows:**
- **Manage a system package:** Search or inspect a package, choose an operation,
  and let the platform's native manager perform it; report its outcome.
- **Manage a language package:** Select the runtime and package ecosystem,
  search or inspect a package, and delegate install or removal to the ecosystem
  tool while preserving its registry and installed-state ownership.
- **Use a language version:** Request a version or invoke a supported language
  command, resolve the applicable project or user selection, then use or offer
  to install that version.
- **Install a release binary:** Identify a public repository and version, select
  a compatible release asset, download and verify it, install it, and record
  its source, version, and local paths for later update or removal.
- **Manage a curated tool:** Find a supported tool, install it from its declared
  source, run its supported configuration flow, and later update or remove only
  the files recorded as managed by pkmgr.
- **Prepare installation media:** Choose a distribution and version, download
  and verify its ISO, identify removable USB media, then write and verify the
  selected image.
- **Diagnose a system:** Inspect available package-manager state, present
  detected issues, and apply a corrective action only through the relevant
  system tool.
- **Move package selections:** Export a profile from one environment and use it
  to restore the requested selections in another compatible environment.
- **Review package history:** Search snapshots by package, version, source,
  operation, or time; compare two snapshots to see package and version changes.
- **Restore package state:** Select a snapshot or package subset, review the
  native-manager restore plan and unavailable versions, then apply the plan.
  The default restore target is the newest recovery snapshot; explicit snapshot
  selectors use newest-first ordering, with `1` selecting that same snapshot.
- **Recreate an environment:** Compare a desired-state profile with the
  current machine, review differences and platform limitations, then apply the
  supported package and tool changes.
- **Plan and inspect package changes:** Preview available updates and explain
  a package's source, install reason, and reverse dependencies when the
  platform's manager provides that information.
- **Review an operation:** Follow a consistent pkmgr status and progress view
  while native tools work, then receive a concise result and diagnostic details
  when an operation fails.

**Business rules:**
- Native package managers own system package installation state; pkmgr provides
  a common interface and does not replace their package databases.
- Language package tools own their registries and installed package state;
  pkmgr provides a common interface and delegates to those tools rather than
  reimplementing their package databases.
- Package snapshots are historical observations and restore targets; they do
  not replace native package databases. Each snapshot identifies the manager
  and source that own each recorded item, and records whether dependency and
  install-reason details are available.
- Package-changing operations capture a recovery snapshot before changing
  installed state. Snapshot ordinals are newest first; the default restore
  target and ordinal `1` refer to the same newest recovery snapshot. Timestamp
  selectors identify recorded snapshots, while ordinal selection disambiguates
  snapshots that share a displayed timestamp.
- Restore applies a reviewed plan through native package managers and tools.
  It reports unavailable versions or artifacts and never claims an exact
  rollback when the required version cannot be obtained. Restoring packages
  does not restore arbitrary system files, user data, or service state.
- Snapshot and profile data remain local to the user. Package archives may be
  cached for recovery where available, subject to user-configurable retention;
  snapshots and profiles do not contain repository credentials or secrets.
- Package-source and verification details are shown only when provided by the
  relevant manager or release source. pkmgr does not claim verification that
  the source did not perform.
- Update previews and dependency explanations reflect the selected manager's
  available metadata; unavailable dependency or capability information is
  identified rather than inferred.
- The available operations and package sources depend on the operating system,
  architecture, configured repositories, and installed native tools.
- System-wide package and repository changes may require operating-system
  privileges. User-level language and binary management should remain available
  where the selected source supports it.
- A downloaded ISO must be verified against available published verification
  data before it is treated as verified.
- Release and catalog downloads must identify their source and selected
  platform asset. Updates and removal operate only on paths recorded as managed
  by pkmgr; never infer ownership from a matching executable name.
- Native tool output is captured or adapted into consistent pkmgr status and
  progress displays. It must not make normal output style depend on the native
  tool being invoked; diagnostic details remain available when needed.
- Automatic ANSI color and emoji output is limited to appropriate terminal
  output. A non-empty `NO_COLOR` disables all ANSI color and emoji output, and
  no flag or setting overrides it. Respect AI.md's `TERM=dumb`, TTY, and
  explicit color rules; use readable text equivalents when color or emoji is
  unavailable. Progress output must remain understandable without animation,
  ANSI sequences, or emoji.
- USB writing is destructive: only removable media is in scope, and the target
  device must be clearly identified before its contents are overwritten.
- Error recovery uses deterministic known cases and corrective actions; it does
  not use AI or machine learning and must not silently bypass native safety
  checks.
- pkmgr must not execute downloaded or remote shell scripts as part of its
  package, binary, or repository workflows.

**Platform constraints:**
- The intended platform families are Linux, macOS, Windows, and BSD. Support
  varies by command and by availability of a compatible native package manager
  or release asset.
- Published release artifacts cover Linux amd64/arm64, Windows amd64/arm64,
  macOS amd64/arm64, FreeBSD amd64/arm64, and NetBSD amd64. The supported BSD
  release targets are `x86_64-unknown-freebsd`, `aarch64-unknown-freebsd`, and
  `x86_64-unknown-netbsd`; OpenBSD and NetBSD arm64 are not in the release
  matrix. BSD releases rely only on libraries provided by the target OS base
  system and do not ship third-party dynamic libraries.
- Linux distribution-specific repository, package, and removable-device
  behavior must account for differences between distributions.
- USB operations require a detectable removable device and sufficient
  permissions. No GUI or display server is required.
- The application is a local client; it does not host a network service or
  require a companion daemon.

**Trust boundaries & abuse cases:**
- Package names and options supplied by the user are untrusted input; operations
  are delegated to the selected native manager, and pkmgr must not turn them
  into shell-script execution.
- Package repositories and release hosts provide externally controlled
  metadata and downloads. Use available signature or checksum verification and
  make the source and verification result clear to the user.
- A wrong or spoofed USB target can cause irreversible data loss; restrict the
  workflow to removable devices and require clear target identification before
  writing.
- Diagnostic repair may change system state; show the proposed action and use
  the native tool's privilege and safety behavior.
- Local configuration, profiles, and managed-binary records are user data and
  must not be exposed to other local users through overly broad permissions.

**Security exceptions:** The production container runs as root and does not drop
privileges because pkmgr delegates explicitly requested system package and
repository operations to native package managers, which require root. The
container is invoked for a user-selected command and does not run as a service.

**Outbound network use:**
- Native package managers contact their configured repositories to search,
  download, and update packages under their own trust and authentication model.
- Public release services such as GitHub and GitLab provide binary release
  metadata and assets; Gitea-compatible instances may be configured as release
  sources.
- Distribution sources provide ISO images and their checksum or signature
  metadata. No pkmgr-hosted service is required.

**Stored data location (per-user):**
- User configuration and preferences, profiles, cached downloads, and records
  of binaries managed by pkmgr are stored in per-user configuration, data, and
  cache locations associated with the stable `pkmgr` application identity.
- System package state remains with the operating system's native package
  manager. Downloaded ISO images are local user-managed data.

**License exceptions:** bundled SQLite through `rusqlite` for local package
history, snapshots, and restore metadata. SQLite is statically linked; the
runtime does not require a system SQLite library. Preserve the upstream SQLite
license notices as required by AI.md.
