# pkmgr

[![CI](https://github.com/pkmgr/pkmgr/actions/workflows/ci.yml/badge.svg)](https://github.com/pkmgr/pkmgr/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/pkmgr/pkmgr)](https://github.com/pkmgr/pkmgr/releases)
[![License](https://img.shields.io/badge/license-MIT%20source%20%7C%20GPL--3.0%20binaries-blue.svg)](LICENSE.md)
[![Docs](https://img.shields.io/badge/docs-repository-blue)](https://github.com/pkmgr/pkmgr/tree/main/docs)

## About

pkmgr is a local package-management application from CasjaysDev. It provides a
consistent command-line interface for native system package managers and
related developer tools. It does not replace native package databases or
require a hosted account or service.

The project targets Linux, macOS, Windows, and BSD. Available commands depend
on the operating system, architecture, configured repositories, and installed
native tools. See [IDEA.md](IDEA.md) for the product scope and [AI.md](AI.md)
for the implementation specification.

## Features

- Search, inspect, install, remove, and update system packages through
  supported native managers: APT, DNF, pacman, Homebrew, winget, Chocolatey,
  and Scoop.
- Select and manage versions of Python, Node.js, Ruby, Go, Rust, PHP, Java, and
  .NET, including project-specific selections where supported.
- Search, install, update, list, and remove compatible binaries from GitHub,
  GitLab, and configured Gitea-compatible releases.
- Find Linux distribution images, download and verify ISO files, and write an
  image to removable USB media.
- Manage supported package repositories and signing keys.
- Diagnose common package-manager issues and offer known recovery actions.
- Export or restore package profiles, manage configuration and cache data, and
  integrate supported shells.

## Installation

Download the release artifact for your operating system and architecture from
the [GitHub releases page](https://github.com/pkmgr/pkmgr/releases). Verify the
artifact with the published `sha256.txt` or `sha512.txt` before installing it.
The release matrix provides Linux amd64/arm64, Windows amd64/arm64, macOS
amd64/arm64, FreeBSD amd64/arm64, and NetBSD amd64 binaries. Artifact names use
`pkmgr-{platform}-{architecture}` with `darwin` for macOS and `freebsd` for
FreeBSD, and `netbsd` for NetBSD; Windows artifacts use the `.exe` extension.

The repository also includes release installers in `packaging/installers/`.
Run `install.sh --user` from a checkout on Linux, macOS, FreeBSD amd64/arm64,
or NetBSD amd64, or run `windows.ps1` in PowerShell on Windows. User scope is
the default; pass `--global` only when a system-wide installation is intended and the process
already has permission to write to the system install directory. The installers
verify the downloaded binary against the release SHA-256 manifest.

Place the binary in a directory on your `PATH`. A user installation can live in
`~/.local/bin` on Unix-like systems or the user's local application directory
on Windows. System-wide package and repository operations may require the
operating system's normal administrative privileges.

## Usage

```sh
pkmgr search vim
pkmgr info git
pkmgr list installed
pkmgr install git curl
pkmgr remove old-package
pkmgr update all
pkmgr doctor
pkmgr doctor --fix
```

Language and release-binary management use the same command interface:

```sh
pkmgr python install 3.12
pkmgr python use 3.12
pkmgr python list
pkmgr tools list
pkmgr tools search kubernetes
pkmgr tools install ripgrep
pkmgr tools update
pkmgr tools remove ripgrep
pkmgr binary install jesseduffield/lazydocker
pkmgr binary search lazydocker --source all
pkmgr binary search lazydocker --source gitea=https://git.example.org
pkmgr binary update
pkmgr iso list
pkmgr iso install ubuntu 24.04
pkmgr iso verify
pkmgr usb list
pkmgr usb interactive
```

Use `pkmgr --help` and a command's `--help` option to see the flags and actions
available in the installed version. Global options include `--dry-run`,
`--explain`, `--yes`, `--user`, `--global`, `--quiet`, `--verbose`,
`--format table|json|plain`, and `--ui gui|tui|cli`.
The full command and flag reference is also available in the
[pkmgr(1) manual](src/data/man/1/pkmgr.1).

## TUI and CLI behavior

### TUI

Interactive terminal prompts support guided actions such as selecting USB
media. They run in the current terminal and do not start a separate service.
The About menu includes a scrollable Licenses / Credits view that wraps full
license text to the terminal width.
Automatic selection uses TUI when both standard streams are terminals and the
environment is not plain or automated. Select a mode with `--ui`, the
`defaults.ui_mode` config setting, or the `PKMGR_UI_MODE` environment setting,
in that precedence order. `gui` is reserved but unavailable because IDEA.md
excludes GUI.

### CLI

Every operation is available through command-line arguments for shell use and
scripting. Use `--dry-run` to request a preview where the selected command
supports it. `--explain` displays the native command pkmgr plans to use.
Interactive table output uses shared spinners and progress bars for long-running
work; plain and piped output receive concise progress messages, while JSON
progress stays in the JSON event stream. A non-empty `NO_COLOR` disables ANSI
colors and emoji output.

Generate completion scripts from the CLI definition, or print the command to
load them for the current shell:

```sh
eval "$(pkmgr --shell init)"
completion_dir="$HOME/.local/share/bash-completion/completions"
mkdir -p "$completion_dir"
pkmgr --shell completions bash > "$completion_dir/pkmgr"
```

Bash, Zsh, Fish, and PowerShell completions are supported. For `sh`, `dash`, and
`ksh`, `--shell init` prints a harmless comment and completion generation
returns a usage error.

## Configuration

On first run, pkmgr creates a TOML configuration file in the per-user
configuration directory. Configuration, data, logs, and cache are kept in
separate per-user locations under the stable `pkmgr/pkmgr` application
identity. Native system package state remains managed by the operating system's
package manager. In container images, configuration and data use `/config/pkmgr`
and `/data/pkmgr`.

The default configuration controls installation preference, language version
defaults, UI mode, output style, log level and rotation, network retries,
signature and checksum verification, repository entries, and command aliases.
Logs are written to `app.log` and `error.log` in the platform log directory;
the defaults rotate weekly or at 50 MB and retain no rotated files. Use
`pkmgr config list`, `get`, `set`, `remove`, and `reset` to inspect or manage
saved settings. `pkmgr config theme` opens a selector for dark, light, or
automatic mode and saves the choice for future runs. Theme defaults to dark;
automatic mode follows the freedesktop portal preference on Linux and BSD, the
personalization setting on Windows, and the interface style on macOS.

Configuration is not migrated between releases. When a setting is renamed or
its format changes, reconfigure it with the current setting name; unknown
configuration keys are removed when the file loads, with a `.bak` copy kept
beside the file.

This release resets pkmgr state once when the saved specification version is older
than the reset cutoff. It deletes the contents of pkmgr's configuration, data,
cache, and log directories, including saved settings, managed metadata, caches,
backup data within those directories, and non-audit logs. It keeps any `ssl/`,
`tor/`, and `i2p/` directories, the audit log when present, and the updater's
previous binary copy beside the installed executable. The reset makes no
backup, and there is no backup to restore. Native package-manager state and
files in the configured install directory are not part of this reset. A custom
data or cache path outside pkmgr's app-owned path is left untouched and named
in one warning. If an updater backup of the previous binary is present beside
the installed executable, it is kept and a warning names both versions.

Profiles can be imported from local JSON or TOML files and applied with
`pkmgr profile apply`. pkmgr does not execute shell commands stored in a
profile; applying one with commands or exporting it as a shell script fails
before changes are made or a script is written. JSON and TOML exports preserve
profile data without executing it. Review profile contents before applying
package selections.

### Languages

pkmgr translates its command-line and interactive text into Arabic (`ar`),
Belarusian (`be`), Bengali (`bn`), Chinese (`zh`), English (`en`), French
(`fr`), German (`de`), Italian (`it`), Japanese (`ja`), Korean (`ko`), Persian
(`fa`), Polish (`pl`), Portuguese (`pt`), Russian (`ru`), Spanish (`es`),
Thai (`th`), and Ukrainian (`uk`). `LANG`, `LC_ALL`, and `LC_MESSAGES` select
the message language; `LC_NUMERIC` selects number formatting, and `LC_TIME`
selects date and time formatting.

Environment variables that affect runtime behavior:

- `PKMGR_CONFIG__<SECTION>__<KEY>`: override an existing TOML setting by its
  section and key, written in uppercase (for example,
  `PKMGR_CONFIG__NETWORK__TIMEOUT=60`). Boolean values are case-insensitive
  and accept the truthy/falsey words defined in [AI.md](AI.md#boolean-handling);
  empty values use the default and unrecognized values are warned about and
  ignored. Arrays accept comma-separated values.
  CLI flags take precedence over these overrides, which take precedence over
  the config file and built-in defaults.
- `PKMGR_UI_MODE`: select `auto`, `gui`, `tui`, or `cli`; `--ui` takes
  precedence, followed by `defaults.ui_mode` and then this variable.
- `NO_COLOR`: any non-empty value disables ANSI color and emoji output.
- `TERM=dumb` and truthy `CI` values: prevent automatic selection of
  color-dependent interactive terminal behavior.
- `GITHUB_ACTIONS`, `GITLAB_CI`, `CIRCLECI`, `BUILDKITE`, `TF_BUILD`,
  `APPVEYOR`, `TRAVIS`, `JENKINS_URL`, and `TEAMCITY_VERSION`: identify
  automated runs and keep automatic UI selection non-interactive.
- `SSH_CONNECTION`, `SSH_CLIENT`, `SSH_TTY`, `MOSH_IP`, and `MOSH_KEY`: mark
  remote sessions so automatic mode does not select a local GUI.
- `SHELL`: used to detect the shell for `pkmgr --shell init` and
  `pkmgr --shell completions` when no shell is specified.
- `PSModulePath`, `ComSpec`, `BASH_VERSION`, `ZSH_VERSION`, `FISH_VERSION`,
  and `NU_VERSION`: fallback shell detection markers used by shell integration.
- `EDITOR`: selects the editor used by `pkmgr profile edit`; defaults to
  `nano` when unset.
- `HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, and `XDG_CACHE_HOME`: select
  per-user configuration, data, and cache directories.
- `TMPDIR`: selects the root for temporary operation data.
- `PATH`: locates native package tools and commands used by shell integration.
- `USER` or `USERNAME`: fallback username lookup for shell detection;
  `ProgramFiles`: Windows system-scope binary installation directory.
- `LANG`, `LC_ALL`, and `LC_MESSAGES`: select the message language.
- `LC_NUMERIC`: selects locale-aware number grouping; `LC_TIME` selects date
  and time formatting. `TZ` selects the local time zone when valid; otherwise
  pkmgr uses the operating system's time zone.
- `COLORTERM=truecolor` or `COLORTERM=24bit`: enables true-color TUI output
  when ANSI color is otherwise allowed.
- `VIRTUAL_ENV`: when set, Python package installs use the active environment;
  otherwise pkmgr requests a user-level pip install.
- `PKMGR_TORRENT_CLIENT`: optional path to an aria2c-compatible torrent client
  for ISO downloads when direct download fails and torrent metadata is
  available.
- `XDG_STATE_HOME`: when it is an absolute path, sets the root for application
  logs on Linux and BSD; otherwise the standard per-user state directory is
  used.
- `PKMGR_EXPORT_REPORT`: a truthy value makes `pkmgr doctor` export a Markdown
  report to the current directory. Empty or falsey values disable export;
  unrecognized values are warned about and ignored.
- `HTTP_PROXY` and `HTTPS_PROXY`: detected by `pkmgr doctor` when checking
  network configuration.

Logging can be adjusted in `config.toml`:

```toml
[logging]
level = "warn"
rotate = "weekly,50MB"
retention = "0"
compress = true

[logging.app_log]
file = "app.log"

[logging.error_log]
file = "error.log"
```

Use `pkmgr --licenses` to view the bundled project and dependency license
notices.

## Development

The Rust toolchain and pkmgr binaries run only inside the maintained Docker
toolchain image. Do not run Cargo or a project binary directly on the host.

```sh
make build
```

Build outputs and Cargo caches are kept outside the checkout in the stable
project temporary directory. See `make help` for available local targets.

## Testing

Run the project test and quality gates through the Docker-based Makefile target:

```sh
make test
```

The test target runs the Rust tests, formatting and lint checks, security and
license checks, and applicable binary smoke checks inside the toolchain
container. This is the required local verification command before committing.

The project currently has no GUI test surface, so it does not forward X11 or
Wayland sockets during tests. If a GUI is added, tests must cover both display
protocols.

## License

pkmgr source code is available under the MIT License. Built binaries and
packages are distributed under GPL-3.0-or-later. The canonical license texts
and third-party notices are in [LICENSE.md](LICENSE.md).

### Original content

The project's application text and documentation are original project content
and are distributed under the applicable source and binary licenses above.
