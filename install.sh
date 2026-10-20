#!/bin/sh
set -eu

fail() {
    printf 'pascal installer: %s\n' "$*" >&2
    exit 1
}

fetch() {
    curl --proto '=https' --tlsv1.2 -fsSL --connect-timeout 10 --max-time 120 "$@"
}

# Parse the complete script before running, including when piped from curl.
main() {
    [ "$#" -le 1 ] || fail 'Usage: install.sh [latest|vVERSION]'
    release_tag=${1:-latest}
    case "$release_tag" in
        latest|v[0-9]*) ;;
        *) fail 'Expected latest or a release tag such as v0.1.0.' ;;
    esac

    case "$(uname -s)/$(uname -m)" in
        Darwin/arm64|Darwin/aarch64) target=aarch64-apple-darwin ;;
        Darwin/x86_64) target=x86_64-apple-darwin ;;
        Linux/aarch64|Linux/arm64) target=aarch64-unknown-linux-musl ;;
        Linux/x86_64) target=x86_64-unknown-linux-musl ;;
        *) fail 'Supported platforms are macOS and Linux on x86_64 or ARM64.' ;;
    esac

    releases=https://github.com/Pascal-Research-Inc/pascal-cli/releases
    if [ "$release_tag" = latest ]; then
        # Resolve once so the archive and checksum always come from the same release.
        resolved=$(fetch -I -o /dev/null -w '%{url_effective}' "$releases/latest")
        release_tag=${resolved##*/}
        case "$release_tag" in
            v[0-9]*) ;;
            *) fail 'Could not resolve the latest release.' ;;
        esac
    fi

    base_url="$releases/download/$release_tag"
    asset="pascal-$target.tar.gz"
    install_dir=${PASCAL_INSTALL_DIR:-"$HOME/.local/bin"}
    pascal_tmp=$(mktemp -d)
    pascal_stage=
    trap 'rm -rf "$pascal_tmp"; if [ -n "$pascal_stage" ]; then rm -f "$pascal_stage"; fi' 0
    trap 'exit 1' 1 2 15

    fetch -o "$pascal_tmp/$asset" "$base_url/$asset"
    fetch -o "$pascal_tmp/SHA256SUMS" "$base_url/SHA256SUMS"
    awk -v asset="$asset" '$2 == asset { print }' "$pascal_tmp/SHA256SUMS" > "$pascal_tmp/checksum"
    [ -s "$pascal_tmp/checksum" ] || fail "Missing checksum for $asset."

    (
        cd "$pascal_tmp"
        if command -v sha256sum >/dev/null 2>&1; then
            sha256sum -c checksum
        elif command -v shasum >/dev/null 2>&1; then
            shasum -a 256 -c checksum
        else
            fail 'SHA-256 verification requires sha256sum or shasum.'
        fi
        tar -xzf "$asset" pascal
    )

    install -d "$install_dir"
    pascal_stage=$(mktemp "$install_dir/.pascal.XXXXXX")
    install -m 755 "$pascal_tmp/pascal" "$pascal_stage"
    mv -f "$pascal_stage" "$install_dir/pascal"
    printf 'Installed pascal %s to %s/pascal\n' "$release_tag" "$install_dir"
    case ":$PATH:" in
        *":$install_dir:"*) ;;
        *) printf 'Add %s to your PATH to run pascal.\n' "$install_dir" ;;
    esac
}

main "$@"
