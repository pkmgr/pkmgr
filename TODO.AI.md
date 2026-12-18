# AI Implementation Backlog

- Verify tag-based `v1.0.0` release publishing, including all release artifacts, the SBOM, aggregate checksum manifests, attestations, and provenance. `v1.0.0` comes from `Cargo.toml`; no tag or GitHub release exists yet. Workflow-dispatch run `49839842198` built all six targets and verified both Darwin binaries with `lipo` and `otool`, but skipped publishing because it ran from `main`.
- Keep the unresolved AI.md cross-reference and exit-code contradictions recorded until the source spec resolves them; do not edit AI.md.
