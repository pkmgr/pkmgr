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

`make docker` builds the local platform and loads the versioned and `latest`
tags into the local Docker image store. It does not push or export an archive.
CI builds and publishes multi-platform images.

The GitHub, Gitea, and Forgejo Docker workflows publish to each server's
container registry. GitHub uses `GITHUB_TOKEN`; Gitea and Forgejo require a
package-scoped `PKG_REGISTRY_TOKEN`. GitLab uses its built-in registry
credentials. Jenkins uses `REGISTRY` as its registry host, `PROJECT_ORG` as
the registry username, and the Secret text credential named by
`GIT_CREDENTIALS_ID` as its token. The Jenkinsfile defaults these values to
`ghcr.io`, `pkmgr`, and `github-token` for this GitHub repository.

Main branch pushes publish the short commit tag. Stable version tags also
publish the version, `latest`, and UTC `YYMM` tags; beta tags also publish
`beta`. If `docker/Dockerfile.dev` exists, main publishes `devel`. Set
`DOCKER_USERNAME` and `DOCKER_TOKEN` to copy the same tags to another
registry. `DOCKER_REGISTRY` defaults to `docker.io`, and `DOCKER_ORG` defaults
to `DOCKER_USERNAME`. On Jenkins, configure the optional Secret text
credential with ID `DOCKER_TOKEN` when `DOCKER_USERNAME` is set.

The runtime image is a command-line tool and exposes no network service or
ports. `docker compose run --rm pkmgr --version` runs a command in the image.
The application has no GUI; it does not use X11 or Wayland sockets. If a GUI is
added, the test and development setup must support both display protocols.
