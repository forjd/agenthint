# Releases

This repository uses release-please and Conventional Commits.

## Flow

1. Merge Conventional Commits to `main`.
2. The release workflow opens or updates a release PR.
3. Merge the release PR.
4. The release workflow creates GitHub releases and publishes npm, PyPI, and crates.io when a new package version is present.

## Retries and package tests

Before publication, `python scripts/release_check.py` queries each registry for the exact version in its package manifest. It skips a version that already exists, even if the registry lists a newer release. Only HTTP 404 permits publication. Other lookup errors stop the job before the first upload.

The release job serializes retries for the same commit. A later retry can replace a queued retry. Different commits can run concurrently. If a registry still reports a recently uploaded version as absent, wait for its metadata to update before a retry.

Release automation supports stable `X.Y.Z` versions. Release-please copies the npm version into `pyproject.toml`. Prerelease versions can differ from the normalized PyPI version and fail the comparison.

CI creates a fresh Rust crate with `cargo package --locked`. It installs this archive, the npm tarball and the Python wheel in a temporary directory. It compiles a TypeScript consumer without ambient Node types and runs each installed CLI. To repeat the checks on Linux with the project toolchains and the Python `build` module, run these commands from the repo root.

```sh
npm run python:build
mise exec -- bash scripts/test-packages.sh
```

## npm

The npm package name is `agenthint`.

Publishing uses npm trusted publishing from GitHub Actions, not a long-lived npm token. Before the first automated publish, configure the package trusted publisher on npm:

- package: `agenthint`
- GitHub organization: `forjd`
- GitHub repository: `agenthint`
- workflow filename: `release.yml`

## PyPI

The Python package name is `agenthint`.

Publishing uses PyPI trusted publishing from GitHub Actions, not a long-lived API token. Before the first automated publish, configure the pending trusted publisher on PyPI:

- project: `agenthint`
- owner: `forjd`
- repository: `agenthint`
- workflow filename: `release.yml`

The release workflow builds the Python package with `python -m build`, skips publishing if the version already exists on PyPI, and publishes with `pypa/gh-action-pypi-publish`.

## crates.io

The Rust crate name is `agenthint`.

CI runs `cargo publish -p agenthint --dry-run`. Release publishing uses crates.io trusted publishing through `rust-lang/crates-io-auth-action@v1`, so no long-lived crates.io token is required in GitHub secrets.

Trusted publisher settings:

- crate: `agenthint`
- provider: `GitHub Actions`
- repository: `forjd/agenthint`
- workflow filename: `release.yml`

The release workflow skips `cargo publish` if the crate version is already present on crates.io.

## Native Binaries

Native binary releases are produced from the Rust CLI when a GitHub Release is published. Each release also includes per-binary `.sha256` files and a combined `SHA256SUMS` file.

The target matrix is:

- Linux x64
- Linux arm64
- macOS arm64
- macOS x64
- Windows x64

The root `install.sh` script downloads the latest `agenthint-v*` binary and verifies it against `SHA256SUMS`. Missing checksums fail closed unless `AGENTHINT_ALLOW_MISSING_CHECKSUM=1` is set explicitly.
