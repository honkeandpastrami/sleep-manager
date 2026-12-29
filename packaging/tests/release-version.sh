#!/usr/bin/env bash
# packaging/release-version on a scratch repository, with a stand-in for `gh`
# that answers each commit's pull request author and labels from
# $LABELS_DIR/<commit>.

set -euo pipefail

here=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

mkdir -p "$work/repo/packaging" "$work/bin" "$work/labels"
cp "$here/packaging/release-version" "$work/repo/packaging/"
cat > "$work/bin/gh" << 'EOF'
#!/usr/bin/env bash
# gh api repos/<repo>/commits/<commit>/pulls --jq ...: the author, then one label per line.
commit=$(basename "$(dirname "$2")")
cat "$LABELS_DIR/$commit" 2> /dev/null || true
EOF
chmod +x "$work/bin/gh"
export PATH="$work/bin:$PATH" LABELS_DIR="$work/labels" GITHUB_REPOSITORY=example/sleep-manager

cd "$work/repo"
git init -q -b main
git config user.name test && git config user.email test@example.com
merge() { # a merged pull request by $author with these labels
    git commit -q --allow-empty -m "pr"
    printf '%s\n' "${author:-someone}" "$@" > "$LABELS_DIR/$(git rev-parse HEAD)"
}
expect() {
    got=$(packaging/release-version)
    [ "$got" = "$1" ] || { echo "expected $1, got $got"; exit 1; }
}

merge && git tag -a v4.0.1 -m v4.0.1
expect 4.0.1                   # already tagged: the same version again
merge release:patch
expect 4.1                     # two numbers, also after a tag with three
git tag -a v4.1 -m v4.1
expect 4.1
merge release:patch
expect 4.2
merge
expect 5.0                     # no label: major, the largest bump since the last release
merge release:patch
expect 5.0
git tag -a v5.0 -m v5.0
merge release:major release:patch
expect 6.0                     # release:major beats release:patch
git tag -a v6.0 -m v6.0
author='dependabot[bot]' merge release:major dependencies
expect 6.1                     # dependabot: always a patch, whatever its labels
author='dependabot[bot]' merge
expect 6.1
merge
expect 7.0                     # anyone else's pull request still counts
git tag -a v7.0 -m v7.0
for n in 1 2 3 4 5 6 7 8 9 10; do
    merge release:patch
    expect "7.$n"
    git tag -a "v7.$n" -m "v7.$n"
done
echo "release-version: ok"
