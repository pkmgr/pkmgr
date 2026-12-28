# Remaining AI.md Work

- [ ] Complete BSD release support for `x86_64-unknown-freebsd`,
  `aarch64-unknown-freebsd`, and `x86_64-unknown-netbsd`, the BSD standard
  libraries published for pinned Rust 1.100.1. The Makefile now prepares
  checksummed FreeBSD 14.5 and NetBSD 10.2 sysroots and successfully builds
  FreeBSD amd64; FreeBSD arm64 and NetBSD target builds still need completion
  and linkage verification. Update all five release providers, installers,
  README, and regression coverage, then remove this item after the provider
  workflows pass.
