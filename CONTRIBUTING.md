# Contributing to pincer

Pincer is a small prototype package manager written in Rust. This file covers how to build and test it, how to change the registry safely, and a checklist to run before presenting a demo.

## Requirements

- Rust (stable) and cargo
- Python 3 (standard library only), used for the local registry server and `tools/build_registry.py`
- Internet on the first `cargo build`, to download crates

## Build and test

```bash
cargo build --release
cargo test
```

The binary is `target/release/pincer`. All tests must pass before you commit.

## Repo layout

```
src/            resolver, registry, installer, lockfile, audit, CLI
registry/       the fake registry: index.json + packages/*.tar.gz
examples/       happy (clean), conflict, cycle projects
tools/          build_registry.py (generates tarballs + hashes)
demo-shell.sh   interactive live demo (you type the commands)
AGENTS.md       rules for AI coding agents working on this repo
```

## Rules for code changes

- Follow `AGENTS.md` (allowed crates, size limit, interfaces).
- Do not change `resolver.rs` casually. It is the core, and everything else depends on it.
- Add new functions instead of changing existing signatures.
- No `unwrap()` or `expect()` outside tests.
- Existing command output (`check`, `tree`, `why`, `install`) should not change without updating the README and the demo script.

## Changing the registry

The registry is `registry/index.json` plus `registry/packages/*.tar.gz`. Never edit tarballs or hashes by hand.

1. Edit `registry/index.json` (add a package, version, or advisory).
2. Run `python3 tools/build_registry.py`.
3. Run it a second time and check that `git diff registry/` shows no further changes. Tarballs are deterministic, so hashes must be stable.
4. Commit `registry/packages/` too. If the tarballs are not committed, installs fail on a fresh clone.

Check that `.gitignore` does not exclude `*.tar.gz`:

```bash
grep -n "tar" .gitignore    # should print nothing
```

## Running pincer against a registry

`PINCER_REGISTRY` is either a directory or an `http(s)://` URL.

```bash
python3 -m http.server 8765 --directory registry >/dev/null 2>&1 &
sleep 1                                   # give the server a moment to start
export PINCER_REGISTRY=http://127.0.0.1:8765
./target/release/pincer list
kill %1
```

Commands: `init`, `list`, `add <pkg>[@range]`, `remove <pkg>`, `install [--frozen]`, `check`, `tree`, `why <pkg>`, `audit`.

## Before every demo

Do this on the machine you will present from, with internet on (cargo needs it).

### 1. Fresh-clone test

The usual way a demo dies is that it works on your machine and breaks on a clean checkout.

```bash
rm -rf /tmp/pincer-clone && git clone . /tmp/pincer-clone && cd /tmp/pincer-clone
cargo build --release && cargo test
./demo-shell.sh      # type: pincer init, pincer add http-lib, exit
cd -
```

If 5 downloads appear in the clone, the generated tarballs are committed and the demo is safe.

### 2. Checklist

- [ ] `git status` is clean and the latest working state is tagged (`git tag demo-safe-N`)
- [ ] `cargo build --release` and `cargo test` pass
- [ ] Fresh-clone test above passes
- [ ] `./demo-shell.sh` runs end to end once, typed by hand
- [ ] `pgrep -f http.server` shows nothing left over from earlier runs
- [ ] Terminal font is large, window is the size you will present in, and the tree does not wrap
- [ ] Colors and symbols (✔ ✘ ↓ ⚠) render in this terminal
- [ ] Notifications are off and the battery is charged
- [ ] A screen recording of one clean run exists as a backup

### 3. Run of show (about 5 minutes)

Type these in `./demo-shell.sh`. Lines marked ★ are the ones to pause on.

| Type | Say |
|---|---|
| `pincer add http-lib` (before `init`) | "No project yet, and it tells me what to do." Then `pincer init` |
| `pincer list` | "This is the registry, served over HTTP from my machine." |
| `pincer add http-lib` ★ | "Five real downloads, each SHA-256 verified. I asked for one package and got the whole tree." |
| `pincer why ascii-util` | "Two different chains pull this in." |
| `pincer add legacy-cli` ★ | "These two need incompatible versions, so it refuses and leaves my project untouched." Then `cat pincer.json` |
| `pincer remove http-lib` | "Everything it needed is cleaned up too." |
| `pincer add url-parser@~1.3.0` ★ | "I pinned an old version and it warns me immediately." Then `pincer audit` |
| `pincer remove url-parser` | |
| `tamper json-mini`, then `pincer add json-mini` ★ | "Now the registry is lying. The hash does not match, so pincer refuses and nothing is written to disk." Then `ls pincer_modules` and `untamper` |
| `pincer add json-mini`, `pincer add url-parser`, `pincer remove json-mini` ★ | "Removing json-mini keeps ascii-util, because url-parser's chain still needs it." |

If `ls pincer_modules` says "No such file", that is expected after the rejected install: nothing was installed.

### 4. Pitch

> "Every project depends on dozens of packages, and today a bad dependency fails silently: a version conflict, a circular reference, a known vulnerability, or a tampered download. Pincer is a package manager that checks all of that before anything touches your disk. It resolves the full dependency tree, refuses conflicts and cycles, warns about known advisories, and verifies every download by hash. Let me show you."

Closing line:

> "Today it runs against a local registry. Next: point it at any hosted registry, a smarter resolver that backtracks to find a working combination, and adapters for npm and crates.io."

### 5. Likely questions

- **Why not just use npm or cargo?** This is a prototype of the idea: validate and verify before install. The architecture is registry-agnostic, which is what the planned adapters are for.
- **Is the registry real?** It is a real HTTP registry with real tarballs, but a small one built for the demo, so it does not depend on venue Wi-Fi.
- **What about conflicts a human could solve?** Right now pincer reports them. Backtracking is the planned fix, and it is the main reason resolvers are hard.
- **Can I try it?** Yes. It is one `cargo build`, and the README has the demo steps.

## Troubleshooting

| Symptom | Cause and fix |
|---|---|
| `Connection refused` on `http://127.0.0.1:8765` | The registry server is not up yet, or was stopped. Start it and wait a second. `demo-shell.sh` does this for you. |
| `pincer: command not found` | You are outside `demo-shell.sh`. Use `./target/release/pincer` or run the demo shell, which adds it to PATH. |
| Port 8765 or 8766 already in use | A leftover server. Run `pkill -f "http.server 876"` and try again. |
| `sha256 mismatch` when you did not expect one | The registry copy is tampered or tarballs are out of date. Run `untamper`, or rebuild with `python3 tools/build_registry.py` and recommit. |
| Install works locally but fails on a fresh clone | `registry/packages/` was not committed, or `.gitignore` excludes `*.tar.gz`. |
| Tampering has no effect | Pincer skips packages that are already installed. Tamper the package you are about to add, not one already in `pincer_modules/`. |
| Broken demo minutes before presenting | `git checkout demo-safe-N` (latest good tag), rebuild, and rerun `./demo-shell.sh`. |

## Commit style

Short, conventional messages, for example `feat: add, remove, list, atomic incremental install` or `fix: verify all tarballs before extracting`. Tag known-good states as `demo-safe-N` so you can always return to a working demo.