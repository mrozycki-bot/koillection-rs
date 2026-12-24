#!/bin/sh
set -eu

# Installs the npm packages in the Playwright container, unless this package-lock.json is installed already
cd "$(dirname "$0")/.."
if ! cmp -s package-lock.json node_modules/.installed-lock; then
    npm ci --no-audit --no-fund
    cp package-lock.json node_modules/.installed-lock
fi
