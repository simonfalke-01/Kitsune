"""Verify that the Kitsune runtime and CLI share a release version."""

import argparse
import json
from pathlib import Path
import tomllib


def load_toml(path: Path) -> dict:
    return tomllib.loads(path.read_text(encoding="utf-8"))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", help="Require the published tag to be v<version>")
    args = parser.parse_args()

    root = Path(__file__).resolve().parents[2]
    version = load_toml(root / "Cargo.toml")["workspace"]["package"]["version"]
    for component in ("api", "cli", "orchestrator", "server"):
        package = load_toml(root / "crates" / f"kitsune-{component}" / "Cargo.toml")["package"]
        if package.get("version") != {"workspace": True}:
            raise SystemExit(f"kitsune-{component} must inherit the Cargo workspace version")

    web_version = json.loads((root / "web/package.json").read_text(encoding="utf-8"))["version"]
    if web_version != version:
        raise SystemExit(f"Web version {web_version} differs from Cargo workspace version {version}")
    if args.tag is not None and args.tag != f"v{version}":
        raise SystemExit(f"Release tag must match the shared version: v{version}")
    print(f"Kitsune components share version {version}")


if __name__ == "__main__":
    main()
