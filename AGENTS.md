# Sleep Manager Agent Notes

One Rust binary for both machines, plus a JavaScript Homebridge plugin in the same package. [docs/setup.md](docs/setup.md) has the settings and [docs/api.md](docs/api.md) the API.

## Commands

```bash
just check                      # format, lints, licenses, shell scripts, tests
just deb amd64                  # build a package: amd64, armhf or arm64
just deb-smoke armhf bookworm   # build one, install and run it in a Debian container
just two-machines trixie        # a waker and a sleeper together, in containers
```

Needs `node`, `cargo-deny`, `shellcheck`, `cargo-zigbuild`, `zig` and `cargo-deb`. The last two recipes need docker, and qemu for armhf and arm64.

## Hard rules

- The API and the config file are contracts: the Homebridge plugin, scripts and config files in use depend on them. Change them only on purpose, together with everything that reads them.
- The service and the plugin must sign alike. Both are tested with `tests/fixtures/signature.json`.
- All endpoints except `GET /health` require a signature made with `common.api_key` ([docs/api.md](docs/api.md#signatures)), or the key itself from localhost or over TLS. Never send the key over plain HTTP to another machine.
- Never log `api_key`, the `X-API-Key` and `X-Signature` headers, full request headers or the full config. Redact MAC addresses in logs.
- sleep-manager uses certificate files, it doesn't manage them. It only reads the paths in the config. Never copy, move, renew or change permissions on them, and never log the key.
- The service has no privileges. What needs root goes through `sleep-manager helper` (`src/helper.rs`), which does a fixed set of operations and takes no arguments from the service.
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
- No test may depend on timing. Pass time in, or wait for an event. A time limit may only end a test that has already failed.
- Run `just check` before every push. Changes under `packaging/`, `Cargo.toml`'s `[package.metadata.deb]` or the workflows also need `just deb-smoke`.

## CI

- `gate` is the only required check. A new job must be added to its `needs`.
- Pin every action to a full commit hash with the version in a comment.
- Logic lives in `just` recipes and `packaging/` scripts that run the same locally, and workflows call them. The `justfile` runs shellcheck on them.
- CI keeps the `.deb` packages it builds, so a pull request can be tried on real machines.

## Docs

- Crisp: information, not narrative. Write for the reader, not for completeness.
- The README only says what this is and links to the rest. Anything actionable goes in `docs/`.
- Say each thing once and link to it. Don't add a file when a section will do.
- No semicolons in prose or comments.

## Commit messages and release notes

Short and factual. One to two sentences per change. No filler or marketing language.

## Releases

Every merge to `main` is a release (`.github/workflows/release.yml`). The version lives only in git tags `vX.Y`, and nothing in the repo holds it. The labels of the pull requests merged since the last release pick the bump:

| Label | For | Example |
|---|---|---|
| `release:major` or none | a new feature, or a change to how the service, the API or the config is meant to work | 4.1 → 5.0 |
| `release:patch` | anything else: internal changes, CI, docs, and fixes that restore the intended behavior | 4.1 → 4.2 |

With both, it's a major. Dependabot's pull requests are always a patch, whatever their labels. Pull requests are squash-merged, so the title becomes the commit subject and the release-notes entry.
