#!/usr/bin/env python3
"""Pin the Nix package to the latest stable Cîntec GitHub release."""

import base64
import json
import re
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.error import URLError
from urllib.request import urlopen


def main():
    url = "https://api.github.com/repos/PepsiCommunity/cintec/releases/latest"
    try:
        with urlopen(url, timeout=30) as response:
            release = json.load(response)
    except URLError as error:
        raise SystemExit(f"Could not fetch the latest Cîntec release: {error.reason}") from error

    tag = release["tag_name"]
    if not re.fullmatch(r"v[0-9]+(?:\.[0-9]+)+", tag):
        raise SystemExit(f"Unexpected release tag {tag!r}")
    version = tag[1:]
    assets = {asset["name"]: asset for asset in release["assets"]}
    hashes = {}
    for target in ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"):
        name = f"cintec-{version}-{target}.tar.gz"
        digest = assets.get(name, {}).get("digest") or ""
        if not re.fullmatch(r"sha256:[0-9a-f]{64}", digest):
            raise SystemExit(f"No SHA-256 digest for {name} in release {tag}")
        encoded = base64.b64encode(bytes.fromhex(digest.removeprefix("sha256:")))
        hashes[target] = "sha256-" + encoded.decode("ascii")

    path = Path(__file__).resolve().parents[1] / "nix" / "release.json"
    pin = json.dumps({"version": version, "hashes": hashes}, indent=2) + "\n"
    with TemporaryDirectory(dir=path.parent) as temp_dir:
        pending = Path(temp_dir) / path.name
        pending.write_text(pin, encoding="utf-8")
        pending.replace(path)
    print(f"Pinned Nix package to {tag}")


if __name__ == "__main__":
    main()
