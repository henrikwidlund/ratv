# Release

This page is for maintainers.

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

## Setup for the first release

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

## Steps for each release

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
