#!/usr/bin/env bash
# Run only against generated temporary profiles. No GitHub, CI, real AI, or LMS accounts.
# Requires a built devserver, Node+Playwright, Chromium and Python 3.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${CARGO_TARGET_DIR:=$PWD/tools/devserver/target}"
export CARGO_TARGET_DIR
bin="$CARGO_TARGET_DIR/release/devserver"
[[ -x "$bin" ]] || { echo "Build devserver first: cargo build --locked --release --manifest-path tools/devserver/Cargo.toml"; exit 1; }
node tools/backend_i18n.test.js
node tools/test_edition_ui.js
node tools/ui_language_smoke.js
node tools/chat_language_smoke.js
node tools/journal_locale_smoke.js
node tools/first_run_smoke.js
node tools/manual_quick_errors_smoke.js
node tools/source_formats_smoke.js
node tools/source_project_import_smoke.js
node tools/lms_archive_smoke.js
node tools/ollama_onboarding_smoke.js
node tools/teacher_analytics_smoke.js
node tools/journal_during_check_smoke.js
node tools/chat_docking_smoke.js
python3 tools/semantic_compare_smoke.py "$bin" --browser
