#!/usr/bin/env python3
"""Run the real functions from the packages pincer installed."""
import glob
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
for path in sorted(glob.glob(os.path.join(HERE, "pincer_modules", "*"))):
    sys.path.insert(0, path)

from ascii_util import banner
from json_mini import dumps
from percent_enc import encode
from url_parser import parse
from http_lib import get_request

print(banner("pincer"))
print(dumps({"packages": 5, "ok": True}))
print(encode("hello world/π"))
print(parse("https://example.com:8080/a/b?q=1#top"))
print(repr(get_request("http://example.com/api?x=1")))
