#!/bin/sh
# fishyBash installer.
#
# Straight from GitHub (downloads a prebuilt release, or builds from source
# if there is none for this machine):
#
#   curl -fsSL https://raw.githubusercontent.com/MarxMitX/fishybash/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/MarxMitX/fishybash/main/install.sh | sh -s -- --prefix /opt/fishybash
#   curl -fsSL https://raw.githubusercontent.com/MarxMitX/fishybash/main/install.sh | sh -s -- --system
#
# From a checkout of the repository (builds the working tree):
#
#   ./install.sh [--prefix DIR | --system]
#
# Uninstall (same --prefix / --system as for installing):
#
#   curl -fsSL https://raw.githubusercontent.com/MarxMitX/fishybash/main/install.sh | sh -s -- --uninstall
#   ./install.sh --uninstall [--prefix DIR | --system]
#
# Installs (PREFIX defaults to ~/.local, with --system to /usr/local for all users):
#   $PREFIX/bin/fishybash                   helper program for  eval "$(fishybash init bash)"
#   $PREFIX/lib/fishybash/libfishybash.so   the Bash module
#
# No .bashrc is ever modified; the script prints the line to add.

# Everything is inside main() so that a partially downloaded script (curl | sh)
# never runs half of its commands.
main() {
    set -eu

    REPO="${FISHYBASH_REPO:-MarxMitX/fishybash}"
    PREFIX="${PREFIX:-}"
    SYSTEM=false
    UNINSTALL=false
    SUDO=""
    VERSION="latest"
    MODE="auto" # auto | binary | source

    while [ $# -gt 0 ]; do
        case "$1" in
            -p | --prefix)
                [ $# -ge 2 ] || die "$1 needs a directory"
                PREFIX="$2"
                shift
                ;;
            --prefix=*) PREFIX="${1#*=}" ;;
            -v | --version)
                [ $# -ge 2 ] || die "$1 needs a version, e.g. 1.0.0"
                VERSION="$2"
                shift
                ;;
            --version=*) VERSION="${1#*=}" ;;
            --from-source) MODE="source" ;;
            --binary) MODE="binary" ;;
            --system) SYSTEM=true ;;
            --uninstall) UNINSTALL=true ;;
            -h | --help)
                usage
                return 0
                ;;
            *) die "unknown option '$1' (see --help)" ;;
        esac
        shift
    done

    if [ -z "$PREFIX" ]; then
        if $SYSTEM; then PREFIX=/usr/local; else PREFIX="$HOME/.local"; fi
    fi
    if $SYSTEM; then
        need_root_for "$PREFIX"
    fi
    if $UNINSTALL; then
        uninstall
        return 0
    fi

    [ "$(uname -s)" = Linux ] || die "only Linux is supported"
    command -v bash >/dev/null 2>&1 || die "bash is not installed"

    TMP="$(mktemp -d)"
    trap 'rm -rf "$TMP"' EXIT INT TERM

    if checkout="$(local_checkout)"; then
        info "building the checkout in $checkout"
        build "$checkout"
        install_files "$checkout/target/release"
    else
        case "$MODE" in
            binary) install_binary || die "no prebuilt release found for $(target)" ;;
            source) install_source ;;
            auto)
                if ! install_binary; then
                    info "no prebuilt release for $(target) – building from source instead"
                    install_source
                fi
                ;;
        esac
    fi
    finish
}

usage() {
    cat <<'EOF'
fishyBash installer

Options:
  -p, --prefix DIR    install into DIR/bin and DIR/lib/fishybash (default: ~/.local,
                      or $PREFIX)
      --system        install for all users (default prefix /usr/local); downloads
                      and builds as you, only copying the files uses sudo
      --uninstall     remove fishyBash from the prefix (combine with --prefix or
                      --system as used for installing)
  -v, --version TAG   install a specific release, e.g. 1.0.0 (default: latest)
      --binary        only use a prebuilt release, never build
      --from-source   always build from source (needs cargo)
  -h, --help          show this help

Environment: FISHYBASH_REPO (GitHub owner/repo), PREFIX.
EOF
}

info() { printf 'fishybash: %s\n' "$*" >&2; }
die() {
    printf 'fishybash: error: %s\n' "$*" >&2
    exit 1
}

# --system: files go where only root may write. Everything else (download,
# build) still runs as the calling user; only put() uses sudo.
need_root_for() { # prefix
    [ "$(id -u)" -eq 0 ] && return 0
    dir="$1"
    while [ ! -e "$dir" ]; do dir="$(dirname "$dir")"; done
    [ -w "$dir" ] && return 0
    command -v sudo >/dev/null 2>&1 || die "--system needs root: run as root or install sudo"
    SUDO=sudo
    info "changing files in $1 needs root – you may be asked for your sudo password"
}

# The directory of this script, if it is run from a checkout of the repo.
local_checkout() {
    case "$0" in
        */install.sh | install.sh) ;;
        *) return 1 ;;
    esac
    dir="$(cd "$(dirname "$0")" 2>/dev/null && pwd)" || return 1
    [ -f "$dir/crates/fishybash/Cargo.toml" ] && [ "$MODE" != binary ] || return 1
    printf '%s\n' "$dir"
}

target() {
    case "$(uname -m)" in
        x86_64 | amd64) arch=x86_64 ;;
        aarch64 | arm64) arch=aarch64 ;;
        *) arch="$(uname -m)" ;;
    esac
    printf '%s-unknown-linux-gnu\n' "$arch"
}

# download URL FILE – quietly, failing on HTTP errors
download() {
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --retry 2 -o "$2" "$1"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$2" "$1"
    else
        die "curl or wget is needed"
    fi
}

release_url() { # asset name
    base="${FISHYBASH_DOWNLOAD_URL:-https://github.com/$REPO/releases}"
    if [ "$VERSION" = latest ]; then
        printf '%s/latest/download/%s\n' "$base" "$1"
    else
        printf '%s/download/%s/%s\n' "$base" "$VERSION" "$1"
    fi
}

install_binary() {
    asset="fishybash-$(target).tar.gz"
    info "downloading $asset ($VERSION)"
    download "$(release_url "$asset")" "$TMP/$asset" 2>/dev/null || return 1
    if download "$(release_url "$asset.sha256")" "$TMP/$asset.sha256" 2>/dev/null; then
        if command -v sha256sum >/dev/null 2>&1; then
            (cd "$TMP" && sha256sum -c --quiet "$asset.sha256") || die "checksum mismatch for $asset"
        fi
    else
        info "warning: no checksum file for $asset, skipping verification"
    fi
    mkdir "$TMP/pkg"
    tar -xzf "$TMP/$asset" -C "$TMP/pkg"
    install_files "$TMP/pkg/fishybash-$(target)"
}

install_source() {
    if ! command -v cargo >/dev/null 2>&1 && [ -f "$HOME/.cargo/env" ]; then
        . "$HOME/.cargo/env"
    fi
    command -v cargo >/dev/null 2>&1 ||
        die "building from source needs Rust (cargo) – install it from https://rustup.rs and run this again"
    if [ "$VERSION" = latest ]; then
        ref="heads/main"
    else
        ref="tags/$VERSION"
    fi
    url="${FISHYBASH_SOURCE_URL:-https://github.com/$REPO/archive/refs/$ref.tar.gz}"
    info "downloading the source ($VERSION)"
    download "$url" "$TMP/src.tar.gz" || die "could not download $url"
    mkdir "$TMP/src"
    tar -xzf "$TMP/src.tar.gz" -C "$TMP/src" --strip-components=1
    build "$TMP/src"
    install_files "$TMP/src/target/release"
}

build() { # source dir
    if ! command -v cargo >/dev/null 2>&1 && [ -f "$HOME/.cargo/env" ]; then
        . "$HOME/.cargo/env"
    fi
    command -v cargo >/dev/null 2>&1 || die "cargo not found – install Rust from https://rustup.rs"
    (cd "$1" && cargo build --release --locked --workspace)
}

# Copy next to the target first, then rename: running shells have the old
# library loaded, and overwriting it in place would crash them. mv only
# replaces the directory entry.
put() { # source target mode
    $SUDO mkdir -p "$(dirname "$2")"
    $SUDO cp "$1" "$2.new"
    $SUDO chmod "$3" "$2.new"
    $SUDO mv -f "$2.new" "$2"
}

install_files() { # dir containing fishybash and libfishybash.so
    [ -f "$1/fishybash" ] && [ -f "$1/libfishybash.so" ] || die "build output missing in $1"
    put "$1/fishybash" "$PREFIX/bin/fishybash" 755
    put "$1/libfishybash.so" "$PREFIX/lib/fishybash/libfishybash.so" 644
}

uninstall() {
    bin="$PREFIX/bin/fishybash"
    lib="$PREFIX/lib/fishybash/libfishybash.so"
    if [ ! -e "$bin" ] && [ ! -e "$lib" ]; then
        info "fishyBash is not installed in $PREFIX"
        other="$(command -v fishybash 2>/dev/null || true)"
        case "$other" in
            /*) info "found $other – try --prefix $(dirname "$(dirname "$other")")" ;;
        esac
        $SYSTEM || info "for an installation for all users, add --system"
        exit 1
    fi
    # Only our own files; the directories are removed only if empty.
    $SUDO rm -f "$bin" "$bin.new" "$lib" "$lib.new"
    $SUDO rmdir "$PREFIX/lib/fishybash" 2>/dev/null || true
    echo "fishyBash removed from $PREFIX."
    echo "Shells that are already running keep it until they exit (or run: enable -d fishybash)."
    if ! $SYSTEM && line="$(grep -n 'fishybash init bash' "$HOME/.bashrc" 2>/dev/null)"; then
        echo
        echo "Remove the activation from ~/.bashrc (line ${line%%:*}):"
        echo "  ${line#*:}"
    elif $SYSTEM; then
        echo
        echo "Users should remove 'eval \"\$(fishybash init bash)\"' from their ~/.bashrc"
        echo "(and from /etc/skel/.bashrc, if you added it there)."
    fi
}

finish() {
    echo
    echo "fishyBash installed:"
    echo "  $PREFIX/bin/fishybash"
    echo "  $PREFIX/lib/fishybash/libfishybash.so"
    echo
    case ":$PATH:" in
        *":$PREFIX/bin:"*) ;;
        *) echo "Note: $PREFIX/bin is not in your PATH." ;;
    esac
    if $SYSTEM; then
        echo "Installed for all users. Each user activates it by adding this line to"
        echo "the END of their ~/.bashrc (after bash-completion and tools like atuin):"
        echo
        # shellcheck disable=SC2016
        echo '  eval "$(fishybash init bash)"'
        echo
        echo "To activate it for new accounts, add the line to the end of /etc/skel/.bashrc."
        echo "(A global line in /etc/bash.bashrc would run before each user's ~/.bashrc,"
        echo "so tools like atuin loaded there would override fishyBash's keys.)"
        return 0
    fi
    if grep -qs 'fishybash init bash' "$HOME/.bashrc"; then
        echo "~/.bashrc already contains 'fishybash init bash' – new shells use the new version."
    else
        echo "To activate, add this line to the END of ~/.bashrc"
        echo "(after bash-completion and tools like atuin):"
        echo
        # shellcheck disable=SC2016
        echo '  eval "$(fishybash init bash)"'
    fi
}

main "$@"
