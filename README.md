# pincer

A minimal package manager prototype written in Rust. It resolves dependencies
against a local fake registry, detects version conflicts, missing packages and
cycles, installs packages into `./pincer_modules/`, and writes a lockfile.

## The problem

Package managers look simple from the outside and are hard on the inside:
transitive dependencies pile up, ranges disagree, and one bad package can pull
the whole install down. pincer keeps that pipeline small and observable: a
deterministic resolver, a readable dependency tree, and a lockfile you can
install from without resolving again.

## Architecture

```
pincer.json ──▶ resolver ──▶ Resolution ──┬──▶ installer ──▶ pincer_modules/<name>@<version>/
                  ▲                       └──▶ lockfile  ──▶ pincer.lock.json
                  │
          registry/index.json
```

- `src/registry.rs` — manifest + local registry loading
- `src/resolver.rs` — constraint collection, version picking, cycle detection
- `src/installer.rs` — creates install directories and prints trees
- `src/lockfile.rs` — reads/writes `pincer.lock.json`
- `src/main.rs` — clap CLI

## Usage

Run from a directory containing `pincer.json`:

```
pincer init              # create pincer.json (name = current dir, version 0.1.0)
pincer check             # resolve only, report problems
pincer install           # install + write pincer.lock.json
pincer install --frozen  # install exactly from pincer.lock.json
pincer tree              # print the dependency tree
pincer why <pkg>         # show chains that pull in <pkg>
```

The registry defaults to `../../registry`; override it with `PINCER_REGISTRY`.

## Demo

```
cargo build --release
cd examples/happy
../../target/release/pincer check
../../target/release/pincer install
../../target/release/pincer tree

cd ../conflict
../../target/release/pincer check    # exits 1 with a conflict report

cd ../cycle
../../target/release/pincer check    # exits 1 with the cycle path
```

## Roadmap

- Remote registry support (HTTP index + package downloads)
- Local caching of downloaded packages
- Smarter resolver (backtracking, shared constraints across versions)
