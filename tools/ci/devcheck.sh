#!/usr/bin/env bash
# Quick, account-free checks. Never starts the app against a real user profile.
set -euo pipefail
cd "$(dirname "$0")/../.."
node --version
rustc --version
python3 --version
python3 -m unittest discover -s tools/ci -p 'test_*.py'
python3 tools/fixtures/contributor-demo/test_fixture.py
node tools/test_edition_ui.js
