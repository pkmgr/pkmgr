# Docker

Docker is the supported environment for building, testing, and running pkmgr
as a container. The Rust toolchain image is `casjaysdev/rust:latest`; no Rust
toolchain or project binary runs on the host.

From the repository root:

```sh
make build
make test
make docker
```

The development compose file opens the maintained Rust toolchain image with the
repository mounted at `/app`. Set `PROJECT_TMP_DIR` to the stable project temp
root before using `docker-compose.dev.yml` or `docker-compose.test.yml`.

`make docker` builds Linux amd64 and arm64 and writes a multi-platform OCI
archive to `${PROJECT_TMP_DIR:-${TMPDIR:-$HOME/.local/tmp}/pkmgr/pkmgr}/rust/release/pkmgr-${VERSION}.oci.tar`.
It does not push the archive or load it into the local Docker daemon.

The runtime image is a command-line tool and exposes no network service or
ports. `docker compose run --rm pkmgr --version` runs a command in the image.
The application has no GUI; it does not use X11 or Wayland sockets. If a GUI is
added, the test and development setup must support both display protocols.
