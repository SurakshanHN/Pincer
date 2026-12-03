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
    RESET=$'\033[0m'
else
    BOLD=""
    CYAN=""
    GREEN=""
    RESET=""
fi

export PATH="$PWD/target/release:$PATH"

rm -rf examples/*/pincer_modules examples/*/pincer.lock.json

step() {
    local title="$1" dir="$2" cmd="$3"
    echo
    echo "${BOLD}${CYAN}== ${title} ==${RESET}"
    echo "$ ${cmd}"
    ( cd "$dir" && eval "$cmd" ) || true
    echo
    printf "Press Enter to continue... "
    read -r _
}

step "1/5 install the happy app" examples/happy "pincer install"
step "2/5 print the dependency tree" examples/happy "pincer tree"
step "3/5 explain a transitive dependency" examples/happy "pincer why ascii-util"
step "4/5 detect a version conflict" examples/conflict "pincer check"
step "5/5 detect a dependency cycle" examples/cycle "pincer check"

echo
echo "${GREEN}Demo complete.${RESET} Clean up with: rm -rf examples/*/pincer_modules examples/*/pincer.lock.json"
