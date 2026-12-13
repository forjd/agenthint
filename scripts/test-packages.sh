#!/usr/bin/env bash
# Run after the Python build, from the repo root.
set -euo pipefail
root="$PWD"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

npm pack --pack-destination "$tmp"
python -m venv "$tmp/venv"
"$tmp/venv/bin/python" -m pip install --no-index dist-python/*.whl
version="$(python -c 'import tomllib; print(tomllib.load(open("crates/agenthint/Cargo.toml", "rb"))["package"]["version"])')"
# A publish dry run does not guarantee a reusable archive. Package in a fresh directory.
cargo package --locked -p agenthint --target-dir "$tmp/target"
tar xf "$tmp/target/package/agenthint-$version.crate" -C "$tmp"
cargo install --offline --locked --path "$tmp/agenthint-$version" --root "$tmp/rust"

cd "$tmp"
echo '{"private":true}' > package.json
npm install --offline --ignore-scripts --no-audit --no-fund ./agenthint-*.tgz
cat > consumer.mts <<'TS'
import { detectAgent } from "agenthint";
if (detectAgent({ env: { AI_AGENT: "roo" } }).agent !== "roo-code") throw Error("unexpected alias");
TS
"$root/node_modules/.bin/tsc" --strict --lib es2022 --skipLibCheck false --module nodenext consumer.mts
node consumer.mjs

for cli in node_modules/.bin/agenthint venv/bin/agenthint rust/bin/agenthint; do
  env -i PATH="$PATH" AI_AGENT=roo "$cli" doctor --json |
    python -c 'import json, sys; assert json.load(sys.stdin)["agent"] == "roo-code"'
done
