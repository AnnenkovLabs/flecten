# Release Process

The canonical version lives in `package.json`. Git tags use a `v` prefix (`v0.1.1`), and each release has a matching `## 0.1.1` section in `CHANGELOG.md` whose body becomes the GitHub Release notes verbatim (without commit dumps, unreleased items, or notes from other versions).

Flecten is currently in Beta: releases publish to GitHub Releases marked **Pre-release** with full installers attached, staying off the `stable` auto-update channel.

## Local Verification

```bash
bun run verify
bun run package
bun run smoke:packaged
```

`verify` runs unit/integration tests, typechecking, the Rust checks (`check:rust`), lint, and both UI and sidecar builds. `package` builds the unpacked Electron app under `release/`. `smoke:packaged` boots the packaged binary with an isolated profile (scrubbing dev/agent env overrides), waits for an editable composer and live preload bridge, queries `status` from the renderer, and verifies both the rendered model and the embedded sidecar executable path.

Measure cold-window startup after packaging with `bun scripts/measure-desktop-startup.mjs release/linux-unpacked/flecten` (substitute your platform binary; prefix with `xvfb-run -a` on headless Linux). The benchmark runs five hidden launches with fresh profiles, waiting for backend `status`, rendered model label, editable composer, loaded fonts, and two animation frames; P95 must stay <= 8s (warm OS page cache). `scripts/measure-startup.mjs` separately benchmarks compiled sidecar time-to-first-`status`.

## Installers

`electron-builder.yml` targets `AppImage` on Linux, `DMG` and `ZIP` on macOS (hardened runtime + `build/entitlements.mac.plist`), and `NSIS` on Windows, using `build/icon.png`.

`bun run build:flamewake` builds the Rust desktop engine from `flamewake/Cargo.lock` and copies it to `dist/flecten-flamewake` (`.exe` on Windows). Linux needs PipeWire and Wayland development files, Vulkan, glslc, shaderc, SPIR-V headers, Clang and CMake. Speech recognition builds with Vulkan on Linux, Metal on macOS and CPU support on Windows. Desktop launch scripts, `bun run package` and the installer workflow use `--optional`. A missing Cargo or failed build removes any earlier binary, says so and allows packaging to continue without Flamewake, so an engine in `dist` always matches its source. For a local `bun run release`, build the engine first.

`bun run build:agent` builds the core from `crates/` into `dist/flecten-agent` and its JavaScript helper from `js/` into `dist/flecten-js`; both are required. It needs a stable Rust toolchain. A Windows build links the C runtime into the core, because Windows does not come with it.

A Linux release starts with glibc 2.28 (Debian 10, Ubuntu 20.04, RHEL 8) and newer. For that, `build:agent` compiles C and links with [zig](https://ziglang.org) through `scripts/zig-cc.sh` when zig is installed; the installer workflow installs it. Without zig the build links for the glibc of the machine. That is enough to work on Flecten, but `bun run release`, `bun run package:server` and every package made in CI stop when `flecten-agent` or `flecten-js` needs a newer glibc (`scripts/glibc.ts`).

Electron Builder includes the engine alongside `flecten-agent` and `flecten-js` when present. All use the same signing configuration. The Flamewake and Geologica licenses ship under `licenses/`.

## Server Archives

`bun run package:server` (`scripts/package-server.mjs`) builds `release/flecten-server-<version>-linux-<arch>.tar.gz` with `flecten-agent`, `flecten-js`, `ui/dist` and `install/server.sh`. The `server` job of `build-installers.yml` runs it for x64 and arm64 and uploads the archives as candidate artifacts. The x64 job also uploads `server.sh` as a release asset of its own, because the one-line install downloads it. Both archives and `server.sh` are plain files in `release/`, so `SHA256SUMS.txt` covers them and the release job publishes them with the rest, without building anything. See [Server](SERVER.md).

## Auto-Update

Packaged builds check `AnnenkovLabs/flecten` GitHub Releases by default. `update.github` (`owner`, `repo`) overrides the GitHub repository, while `update.feedUrl` or `FLECTEN_UPDATE_URL` points to a generic update server and takes precedence over GitHub. Dev runs without an explicit update source disable update checks completely and hide the status chip.

The GitHub updater fetches `GET /repos/{owner}/{repo}/releases/latest` directly on `stable` and queries small pages (`per_page=5`, falling back to `per_page=1` if a page exceeds the 2 MiB API response bound) of `GET /repos/{owner}/{repo}/releases` on `beta`, picking the newest published release by `published_at` while ignoring drafts and reusing `ETag` conditional requests. Valid releases must attach channel metadata (`latest*.yml` or `beta*.yml`), matching `*.signed.json` manifests, and installers (when a newer stable release is published, `beta` can fall back to signed `latest*.yml` metadata); missing signatures abort before downloading any installer bytes.

Generic `feedUrl` values (e.g., `https://updates.example.com/flecten/`) require `https://`, allowing `http://` only on loopback (`localhost`, `127.0.0.1`, `[::1]`) and rejecting embedded credentials.

Config section `update` controls `channel` (`beta` default, `stable` for GA), `github`, `feedUrl`, `autoCheck`, `autoDownload`, and `installOnQuit` (all auto flags enabled by default), hot-applied via `status`. Checks run 10s after launch and every 4 hours thereafter (with 15m-4h exponential backoff on failure), downloading in the background with progress in the titlebar chip and installing on explicit restart (`quitAndInstall(false, true)`) or clean exit (`0`) when `installOnQuit` is enabled. Before an explicit restart the app asks about unsaved files, then about chats, background commands and terminals that the install would cut off (`shell/update-consent.mjs`). Installing on exit asks nothing of its own. On Windows the installer ends the background service and starts its task again (`build/installer.nsh`). Automated test runs disable background polling.

Update feeds host `electron-builder` metadata alongside installers:

- Windows: `latest.yml` + NSIS `.exe`
- macOS: `latest-mac.yml` + `.zip` and `.dmg`
- Linux: `latest-linux.yml` + `.AppImage`

The AppImage is named without a version (`Flecten-linux-x86_64.AppImage`), so an update replaces the file in place. An installed 0.3.0 renames its file once, on its first update. It carries the static runtime and needs no `libfuse2`; where the system refuses unprivileged user namespaces (Ubuntu 23.10+), its launch script still starts Chromium with `--no-sandbox`, and the app logs a warning. Updates download only the changed blocks, from the `.blockmap` files of Windows and macOS and the block map inside the AppImage, and fall back to the whole file. An AppImage is not replaced unless its folder can be written and has room.

`stable` reads `latest*`, whereas `beta` (used by Beta builds) reads `beta.yml`, `beta-mac.yml`, and `beta-linux.yml` with per-channel signed manifests. Moving to GA requires switching `publish.channel` in `electron-builder.yml` and the release workflow manifest template together. `electron-builder.yml` uses a URL-free `generic` entry solely to emit local `.yml` metadata; CI uploads artifacts without giving `electron-builder` publish tokens.

macOS updates require consistent Apple Developer ID signatures for Squirrel.Mac, Windows enforces Authenticode publisher checks, Linux AppImage verifies SHA-512 digests, and every platform enforces Flecten's pinned Ed25519 manifest signature.

## SBOM and Checksums

```bash
bun run sbom
```

`scripts/sbom.mjs` generates a CycloneDX `1.5` SBOM at `release/sbom.json` offline from `package.json`, `bun.lock`, installed `node_modules/<name>/package.json` license fields, and the crates that `cargo metadata` names as linked into `flecten-agent` on any released platform, with zero extra dependencies. `build:agent` writes `dist/THIRD_PARTY_NOTICES.md` from `THIRD_PARTY_NOTICES.md` and the licence texts of these crates in the local cargo registry (`scripts/rust-crates.ts`); the packages ship that file. The weekly dependency audit runs `bun audit` and `cargo audit` over both `Cargo.lock` files. `bun run checksums` (`scripts/release-checksums.mjs`) runs `sbom` first so `release/SHA256SUMS.txt` covers `sbom.json`.

## Two-Phase Fast Release

CI pre-builds and verifies a complete release candidate on every `main` push; publishing promotes that exact verified artifact bundle without rebuilding:

1. Bump `version` in `package.json`, add the matching section to `CHANGELOG.md`, commit, and push to `main`.
2. Wait for green CI and the **ready to release** job on that commit SHA (candidates are retained for 14 days).
3. From `main`, run:

```bash
bun run release:publish
```

`release:publish` verifies that local `HEAD` matches remote `main`, locates a green `ci.yml` run for that exact SHA with all required gates passing and candidate artifact intact, creates an annotated `v<version>` tag, and pushes it to trigger `release.yml` (typically completing in 30-90 seconds depending on GitHub queue and upload throughput).

## CI Pipeline (`ci.yml`)

`.github/workflows/ci.yml` runs on PRs, `main` pushes, and manual dispatch. All tracks run at the same time:

- **verify** (Linux, Windows, macOS): unit/integration tests against the agent of the dev profile, typecheck, lint, and the UI build.
- **rust** (Linux, Windows, macOS): clippy and the tests of all crates. A test program that takes longer than 5 minutes is stopped (`scripts/time-limit.ts`).
- **Quality** (reusable workflow): `docs:check`, >= 85% coverage gate, and three parallel headless Electron E2E shards (including visual golden checks at `1480x940` and `1180x640`, preflight, and Computer Use checks), uploading HTML reports, traces, and failure diffs.
- **Build installers** (Linux x64, Windows x64, macOS arm64, macOS x64): full installers on trusted `main` (unpacked builds without signing secrets on PRs), running packaged smoke tests on every OS (including Chromium sandbox on Linux AppImage and standalone sidecar launch on Windows). This is where the optimized agent is built, once per system. The dependency audit runs in parallel and is non-blocking.

While you fix one system, run only the part that failed there, and everything once at the end:

```bash
gh workflow run ci.yml --ref <branch> -f part=rust -f system=windows-latest
```

Since 0.3.0 a full run leaves macOS out, because GitHub had no free macOS machines: a release without any macOS file is accepted, one with a part of them is not. `gh workflow run build-installers.yml` still builds macOS, and `-f system=macos-latest` still tests it. The comment in `ci.yml` names the places to add it back. To add macOS to a release that is already out, run both of those on its tag and then `gh workflow run release-macos.yml -f tag=v0.3.0 -f build_run=ID -f test_run=ID`: it checks that both ran green on the commit of the tag, signs the update metadata and uploads the files.

**ready to release** gates on `verify`, `rust`, `Quality`, and all four installer jobs: it merges universal macOS update metadata, signs manifests with Ed25519, generates `sbom.json`, `SHA256SUMS.txt`, changelog release notes, and `release-candidate.json` (binding repo, workflow, exact SHA, version, run ID/attempt, filenames, byte sizes, and SHA-256 digests across all six installers, three beta manifests, signatures, SBOM, and notes; missing OS code-signing certs emit explicit `UNSIGNED-macos.txt` / `UNSIGNED-windows.txt` markers).

## Release Workflow (`release.yml`)

Triggered by a `v*` tag (which must match `package.json`) or manual dispatch on an existing tag:

1. Locate a green `ci.yml` run on `AnnenkovLabs/flecten` `main` (`push` or `workflow_dispatch`) for the exact tagged commit SHA where every required job status is `success` (`skipped`/`neutral` rejected).
2. Download the immutable candidate artifact for that run attempt and re-verify archive SHA-256, file inventory, sizes, digests, provenance, manifest/SBOM versions, and Ed25519 signatures.
3. Create a GitHub Release draft, upload verified artifacts, re-confirm tag SHA parity, and publish as a GitHub Pre-release without rebuilding, running tests, or touching private signing keys.

If no verified candidate exists yet, both `release:publish` and `release.yml` fail fast with a link to CI rather than rebuilding ad hoc. Re-prepare expired `main` artifacts via `gh workflow run ci.yml --ref main` (or **Re-run failed jobs** for transient flakes), and resume interrupted uploads via `gh workflow run release.yml --ref v0.1.2` (idempotent when bytes and release notes match; conflicting bytes require bumping a new version, as published tags are never moved).

## Pre-Release Checklist and Code Signing

Run `bun run verify` once on the finished change (plus visual inspection at `1480x940` and `1180x640` for UI changes). Platform code signing activates when CI secrets are configured:

- macOS Developer ID & notarization: `CSC_LINK`, `CSC_KEY_PASSWORD`, `APPLE_ID`, `APPLE_APP_SPECIFIC_PASSWORD`, `APPLE_TEAM_ID` (via `@electron/notarize` `3.1.2`).
- Windows Authenticode: `WIN_CSC_LINK`, `WIN_CSC_KEY_PASSWORD` (falling back to generic `CSC_*`).

## Update Signing Key and Binary Budgets

CI variable `UPDATE_SIGNING_PUBLIC_KEY` (Ed25519 public PEM) is pinned into `shell/update-public-key.pem` at package time via `bun scripts/sign-update-manifests.mjs --pin` (git-ignored; never read from feeds or runtime env). `UPDATE_SIGNING_PRIVATE_KEY` is exposed solely to `ready to release` on `main` to produce `*.signed.json` manifests; builds without keys emit `UNSIGNED-updates.txt` and are rejected by both the updater and CI release gates. Differential and web installers are disabled.

Size budgets: <= 370 MiB per installer (including 20 MiB for Flamewake, measured at 19.69 MiB with ZIP Deflate on Linux x64). `flecten-agent` is optimized for size with full link-time optimization, which halves it and costs no time at start or in a chat: 49.0 MiB on Linux x64, with a cap of 60 MiB on every platform. That build takes about 10 minutes on three cores and the compiler needs up to 5.5 GB of memory. `flecten-js` is compiled with Bun's `--trim`, which leaves unused parts of the runtime out: 103.2 MiB on Linux x64, with caps of 106 MiB on Linux, 112 MiB on Windows x64, 96 MiB on macOS Intel, and 90 MiB on macOS Apple Silicon. `bun run build:agent` fails above a cap (`scripts/size-budget.ts`). `app-builder-lib` and `@electron/universal` pin `minimatch` `11.0.22` via scoped overrides while `@electron/asar` and `glob` retain their compatible v3/callable branches, and `tar` is pinned to `^8.2.0` (`npmRebuild: false`).

Scoped overrides for `electron-updater` and `app-builder-lib` select `semver` 7.8.6 in place of 7.7.4 ([GHSA-rfgr-cjwv-66j6](https://github.com/advisories/GHSA-rfgr-cjwv-66j6)). As of December 22, 2026, `bun audit --production` reports zero known vulnerabilities across all 265 production packages; full `bun audit` flags only dev-only [GHSA-rwwr-mcmf-whxp](https://github.com/advisories/GHSA-rwwr-mcmf-whxp) in `plist` `3.1.0` and `3.1.1` (via `electron-builder`).
