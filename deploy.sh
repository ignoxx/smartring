#!/usr/bin/env bash
# Builds and (re)starts smartring in Docker.
# Frontend and backend are built sequentially to stay within low-RAM hosts (e.g. Raspberry Pi).
set -euo pipefail
cd "$(dirname "$0")"
STACK="${SMARTRING_STACK_DIR:-/opt/smartring}"

[ -s ~/.cargo/env ] && source ~/.cargo/env
[ -s ~/.nvm/nvm.sh ] && source ~/.nvm/nvm.sh
(cd web && npm ci --no-audit --no-fund && npm run build)
cargo build --release -p server

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp target/release/smartring deploy/Dockerfile "$tmp/"
sudo docker build -q -t smartring:latest "$tmp"

sudo mkdir -p "$STACK/data" "$STACK/backups"
sudo cp deploy/compose.yaml "$STACK/compose.yaml"
sudo docker compose -f "$STACK/compose.yaml" up -d
echo "deployed: http://127.0.0.1:8787"
