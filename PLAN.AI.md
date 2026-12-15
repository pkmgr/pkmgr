# AI Implementation Plan

## Objective

Bring the repository into alignment with AI.md while preserving the product
scope recorded in IDEA.md.

## Dependency order

1. Reconcile Rust toolchain metadata and dependencies so every later build uses
   the specified edition, MSRV, pure-Rust dependency policy, and license rules.
2. Align application behavior with the declared CLI/TUI surfaces, runtime mode,
   paths, output, privilege boundaries, and security requirements.
3. Establish the required Docker toolchain workflow, build metadata, local
   targets, release artifacts, and runtime/development container assets.
4. Align project governance, license attribution, user documentation, and
   GitHub/Gitea/Forgejo/GitLab/Jenkins automation with the completed product.
5. Run the required containerized quality, security, license, documentation,
   and workflow checks; fix all failures before completion.

## Completion rule

Remove this plan and all completed TODO.AI.md items in the final change. Keep
any genuinely unfinished work recorded in TODO.AI.md and report its blocker.
