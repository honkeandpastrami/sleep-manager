# Developer commands. `just --list` shows them all. CI runs the same recipes.

[private]
default:
    @just --list

# Format, lint and test everything.
check:
    cargo fmt --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo deny --locked check licenses bans sources
    shellcheck packaging/version packaging/release-type packaging/release-version packaging/tag-release packaging/build-deb packaging/debian/* packaging/tests/*.sh
    packaging/tests/release-version.sh
    ! grep -rn --include='*.rs' 'mod tests {' src
    cargo test --locked
    node --test tests/plugin.test.js

# Build the Debian package for one architecture (amd64, armhf or arm64).
deb arch:
    packaging/build-deb {{arch}}

# Build a package and install and run it on Debian (bookworm or trixie) in a container.
deb-smoke arch release:
    packaging/tests/deb-smoke.sh "$(packaging/build-deb {{arch}})" {{release}} "$(packaging/version)"

# Check that a waker and a sleeper, in two containers, work together.
two-machines release:
    packaging/tests/two-machines.sh "$(packaging/build-deb amd64)" {{release}}
