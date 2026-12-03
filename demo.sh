#!/usr/bin/env bash
set -u

cd "$(dirname "$0")" || exit 1

PINCER="$PWD/target/release/pincer"
if [ ! -x "$PINCER" ]; then
    echo "pincer: target/release/pincer not found." >&2
    echo "Run 'cargo build --release' first." >&2
    exit 1
fi

if [ -t 1 ]; then
    BOLD=$'\033[1m'
    CYAN=$'\033[36m'
    GREEN=$'\033[32m'
    RED=$'\033[31m'
    RESET=$'\033[0m'
else
    BOLD=""
    CYAN=""
    GREEN=""
    RED=""
    RESET=""
fi

export PATH="$PWD/target/release:$PATH"

REGISTRY_PID=""
TAMPER_PID=""
TAMPER_DIR=""

cleanup() {
    [ -n "$TAMPER_PID" ] && kill "$TAMPER_PID" 2>/dev/null
    [ -n "$REGISTRY_PID" ] && kill "$REGISTRY_PID" 2>/dev/null
    wait 2>/dev/null
    [ -n "$TAMPER_DIR" ] && rm -rf "$TAMPER_DIR"
    rm -rf examples/*/pincer_modules examples/*/pincer.lock.json
}
trap cleanup EXIT

wait_for() {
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

step() {
    local title="$1"
    local dir="$2"
    shift 2
    echo
    echo "${BOLD}${CYAN}== ${title} ==${RESET}"
    local cmd
    for cmd in "$@"; do
        echo "$ ${cmd}"
        ( cd "$dir" && eval "$cmd" ) || true
    done
    echo
    printf "Press Enter to continue... "
    read -r _
}

rm -rf examples/*/pincer_modules examples/*/pincer.lock.json

python3 -m http.server 8765 --bind 127.0.0.1 --directory registry >/dev/null 2>&1 &
REGISTRY_PID=$!
if ! wait_for http://127.0.0.1:8765/index.json; then
    echo "pincer: registry server did not start on port 8765" >&2
    exit 1
fi
export PINCER_REGISTRY=http://127.0.0.1:8765
echo "${GREEN}Registry is being served over HTTP at $PINCER_REGISTRY${RESET}"

step "1/7 install the happy app (real downloads)" examples/happy "pincer install"
step "2/7 inspect an installed package" examples/happy \
    "ls pincer_modules" \
    "cat pincer_modules/ascii-util@1.2.0/ascii_util.py"
step "3/7 call the installed packages" examples/happy "python3 app.py"
step "4/7 explain a transitive dependency" examples/happy "pincer why ascii-util"
step "5/7 detect a version conflict" examples/conflict "pincer check"
step "6/7 detect a dependency cycle" examples/cycle "pincer check"

rm -rf examples/happy/pincer_modules examples/happy/pincer.lock.json
TAMPER_DIR=$(mktemp -d)
cp -r registry/. "$TAMPER_DIR/"
printf 'x' >> "$TAMPER_DIR/packages/json-mini-1.1.0.tar.gz"
python3 -m http.server 8766 --bind 127.0.0.1 --directory "$TAMPER_DIR" >/dev/null 2>&1 &
TAMPER_PID=$!
if ! wait_for http://127.0.0.1:8766/index.json; then
    echo "pincer: tamper registry server did not start on port 8766" >&2
    exit 1
fi

step "7/7 reject a tampered tarball" examples/happy \
    "PINCER_REGISTRY=http://127.0.0.1:8766 pincer install" \
    "ls pincer_modules 2>/dev/null || true"

if [ -d examples/happy/pincer_modules/json-mini@1.1.0 ]; then
    echo "${RED}unexpected: json-mini@1.1.0 was left half-installed${RESET}"
else
    echo "${GREEN}✔${RESET} no json-mini@1.1.0 folder: nothing half-installed"
fi

kill "$TAMPER_PID" 2>/dev/null
wait "$TAMPER_PID" 2>/dev/null
TAMPER_PID=""
rm -rf "$TAMPER_DIR"
TAMPER_DIR=""

echo
echo "${GREEN}Demo complete.${RESET} The registry servers have been stopped."
