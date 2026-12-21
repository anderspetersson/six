---
name: merge
description: >-
  Merge (land) the current changes of the `six` project onto the `master` branch
  by committing and pushing directly to `origin/master`, after local Rust
  verification. Invoke only when the user has explicitly requested merging,
  such as through the Merge Change action or a direct request like "merge
  this" or "land it". Do not invoke for review, preparation, passing checks,
  or skill installation.
disable-model-invocation: true
metadata:
  delta-action: land
---

# Merge six into master

This repository (`anderspetersson/six`, a Rust/Bevy project) has no CI,
no branch protection, and a direct-commit history, so merges land by
pushing to `master` directly. The default branch is `master`; verify with
`gh repo view --json defaultBranchRef` if anything looks different.

When invoked, the merge request is the user's approval: proceed through
the workflow without asking again whether to merge. Stop only for genuine
blockers (failed checks, ambiguous conflicts, unrelated work).

## 1. Preflight

1. `git --no-optional-locks status` — inspect the working tree.
   - Stage and commit only the changes belonging to the requested merge.
   - If there are unrelated modifications, list them and ask the user
     before touching them.
2. Commit pending work with a clear message describing what changed
   (the user's git identity is already configured). Never rewrite
   published history.

## 2. Sync with remote

```
git pull --rebase origin master
```

- On conflicts: resolve automatically when the intended result is clear.
  When the intent is ambiguous, pause and report the conflict to the
  user and wait for their decision. Never silently discard either side's
  work. Continue the rebase after resolving (`git rebase --continue`),
  non-interactively.

## 3. Local verification (required before pushing)

The project is a Cargo package (see `Cargo.toml`); toolchain is Rust
1.99.1 with `clippy` and `rustfmt` components installed via rustup.
Run all three, in order:

```
cargo fmt                  # defined by Cargo.toml package + rustfmt component
cargo clippy -- -D warnings # defined by Cargo.toml package + clippy component
cargo test                  # defined by Cargo.toml package; no tests exists yet, that is OK
```

- `cargo fmt` should run cleanly. If it reports issues, fix them and
  re-run until `cargo fmt` exits with no output.
- Any failure: do NOT push. Fix only trivial issues within the merged
  changes (re-running the failed check afterward); pause and report on
  anything unclear or outside the merged changes. State plainly that the
  changes have not merged.

## 4. Push and confirm

```
git push origin master
```

- Never force-push. If the push is rejected, re-run step 2 and retry
  once; if it fails again, stop and report.
- Confirm success: `git fetch origin` then `git status` must show the
  local branch up to date with `origin/master`, and `git log origin/master -1`
  must show the merged commit.

## Reporting

Report the landed commit (or the blocker) and the verification results.
If any step failed, state clearly that the changes have not merged.
