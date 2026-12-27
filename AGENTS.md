# Sleep Manager Agent Notes

Two-machine sleep/wake control over HTTP on a trusted LAN: the **waker** is always on, the **sleeper** can be suspended. Both run the same Rust binary and can share one config file. The hostname picks the role. [docs/development.md](docs/development.md) has the layout and commands, [docs/configuration.md](docs/configuration.md) the settings, and [docs/operations.md](docs/operations.md) the state machine and heartbeats.

## Hard rules

- The API and the config file are contracts: the Homebridge plugin, scripts and config files in use depend on them. `tests/fixtures/` holds requests and answers recorded from the last Python version, 2.5.7. Change a fixture only for an intended API change.
- The config checksum hashes JSON exactly as Python writes it (`src/pyjson.rs`). Two machines with the same settings must get the same checksum, whatever their versions.
- All endpoints require `X-API-Key` matching `common.api_key`, except `GET /` and `GET /health`.
- Never log `api_key`, the `X-API-Key` header, full request headers or the full config. Redact MAC addresses in logs.
- Return generic error messages to clients and log the detail.
- No real hostnames, domains or people's names in code, tests, fixtures or docs.
- Keep the binary linked against glibc, not static musl: static binaries can't use `libnss-mdns`, so `.local` names wouldn't resolve.
- `packaging/sleep-manager-config.toml` is a conffile: any change to it makes `apt` ask about the config on every upgrade.
- The Homebridge plugin must stay at `/usr/lib/sleep-manager/homebridge-sleep-manager`: Homebridge installs link to it.

## Code and tests

- The state machine (`src/state.rs`) never reads a clock. Time is passed in.
- `cargo fmt`, and clippy with `-D warnings`, clean.
- Unit tests live in a `tests.rs` beside their module, never inline. Code scanning skips these files.
- Never skip, ignore or loosen a test to get green. Fix the cause.
- Run `just check` before every push. Changes under `packaging/`, `Cargo.toml`'s `[package.metadata.deb]` or the workflows also need `just deb-smoke`.

## CI

- `gate` is the only required check. A new job must be added to its `needs`.
- Pin every action to a full commit hash with the version in a comment.
- Logic lives in `just` recipes and `packaging/` scripts that run the same locally, and workflows call them. The `justfile` runs shellcheck on them.
- CI keeps the `.deb` packages it builds, so a pull request can be tried on real machines.

## Commit messages and release notes

Short and factual. One to two sentences per change. No filler or marketing language.

## Releases

Every merge to `main` is a release (`.github/workflows/release.yml`). The version lives only in git tags `vX.Y.Z`, and nothing in the repo holds it. The merged pull request's label picks the bump: `release:major` → major, `release:minor` or none → minor, `release:patch` → patch. The largest wins. Dependabot's pull requests are always a patch, whatever their labels. Pull requests are squash-merged, so the title becomes the commit subject and the release-notes entry.
