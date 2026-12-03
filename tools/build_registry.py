#!/usr/bin/env python3
"""Build deterministic package tarballs and update registry/index.json."""

import gzip
import hashlib
import io
import json
import os
import tarfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REGISTRY = os.path.join(ROOT, "registry")
INDEX = os.path.join(REGISTRY, "index.json")
PACKAGES = os.path.join(REGISTRY, "packages")

DESCRIPTIONS = {
    "ascii-util": "ASCII banner helpers.",
    "json-mini": "A tiny JSON encoder.",
    "percent-enc": "RFC 3986 percent encoding.",
    "url-parser": "A small URL splitter built on urllib.parse.",
    "http-lib": "Minimal HTTP/1.1 request helpers.",
    "legacy-cli": "Legacy CLI demo package.",
}

ASCII_UTIL = r'''"""ascii-util: ASCII banner helpers."""


def banner(text, width=40):
    width = max(width, len(text) + 4)
    line = "+" + "-" * (width - 2) + "+"
    body = "| " + text.center(width - 4) + " |"
    return "\n".join([line, body, line])
'''

JSON_MINI = r'''"""json-mini: tiny JSON encoder."""


def dumps(obj):
    if obj is None:
        return "null"
    if obj is True:
        return "true"
    if obj is False:
        return "false"
    if isinstance(obj, (int, float)):
        return repr(obj)
    if isinstance(obj, str):
        return _string(obj)
    if isinstance(obj, (list, tuple)):
        return "[" + ", ".join(dumps(x) for x in obj) + "]"
    if isinstance(obj, dict):
        items = sorted(obj.items())
        return "{" + ", ".join(_string(str(k)) + ": " + dumps(v) for k, v in items) + "}"
    raise TypeError("unsupported type: %r" % type(obj))


def _string(s):
    out = s.replace("\\", "\\\\").replace('"', '\\"')
    out = out.replace("\n", "\\n").replace("\t", "\\t")
    return '"' + out + '"'
'''

PERCENT_ENC = r'''"""percent-enc: RFC 3986 percent encoding."""

SAFE = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~"


def encode(text):
    out = []
    for ch in text:
        if ch in SAFE:
            out.append(ch)
        else:
            for byte in ch.encode("utf-8"):
                out.append("%%%02X" % byte)
    return "".join(out)
'''

URL_PARSER = r'''"""url-parser: small URL splitter built on urllib.parse."""

from urllib.parse import parse_qs, urlsplit


def parse(url):
    parts = urlsplit(url)
    return {
        "scheme": parts.scheme,
        "host": parts.hostname or "",
        "port": parts.port,
        "path": parts.path or "/",
        "query": parse_qs(parts.query),
        "fragment": parts.fragment,
    }
'''

HTTP_LIB = r'''"""http-lib: minimal HTTP/1.1 request builder."""

from urllib.parse import urlsplit


def get_request(url):
    parts = urlsplit(url)
    if parts.scheme not in ("http", "https"):
        raise ValueError("unsupported scheme: %s" % parts.scheme)
    host = parts.hostname or ""
    if parts.port:
        host += ":%d" % parts.port
    path = parts.path or "/"
    if parts.query:
        path += "?" + parts.query
    return "GET %s HTTP/1.1\r\nHost: %s\r\nConnection: close\r\n\r\n" % (path, host)
'''

MODULES = {
    ("ascii-util", "1.2.0"): ("ascii_util.py", ASCII_UTIL),
    ("json-mini", "1.1.0"): ("json_mini.py", JSON_MINI),
    ("percent-enc", "1.1.0"): ("percent_enc.py", PERCENT_ENC),
    ("url-parser", "1.4.2"): ("url_parser.py", URL_PARSER),
    ("http-lib", "2.1.0"): ("http_lib.py", HTTP_LIB),
}


def files_for(name, version, deps):
    description = DESCRIPTIONS.get(name, "Demo package for pincer.")
    files = {
        "README.md": "# %s@%s\n\n%s\n" % (name, version, description),
        "pincer-package.json": json.dumps(
            {"name": name, "version": version, "dependencies": deps},
            indent=2,
            sort_keys=True,
        )
        + "\n",
    }
    module = MODULES.get((name, version))
    if module:
        files[module[0]] = module[1]
    return files


def build_tarball(name, version, deps):
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w", format=tarfile.GNU_FORMAT) as tar:
        files = files_for(name, version, deps)
        for filename in sorted(files):
            data = files[filename].encode("utf-8")
            info = tarfile.TarInfo(filename)
            info.size = len(data)
            info.mtime = 0
            info.uid = 0
            info.gid = 0
            info.uname = ""
            info.gname = ""
            info.mode = 0o644
            tar.addfile(info, io.BytesIO(data))
    return gzip.compress(raw.getvalue(), compresslevel=9, mtime=0)


def main():
    with open(INDEX, encoding="utf-8") as handle:
        index = json.load(handle)

    os.makedirs(PACKAGES, exist_ok=True)
    count = 0
    for name in sorted(index):
        for version in sorted(index[name]):
            entry = index[name][version]
            deps = entry.get("dependencies", {})
            blob = build_tarball(name, version, deps)
            rel = "packages/%s-%s.tar.gz" % (name, version)
            with open(os.path.join(REGISTRY, rel), "wb") as handle:
                handle.write(blob)
            entry["tarball"] = rel
            entry["sha256"] = hashlib.sha256(blob).hexdigest()
            count += 1

    with open(INDEX, "w", encoding="utf-8") as handle:
        json.dump(index, handle, indent=2, sort_keys=True)
        handle.write("\n")
    print("built %d tarballs in %s" % (count, PACKAGES))


if __name__ == "__main__":
    main()
