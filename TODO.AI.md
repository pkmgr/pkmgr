# Remaining AI.md Work

- [ ] Expand the release matrix from FreeBSD amd64 to the in-scope BSD targets
  (`x86_64` and `aarch64` FreeBSD, NetBSD, and OpenBSD) required by AI.md
  Parts 0, 2, 5, and 10 and IDEA.md's BSD platform scope. In the pinned
  1.100.1 toolchain, `rustup target list` offers FreeBSD x86_64/aarch64 and
  NetBSD x86_64, but not NetBSD aarch64 or either OpenBSD target; a target-add
  probe failed on `aarch64-unknown-netbsd`. The host exposes `/dev/kvm` but has
  no QEMU system binary, and the project has no BSD guest provisioning in CI.
  Establish the AI-required Docker cross-link or QEMU/KVM guest path, then
  update the Makefile, toolchain targets, artifact naming, all five release
  providers, installers, README, and regression coverage. Remove this item
  only after builds, linkage checks, and provider workflows pass.
