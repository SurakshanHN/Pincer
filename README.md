# pincer

## The problem

Package managers look simple from the outside and are hard on the inside:
transitive dependencies pile up, version ranges disagree, and one bad package
can pull the whole install down. pincer keeps that pipeline small and
observable: a deterministic resolver, a readable dependency tree, and a
lockfile you can install from without resolving again.

## What pincer does

pincer resolves dependencies against a local fake registry, detects version
conflicts, missing packages and cycles, installs packages into
`./pincer_modules/`, and writes `pincer.lock.json`.

## Architecture

```
      ┌─────────┐
      │   CLI   │
      └────┬────┘
           ▼
      ┌──────────┐        ┌──────────────────┐
      │ resolver │◀───────│ registry/        │
      └────┬─────┘        │ index.json       │
           │              └──────────────────┘
     ┌─────┴─────┐
     ▼           ▼
┌───────────┐ ┌──────────┐
│ installer │ │ lockfile │
└─────┬─────┘ └────┬─────┘
      ▼            ▼
pincer_modules/  pincer.lock.json
```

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

Build once, then run the script:

```
cargo build --release
./demo.sh
```

Happy install (`pincer install` in `examples/happy`):

```
happy-app@0.1.0
└── http-lib@2.1.0
    ├── json-mini@1.1.0
    │   └── ascii-util@1.2.0
    └── url-parser@1.4.2
        └── percent-enc@1.1.0
            └── ascii-util@1.2.0
pincer ✔ wrote pincer.lock.json
pincer ✔ Installed 5 packages
```

Conflict detection (`pincer check` in `examples/conflict`, exits 1):

```
  ✘ Conflict on url-parser
     http-lib@2.1.0 needs ^1.3.0
     legacy-cli@1.0.0 needs ^2.0.0
pincer ✘ 1 problem(s) found
```

## Roadmap

- Remote registry support (HTTP index + package downloads)
- Local caching of downloaded packages
- Smarter resolver (backtracking, shared constraints across versions)
- Audit / security advisories
