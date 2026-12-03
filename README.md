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

The registry defaults to `../../registry`; override it with `PINCER_REGISTRY`,
which accepts a directory path or an `http(s)://` URL.

## Demo

Run the interactive launcher:

```
cargo build --release
./demo-shell.sh
```

It serves the registry over HTTP and drops you into a scratch `my-app` directory
with `pincer` on `PATH`. Suggested sequence to type:

```
pincer init
pincer list
pincer add http-lib          # 5 real downloads
pincer why ascii-util
pincer add legacy-cli        # conflict, pincer.json untouched
pincer remove http-lib       # prunes everything
tamper json-mini
pincer add json-mini         # rejected, nothing written
untamper
pincer add json-mini         # installs 2
pincer add url-parser        # installs 2, ascii-util already there
pincer remove json-mini      # json-mini goes, ascii-util stays
```

`tamper <pkg>` serves a copy of the registry with that package's tarballs
corrupted; `untamper` switches back. `./demo.sh` is the scripted variant that
runs the same ideas without the interactive prompt.

## Security

- Every downloaded tarball is verified against its SHA-256 before extraction.
- `pincer.lock.json` records those hashes, and `install --frozen` verifies
  downloads against the lockfile rather than the registry.
- Extraction rejects absolute paths and `..` entries, so a malicious archive
  cannot write outside `pincer_modules/`.

## Roadmap

- Remote registry support (HTTP index + package downloads)
- Local caching of downloaded packages
- Smarter resolver (backtracking, shared constraints across versions)
- Audit / security advisories
