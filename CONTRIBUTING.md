# Contributing to `ratv`

You can contribute with issues and PRs. File an issue for a problem you find. Code contributions
are welcome.

Please follow the [Code of Conduct](CODE_OF_CONDUCT.md).

Contents:

- [Where to find what](#where-to-find-what): which doc holds what
- [What is merged](#what-is-merged): which changes the maintainers take
- [DOs and DON'Ts](#dos-and-donts): the short rules
- [Breaking Changes](#breaking-changes): what a breaking change needs
- [Suggested Workflow](#suggested-workflow): the steps from issue to merge
- [Tests](#tests): the rules for waits and fake devices in tests
- [Fuzzing](#fuzzing): what a change to a parser needs
- [Setup](#setup): the comment format tool, the commit hook and the code generator
- [Checks before a pull request](#checks-before-a-pull-request): the commands that CI runs
- [Testing with real devices](#testing-with-real-devices): when and how to test with an Apple TV
- [Updating dependencies](#updating-dependencies): how to update the lock files
- [Commit Messages](#commit-messages): the form of a commit message
- [PR - CI Process](#pr---ci-process): what CI does for a pull request
- [PR Feedback](#pr-feedback): how reviews work
- [Release](#release): the release steps, for maintainers
  - [Setup for the first release](#setup-for-the-first-release)
  - [Steps for each release](#steps-for-each-release)
- [Copyright notice](#copyright-notice): where this file comes from

## Where to find what

- [README](crates/ratv/README.md): how to use the library.
- [AGENTS.md](AGENTS.md): the rules for a change, for coding agents and for people.
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how the crates, tasks and connections work.
- [docs/device-notes.md](docs/device-notes.md): what was tested on real devices, and how tvOS and
  apps behave.
- [docs/protocol-notes.md](docs/protocol-notes.md): details of the messages that ratv sends.
- [docs/mrp-virtual-touch.md](docs/mrp-virtual-touch.md): MRP touch, which ratv does not have,
  with the code to test it again.
- [docs/workflow.md](docs/workflow.md): how a change is planned as an OpenSpec change, and when
  to write an ADR.
- [docs/adr/README.md](docs/adr/README.md): the decisions (ADRs) and their reasons.
- [openspec/README.md](openspec/README.md): the specs of the library and the open changes.
- [CHANGELOG.md](CHANGELOG.md): the changes of each release.

## What is merged

Maintainers merge changes that improve the project.

Maintainers do not merge changes that only change style or make the code harder to read. A change
can be reverted if it breaks something.

Contributions must also follow the other rules in this document.

## DOs and DON'Ts

Please do:

- Follow the style of the file you change, even if it differs from the general guidelines.
- Run `tools/fmt-comments.sh` and `cargo clippy` before you push. [Setup](#setup) has the
  toolchain that the script needs, and the hook that runs it before each commit.
- Use `tcp::connect`, `tcp::write_all` and `tcp::close_gracefully` (`crates/ratv/src/tcp.rs`) for
  TCP connections. `clippy.toml` blocks the direct connect, write, flush and shutdown calls.
- Keep discussions focused. For a new topic, open a new issue.
- Add a `CHANGELOG.md` entry for each change that users notice, in the same commit.
- Update the docs in the same commit when a change makes them wrong or adds something that
  belongs in them: rustdoc, `crates/ratv/README.md`, the READMEs of the other crates,
  `docs/ARCHITECTURE.md`, `docs/device-notes.md`, `docs/protocol-notes.md`,
  `docs/mrp-virtual-touch.md` and each other doc that the change makes wrong (for example
  `CONTRIBUTING.md` when a check changes). ADRs and `openspec/specs/` have their own rules
  ([docs/workflow.md](docs/workflow.md)).
  [ADR 0051](docs/adr/0051-the-readme-is-for-users-device-and-protocol-notes-have-their-own-files.md)
  says what the README, the notes files and `docs/ARCHITECTURE.md` hold.

Please do not:

- Don't make PRs for style changes only.
- Don't send big PRs without warning. Open an issue first, so we can agree on a direction before
  you spend a lot of time.
- Don't commit code that you copied from another project or from another person. If you find
  code that fits this project, open an issue and discuss it first. Code that you wrote with an
  AI tool is allowed ([Suggested Workflow](#suggested-workflow), step 8).
- Don't change license files or headers. If you see a problem with them, open an issue.
- Don't add new features without an issue and a discussion first.

## Breaking Changes

Breaking changes are allowed until the first stable release, but they need approval: open an issue
and wait for a yes before you send the PR.

Describe breaking changes in the PR and explain why they are needed. Mark the OpenSpec proposal and
the `CHANGELOG.md` entry of the change with **BREAKING**.

## Suggested Workflow

1. Create an issue for your work.
    - You can skip this for small changes.
    - Use an existing issue on the topic if there is one.
    - Get agreement that the change is a good one.
    - Say if you plan to implement it. You can ask to be assigned to the issue.
2. Create a fork of the repository on GitHub, if you do not have one.
3. In your fork, create a branch from `main` (`git checkout -b mybranch`).
    - Use a name that shows the purpose, for example `githubhandle/bug-description` or
      `githubhandle/feat-issue_id`.
4. Make your changes on the branch.
    - Specs and ADRs: plan a change that is not trivial as an OpenSpec change first. See
      [docs/workflow.md](docs/workflow.md).
    - Follow the "Always", "Ask First" and "Never" lists in [AGENTS.md](AGENTS.md). They hold
      for every contributor, except the rule to ask before a device test: you may test with your
      own Apple TV without asking. A coding agent follows the whole file.
5. Add tests for your change, if applicable.
    - [Tests](#tests) has the rules for tests.
    - [Fuzzing](#fuzzing) has the rules for a change to a parser.
6. Run the checks that CI runs.
    - [Checks before a pull request](#checks-before-a-pull-request) has the commands.
    - All checks must pass.
7. Commit your changes to the branch.
    - Follow [Commit Messages](#commit-messages).
8. Create a PR against the **main** branch.
    - Describe the issue or improvement, the type of change and linked issues.
    - If AI was used to write the change, say so in the PR. Whether a commit message says so is
      your choice.
    - Check that all CI checks pass.
9. Wait for feedback from the maintainers.
10. When the maintainers approve and all checks pass, the PR is merged.
    - You can delete your branch after the merge.

## Tests

Waits in tests of `crates/ratv`:

- A test that waits for something that must come uses `WAIT_LIMIT` as its limit:
  `timeout(WAIT_LIMIT, ..)`, or `Watched::wait` for a value of a fake device
  (`crates/ratv/tests/support/watched.rs`). Unit tests use `crate::WAIT_LIMIT`.
- Another limit in a `timeout(`, `timeout_at(` or `wait_within(` call needs a
  `// Own limit: <reason>` comment on the line of the call or in the comment lines right above it.
  An example is a short wait for something that must not come.
- A wait with no limit (`.recv()`, `.changed()`, `.wait_for(`, `.closed()`, `.closed_protocol()`,
  `.until(` with `.await`) needs a `// No limit: <reason>` comment in the same place.
- The test `crates/ratv/tests/wait_limit.rs` checks these rules. Its first comment has the full
  rules and the limits of the check.

Tasks of fake devices:

- A test spawns each task of a fake device whose handle it does not await with `spawn_fake`, so
  that a check that fails in the task fails the test. Each other task keeps its handle.
- The test `crates/ratv/tests/fake_spawn.rs` checks this. Its first comment has the limits of the
  check.

## Fuzzing

A change to a parser needs a fuzz target in `fuzz/fuzz_targets` that calls the changed code. A new
target needs a `[[bin]]` entry in `fuzz/Cargo.toml`, like the other targets.

To run a fuzz target, you need the nightly toolchain and `cargo-fuzz`:

```
cargo +nightly fuzz run opack -- -max_total_time=60 -max_len=16384
```

A new fuzz target, or a new check in a target, needs a proof that the weekly run reaches it
([ADR 0050](docs/adr/0050-the-reach-of-a-fuzz-check-is-proved-with-five-runs.md)). That run has
60 s and no stored inputs. The proof:

1. Put a temporary `panic!` at the new check and build the target:
    ```
    cargo +nightly fuzz build <target>
    ```
2. Run the target 5 times. Each run gets a new, empty folder for the inputs and no `-seed=`
   option:
    ```
    cargo +nightly fuzz run <target> <new empty folder> -- -max_total_time=60 -max_len=16384
    ```
3. Check the runs. Each run must fail with that panic. At least 4 of the 5 runs must fail in their
   first 10 s.
4. If the runs do not pass this check, change the target and make 5 new runs.
5. Remove the panic before the commit.

## Setup

- Comments wrap at 100 columns. Stable rustfmt cannot do this, so `tools/fmt-comments.sh` formats
  the code and wraps the comments with nightly rustfmt of a fixed date. CI checks it. Install the
  toolchain with:
    ```
    rustup toolchain install "$(tools/fmt-comments.sh --toolchain)" --profile minimal --component rustfmt
    ```
- A hook in `.githooks` runs the check before each commit. Turn it on with
  `git config core.hooksPath .githooks`.
- After a change of a `.proto` file, run `cargo run -p proto-gen` in the repository root. It
  creates `generated.rs` and `payloads.rs` in `crates/ratv-mrp/src` from the `.proto` files.
- The fuzz targets are in [`fuzz`](fuzz). [Fuzzing](#fuzzing) has the commands.

## Checks before a pull request

Run the checks that CI runs. All checks must pass.

What you need first:

- The toolchain for `tools/fmt-comments.sh`, see [Setup](#setup).
- `cargo deny` and `cargo audit` need `cargo-deny` and `cargo-audit`. CI runs the four
  `cargo deny` and `cargo audit` commands of the list below in the workflow
  `.github/workflows/audit.yml`, not on every pull request: on a pull request or a push to `main`
  that changes a `Cargo.toml`, a `Cargo.lock`, `deny.toml` or that workflow, and one time each day.

The checks:

```
export RUSTFLAGS="-D warnings"
cargo fmt --all --check
tools/fmt-comments.sh --check
cargo clippy --locked --workspace --all-targets --all-features
cargo test --locked --workspace --all-features --no-fail-fast
cargo test --locked -p ratv
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps --all-features
cargo deny --locked check
cargo deny --manifest-path fuzz/Cargo.toml --locked check
cargo audit
cargo audit --file fuzz/Cargo.lock
cargo run --locked -p proto-gen && git diff --exit-code crates/ratv-mrp/src/generated.rs crates/ratv-mrp/src/payloads.rs
cargo fmt --manifest-path fuzz/Cargo.toml --check
cargo clippy --locked --manifest-path fuzz/Cargo.toml --all-targets
for f in "" companion mrp discovery companion,mrp companion,discovery mrp,discovery mrp,opus companion,mrp,discovery; do
  cargo clippy --locked -p ratv --no-default-features --features "$f" --all-targets
  cargo check --locked -p ratv --no-default-features --features "$f"
  cargo test --locked -p ratv --no-default-features --features "$f" --doc
  RUSTDOCFLAGS="-D warnings" cargo doc --locked -p ratv --no-deps --no-default-features --features "$f"
done
```

CI also runs the checks below. Run them in the same shell as the checks above, so that `RUSTFLAGS`
is set. Two of the commands start with `RUSTFLAGS=`. They clear the variable on purpose: the
release and docs.rs build without `-D warnings`. The last four commands need an extra toolchain,
target or tool:

```
# The same flags as the release: no `-D warnings`.
RUSTFLAGS= cargo publish --workspace --dry-run --locked
# The version is `rust-version` in `Cargo.toml`.
cargo +1.100 check --locked --workspace --all-targets --all-features
cargo build --locked -p ratv --profile embedded --target aarch64-unknown-linux-gnu
cargo llvm-cov --locked --workspace --all-features --summary-only --ignore-filename-regex '(generated\.rs|tools/)' --fail-under-lines 90
# The docs as docs.rs builds them.
RUSTFLAGS= RUSTDOCFLAGS="--cfg docsrs" cargo +nightly doc --locked --workspace --no-deps --all-features
```

CI also checks the OpenSpec changes and specs and that every command names the same OpenSpec
version. This needs Node 22.20 or newer and Python 3:

```
OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate --changes --strict --no-interactive
OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate --specs --strict --no-interactive
OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 schema validate spec-driven-with-adr
python3 tools/openspec-version.py
```

## Testing with real devices

If your change affects how the library talks to the device, test it with a real Apple TV. You
choose how to run the test. What matters is that it runs and that you check the results. In your
PR, say which Apple TV model and tvOS version you tested with. A fix for a quirk known only from a
public report (for example an issue of another project) follows
[ADR 0039](docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md)
instead.

A device test script sends each action itself when a command can do it, and logs each command with
its time. A person acts only where no command can do it, and only on a cue from the script, because
a person cannot time an action to the second.

Before a manual test run or a device test run, tell the person who runs it what to watch for and
when. A longer manual run uses a guided script: the script shows one step at a time and waits for
the person before it goes on.

A test result that users need goes into [docs/device-notes.md](docs/device-notes.md)
([ADR 0051](docs/adr/0051-the-readme-is-for-users-device-and-protocol-notes-have-their-own-files.md)).

## Updating dependencies

The fuzz crate in `fuzz/` is its own workspace with its own `fuzz/Cargo.lock`. `cargo update` in
the root does not update it. To update both lock files, run:

```
scripts/update-locks.sh
```

Each lock file gets only the crates it has, for example `scripts/update-locks.sh -p serde_json` or
`scripts/update-locks.sh serde_json`. A lock file that has none of them is not updated. Without
crates, the script updates all crates in both files. Each crate must be in at least one lock file,
else the script fails. The script accepts only a few `cargo update` options; the comment at the top
of the script lists them.

## Commit Messages

Format commit messages like this (based on
[A Note About Git Commit Messages](https://tbaggery.com/2008/04/19/a-note-about-git-commit-messages.html)):

```
Summarize change in 50 characters or less

Add more detail after the first line. Leave one blank line below the
summary and wrap all lines at 72 characters or less.

If the change fixes an issue, leave another blank line after the last
paragraph and write the issue in the format below.

Fix #42
```

Keep commits focused. Do not mix unrelated changes in one commit. Do not split one change into many
small commits.

## PR - CI Process

CI runs the build, tests and checks for each PR. They must pass.

If CI fails, fix your changes or ask for help.

Each job has a time limit, so a step that hangs fails the job:

- The CI workflow: 45 minutes for the `coverage` job, 10 minutes for the `openspec` job, 30 minutes
  for the other jobs.
- The workflows `release.yml`, `audit.yml` and `sonarqube.yml` in `.github/workflows`: 30 minutes
  for each job.
- The workflow `openspec-version.yml`: 10 minutes.
- The workflow `.github/workflows/fuzz.yml`: 60 minutes. It runs each fuzz target for 60 s one time
  each week.

## PR Feedback

Maintainers and community members review PRs. Community feedback is valued. At least one maintainer
reviews every PR before merge. [AGENTS.md](AGENTS.md#reviews) has the list of points that each
review of Rust code checks.

Be clear and explicit in your feedback. Be patient with people who do not understand your approach
at first.

## Release

This part is for maintainers.

The workflow `.github/workflows/release.yml` runs when a tag like `v1.2.3` is pushed. What it does:

- It checks that the tag commit is on `main` and that the CI workflow passed for it on `main`.
- It checks the crate versions and `CHANGELOG.md`.
- It builds the crates with `cargo publish --dry-run`.
- Then it publishes the crates to crates.io without a build (`--no-verify`), so that no build code
  runs while the token is set. It skips crates that are already on crates.io.
- After the publish, it also creates a GitHub release with the text of the `CHANGELOG.md` section.
- In its own job, it downloads the `.crate` file of each crate of the version from crates.io,
  checks its checksum, and attests its build provenance. The release does not wait for the
  attestation.

CI runs `cargo publish --dry-run` on each pull request and each push to `main`.

### Setup for the first release

Do this one time, before the first release. It uses the
[steps for each release](#steps-for-each-release).

1. On GitHub, create the environment `release` with a deployment tag rule `v*`.
2. Do release steps 1 to 5. In the same change, update the "Install" section of
   `crates/ratv/README.md`: remove the line "The crates are not on crates.io yet. Use the
   repository:", and replace the git dependency with the crates.io version, for example
   `ratv = "0.1"`. The README is part of the published crate. `README.md` in the repository root is
   a symlink to it.
3. From a clean checkout of that commit on `main`, publish the first version of each crate by hand
   with a crates.io API token. Trusted publishing works only for crates that are already on
   crates.io. Do not store the token with `cargo login`, so that no build code runs while the token
   is set. Run:
    ```
    cargo publish --workspace --dry-run --locked
    read -rs TOKEN
    CARGO_REGISTRY_TOKEN="$TOKEN" cargo publish --workspace --locked --no-verify
    unset TOKEN
    ```
   crates.io limits how many new crates one account can publish in a short time. If the publish
   fails with a rate limit error, wait, then run the same command again with `--exclude <crate>`
   for each crate that is already published.
4. On crates.io, add a trusted publisher to each of the 7 crates (`ratv`, `ratv-airplay`,
   `ratv-codec`, `ratv-companion`, `ratv-discovery`, `ratv-hap`, `ratv-mrp`): owner
   `henrikwidlund`, repository `ratv`, workflow `release.yml`, environment `release`.
5. Do release step 6. All crates are already on crates.io, so the workflow publishes nothing,
   attests the crates and creates the GitHub release.

### Steps for each release

1. In `CHANGELOG.md`, rename `## [Unreleased]` to `## [X.Y.Z] - YYYY-MM-DD`, add a new empty
   `## [Unreleased]` heading above it, and update the link references at the end of the file.
2. In the root `Cargo.toml`, set `version` in `[workspace.package]` and the `version` of each path
   dependency in `[workspace.dependencies]` to `X.Y.Z`. Run `cargo update --workspace` and
   `cargo update --workspace --manifest-path fuzz/Cargo.toml`, and commit the changed `Cargo.lock`
   and `fuzz/Cargo.lock` too. The two commands change only the versions of the workspace crates in
   the lock files. CI uses `--locked`.
3. Check that each line that names the minimum Rust version has the `rust-version` of the root
   `Cargo.toml`. CI reads the version from `Cargo.toml`, so it does not find a wrong line in these
   files. The first command prints `rust-version`, the second prints the lines to compare:
    ```
    grep -m1 '^rust-version' Cargo.toml
    rg -n 'Rust version: [0-9]|cargo \+1\.|\(1\.[0-9]+\)' CONTRIBUTING.md openspec/config.yaml crates/*/README.md
    ```
4. Build the docs as docs.rs does. CI runs this check on each pull request, but docs.rs uses the
   nightly toolchain of the day it builds, so run it again. It needs the nightly toolchain:
    ```
    RUSTFLAGS= RUSTDOCFLAGS="--cfg docsrs" cargo +nightly doc --locked --workspace --no-deps --all-features
    ```
5. Merge these changes to `main` and wait until CI passes.
6. Tag the merged commit on `main` and push the tag. CI must have passed for this commit, so tag
   the last commit of the push or merge: `git tag vX.Y.Z <commit>` and `git push origin vX.Y.Z`.
   Push one tag at a time. GitHub cancels a waiting release run when a newer one starts to wait. If
   a tag run shows as canceled, run it again.

A pre-release uses a tag like `vX.Y.Z-beta.N`. The crate version must be `X.Y.Z-beta.N` and
`CHANGELOG.md` needs a `## [X.Y.Z-beta.N]` heading. The GitHub release is then marked as a
pre-release.

## Copyright notice

This template is based on https://github.com/dotnet/runtime/blob/main/CONTRIBUTING.md
