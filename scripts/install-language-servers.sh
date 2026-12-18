#!/usr/bin/env sh
# Install language servers for OxideCode IntelliSense, per user, no sudo.
#
#   scripts/install-language-servers.sh            # web, PHP, YAML, Docker, Bash, Python
#   scripts/install-language-servers.sh --all      # also Rust, Go, Java, Kotlin
#   scripts/install-language-servers.sh --rust --go --java --kotlin
#
# npm packages go to ~/.local/share/oxide-code/lsp (OxideCode looks there
# automatically). Other servers use their own toolchains: rustup for
# rust-analyzer, `go install` for gopls. TypeScript stays on 5.x: the
# TypeScript 7 native compiler has no tsserver for these servers to load. Java and Kotlin servers are
# downloaded from their official release pages into
# ~/.local/share/oxide-code and linked into ~/.local/share/oxide-code/bin.
set -eu

DATA=${XDG_DATA_HOME:-"$HOME/.local/share"}/oxide-code
NPM_PREFIX="$DATA/lsp"
BIN="$DATA/bin"
mkdir -p "$NPM_PREFIX" "$BIN"

want_web=1 want_rust=0 want_go=0 want_java=0 want_kotlin=0
for arg in "$@"; do
    case "$arg" in
        --all) want_rust=1 want_go=1 want_java=1 want_kotlin=1 ;;
        --rust) want_rust=1 ;;
        --go) want_go=1 ;;
        --java) want_java=1 ;;
        --kotlin) want_kotlin=1 ;;
        --no-web) want_web=0 ;;
        -h|--help) sed -n '2,12p' "$0"; exit 0 ;;
        *) echo "Unknown option: $arg" >&2; exit 2 ;;
    esac
done

ok() { printf '  \033[32m✓\033[0m %s\n' "$1"; }
skip() { printf '  \033[33m-\033[0m %s\n' "$1"; }

if [ "$want_web" = 1 ]; then
    if command -v npm >/dev/null 2>&1; then
        echo "Installing npm language servers into $NPM_PREFIX …"
        npm install --prefix "$NPM_PREFIX" --no-fund --no-audit --loglevel=error \
            typescript@5 \
            typescript-language-server \
            vscode-langservers-extracted \
            intelephense \
            yaml-language-server \
            dockerfile-language-server-nodejs \
            bash-language-server \
            @vue/language-server@2 \
            svelte-language-server \
            @astrojs/language-server \
            pyright
        ok "TypeScript/JavaScript/React, HTML, CSS/SCSS/Less, JSON, PHP (intelephense), YAML, Dockerfile, Bash, Vue, Svelte, Astro, Python"
    else
        skip "npm not found: install Node.js 18+ for web/PHP/YAML/Docker servers"
    fi
fi

if [ "$want_rust" = 1 ]; then
    if command -v rustup >/dev/null 2>&1; then
        rustup component add rust-analyzer && ok "rust-analyzer"
    else
        skip "rustup not found: install rust-analyzer from rust-analyzer.github.io"
    fi
fi

if [ "$want_go" = 1 ]; then
    # Official tarball installs are often not on PATH for non-login shells.
    for dir in "$HOME/.local/go/bin" /usr/local/go/bin "$HOME/go/bin"; do
        if ! command -v go >/dev/null 2>&1 && [ -x "$dir/go" ]; then
            PATH="$PATH:$dir"
        fi
    done
    if command -v go >/dev/null 2>&1; then
        GOBIN="$BIN" go install golang.org/x/tools/gopls@latest && ok "gopls"
    else
        skip "go not found: install Go from go.dev/dl, then rerun with --go"
    fi
fi

fetch() {
    if command -v curl >/dev/null 2>&1; then
        curl -fL --retry 3 -o "$2" "$1"
    else
        wget -O "$2" "$1"
    fi
}

if [ "$want_java" = 1 ]; then
    java_major=$(java -version 2>&1 | sed -n 's/.*version "\([0-9]*\).*/\1/p' | head -n1)
    if [ -z "$java_major" ] || [ "$java_major" -lt 21 ]; then
        skip "jdtls needs Java 21+ (found: ${java_major:-none})"
    else
        # jdtls 1.62+ needs Java 25; 1.61.0 is the last release that runs on 21-24.
        if [ "$java_major" -ge 25 ]; then
            jdtls_url="https://download.eclipse.org/jdtls/snapshots/jdt-language-server-latest.tar.gz"
        else
            jdtls_url="https://download.eclipse.org/jdtls/milestones/1.61.0/jdt-language-server-1.61.0-202609031315.tar.gz"
        fi
        tmp=$(mktemp -d)
        fetch "$jdtls_url" "$tmp/jdtls.tar.gz"
        rm -rf "$DATA/jdtls-server" && mkdir -p "$DATA/jdtls-server"
        tar -xzf "$tmp/jdtls.tar.gz" -C "$DATA/jdtls-server"
        ln -sf "$DATA/jdtls-server/bin/jdtls" "$BIN/jdtls"
        rm -rf "$tmp"
        ok "jdtls (Java)"
    fi
fi

if [ "$want_kotlin" = 1 ]; then
    if ! command -v unzip >/dev/null 2>&1; then
        skip "unzip not found: needed for kotlin-language-server"
    else
        tmp=$(mktemp -d)
        fetch "https://github.com/fwcd/kotlin-language-server/releases/latest/download/server.zip" "$tmp/server.zip"
        rm -rf "$DATA/kotlin-language-server"
        unzip -q "$tmp/server.zip" -d "$tmp"
        mv "$tmp/server" "$DATA/kotlin-language-server"
        ln -sf "$DATA/kotlin-language-server/bin/kotlin-language-server" "$BIN/kotlin-language-server"
        rm -rf "$tmp"
        ok "kotlin-language-server"
    fi
fi

echo "Done. Restart OxideCode (or use Go > Restart Language Server)."
