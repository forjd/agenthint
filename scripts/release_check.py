"""Check the exact package versions before a release or retry."""

import json
import sys
from pathlib import Path
from urllib.error import HTTPError
from urllib.parse import quote
from urllib.request import Request, urlopen


def published(registry, name, version):
    package = quote(name, safe="")
    release = quote(version, safe="")
    url = {
        "npm": f"https://registry.npmjs.org/{package}/{release}",
        "pypi": f"https://pypi.org/pypi/{package}/{release}/json",
        "crate": f"https://crates.io/api/v1/crates/{package}/{release}",
    }[registry]
    request = Request(url, headers={"User-Agent": "agenthint-release (https://github.com/forjd/agenthint)"})
    try:
        with urlopen(request, timeout=15) as response:
            data = json.load(response)
    except HTTPError as error:
        if error.code == 404:
            return False
        raise

    if registry == "pypi":
        found = data["info"]["version"]
    elif registry == "crate":
        found = data["version"]["num"]
    else:
        found = data["version"]
    if found != version:
        raise ValueError(f"{registry} returned {found}, expected {version}")
    return True


def main():
    import tomllib

    packages = {
        "npm": json.loads(Path("package.json").read_text(encoding="utf8")),
        "pypi": tomllib.loads(Path("pyproject.toml").read_text(encoding="utf8"))["project"],
        "crate": tomllib.loads(Path("crates/agenthint/Cargo.toml").read_text(encoding="utf8"))["package"],
    }
    for registry, package in packages.items():
        name, version = package["name"], package["version"]
        exists = published(registry, name, version)
        print(f"{registry}: {name}@{version} {'already published' if exists else 'ready to publish'}", file=sys.stderr)
        print(f"{registry}={'skip' if exists else 'publish'}")


if __name__ == "__main__":
    main()
