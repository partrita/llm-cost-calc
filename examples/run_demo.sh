#!/usr/bin/env bash
# Regenerate the committed example reports from examples/usage.jsonl and examples/usage.csv.
# Used by CI to dogfood the CLI: after running, `git diff --exit-code -- examples/` must be clean.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ -n "${LLM_COST_CALC_BIN:-}" ]; then
  BIN="$LLM_COST_CALC_BIN"
elif command -v llm-cost-calc >/dev/null 2>&1; then
  BIN="llm-cost-calc"
elif [ -x target/release/llm-cost-calc ]; then
  BIN="target/release/llm-cost-calc"
else
  BIN="cargo run --quiet --release --"
fi

run() {
  # shellcheck disable=SC2086
  $BIN "$@"
}

run report examples/usage.jsonl --format text --output examples/report.txt
run report examples/usage.jsonl --format markdown --output examples/report.md
run report examples/usage.jsonl --format json --output examples/report.json
run report examples/usage.csv --format text --output examples/report-csv.txt
run models --pricing examples/pricing-custom.json > examples/models-custom.txt

echo "examples regenerated: report.txt report.md report.json report-csv.txt models-custom.txt"
