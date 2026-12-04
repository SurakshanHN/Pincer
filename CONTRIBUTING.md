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

## Before every test

### Fresh-clone test

The usual way a demo dies is that it works on your machine and breaks on a clean checkout.

```bash
rm -rf /tmp/pincer-clone && git clone . /tmp/pincer-clone && cd /tmp/pincer-clone
cargo build --release && cargo test
./demo-shell.sh      # type: pincer init, pincer add http-lib, exit
cd -
```

If 5 downloads appear in the clone, the generated tarballs are committed and the demo is safe.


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