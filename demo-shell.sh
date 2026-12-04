#!/usr/bin/env bash
set -u

cd "$(dirname "$0")" || exit 1
ROOT="$PWD"

if [ ! -x "$ROOT/target/release/pincer" ]; then
    echo "pincer: target/release/pincer not found." >&2
    echo "Run 'cargo build --release' first." >&2
    exit 1
fi

BASE=$(mktemp -d "${TMPDIR:-/tmp}/pincer-demo.XXXXXX") || exit 1
APP="$BASE/my-app"
RCFILE="$BASE/rc"
mkdir -p "$APP"

REGISTRY_PID=""

cleanup() {
    if [ -f "$BASE/tamper.pid" ]; then
        kill "$(cat "$BASE/tamper.pid")" 2>/dev/null
    fi
    if [ -n "$REGISTRY_PID" ]; then
        kill "$REGISTRY_PID" 2>/dev/null
        wait "$REGISTRY_PID" 2>/dev/null
    fi
    rm -rf "$BASE"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

ready() {
    local url="$1"
    local i
    for i in $(seq 1 50); do
        if python3 -c 'import sys, urllib.request; urllib.request.urlopen(sys.argv[1], timeout=0.2)' "$url" >/dev/null 2>&1; then
            return 0
        fi
        sleep 0.1
    done
    return 1
}

python3 -m http.server 8765 --bind 127.0.0.1 --directory "$ROOT/registry" >/dev/null 2>&1 &
REGISTRY_PID=$!
if ! ready http://127.0.0.1:8765/index.json; then
    echo "pincer: registry server did not start on port 8765" >&2
    exit 1
fi

cat > "$RCFILE" <<'RC'
export PATH="$PINCER_DEMO_ROOT/target/release:$PATH"
export PINCER_REGISTRY="http://127.0.0.1:8765"
cd "$PINCER_DEMO_APP" || exit 1
PS1='\[\033[36m\]pincer-demo\[\033[0m\] $ '
PROMPT_COMMAND=

TAMPER_PID=""
TAMPER_DIR=""

tamper() {
    if [ $# -lt 1 ]; then
        echo "usage: tamper <pkg>"
        return 1
    fi
    local pkg="$1"
    local f found=0 i

    if [ -n "$TAMPER_PID" ]; then
        kill "$TAMPER_PID" 2>/dev/null
        wait "$TAMPER_PID" 2>/dev/null
        TAMPER_PID=""
    fi
    if [ -n "$TAMPER_DIR" ]; then
        rm -rf "$TAMPER_DIR"
        TAMPER_DIR=""
    fi

    TAMPER_DIR=$(mktemp -d "$PINCER_DEMO_BASE/tamper.XXXXXX") || return 1
    cp -r "$PINCER_DEMO_ROOT/registry/." "$TAMPER_DIR/" || return 1
    for f in "$TAMPER_DIR"/packages/"$pkg"-*.tar.gz; do
        [ -e "$f" ] || continue
        printf 'x' >> "$f"
        found=1
    done
    if [ "$found" -eq 0 ]; then
        echo "tamper: no tarballs matching packages/$pkg-*.tar.gz"
        rm -rf "$TAMPER_DIR"
        TAMPER_DIR=""
        return 1
    fi

    TAMPER_PID=$(python3 -m http.server 8766 --bind 127.0.0.1 --directory "$TAMPER_DIR" >/dev/null 2>&1 & echo $!)
    echo "$TAMPER_PID" > "$PINCER_DEMO_BASE/tamper.pid"

    for i in $(seq 1 50); do
        if python3 -c 'import sys, urllib.request; urllib.request.urlopen(sys.argv[1], timeout=0.2)' "http://127.0.0.1:8766/index.json" >/dev/null 2>&1; then
            break
        fi
        sleep 0.1
    done

    export PINCER_REGISTRY="http://127.0.0.1:8766"
    printf '\033[33mcorrupted registry active: %s (tampered %s)\033[0m\n' "$PINCER_REGISTRY" "$pkg"
}

untamper() {
    if [ -n "$TAMPER_PID" ]; then
        kill "$TAMPER_PID" 2>/dev/null
        wait "$TAMPER_PID" 2>/dev/null
        TAMPER_PID=""
    fi
    rm -f "$PINCER_DEMO_BASE/tamper.pid"
    if [ -n "$TAMPER_DIR" ]; then
        rm -rf "$TAMPER_DIR"
        TAMPER_DIR=""
    fi
    export PINCER_REGISTRY="http://127.0.0.1:8765"
    echo "registry is healthy again: $PINCER_REGISTRY"
}
RC

export PINCER_DEMO_ROOT="$ROOT"
export PINCER_DEMO_BASE="$BASE"
export PINCER_DEMO_APP="$APP"

# cat <<'SHEET'
# pincer live demo
# ---------------
#   pincer init
#   pincer list
#   pincer add <pkg>
#   pincer remove <pkg>
#   pincer tree
#   pincer why <pkg>
#   pincer audit
#   ls pincer_modules
#   tamper <pkg>
#   untamper
#   exit

# SHEET

bash --rcfile "$RCFILE" -i
