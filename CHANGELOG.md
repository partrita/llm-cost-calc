# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project adheres to [Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-29

### Added

- `llm-cost-calc report FILE_OR_DIR...` — offline cost report over JSONL, NDJSON, CSV and JSON usage logs, including recursive directory input (`.venv`, `.git`, `node_modules`, caches skipped) and multiple inputs in one run.
- Flexibly named fields: canonical `timestamp`/`model`/`input_tokens`/`cached_input_tokens`/`output_tokens` plus aliases (`ts`, `date`, `prompt_tokens`, `cache_read_input_tokens`, `completion_tokens`, …), case-insensitive with `-`/space normalized; ISO-8601 dates and datetimes with offsets or `Z`; quoted thousands in CSV.
- Validation with `file:line` messages and exit code `1`: missing fields, non-integer or negative tokens, `cached_input_tokens > input_tokens`, invalid timestamps, malformed JSON/CSV, missing header columns, unsupported files, empty inputs.
- Built-in pricing table of 25 reference list-price entries (updated `2026-12-29`, USD per 1M tokens) across OpenAI, Anthropic and Google models; every report carries the "reference prices only — override with `--pricing`" note.
- `--pricing FILE` custom pricing JSON: `merge` (default; overrides/adds models, inherits provider when omitted) or `replace`; optional `cached_input` (defaults to `input`); strict validation of numbers, provider and `cached_input <= input`; clear `PricingError` messages.
- Model resolution: exact → case-insensitive → longest positive prefix match for dated model ids (`gpt-4o-mini-2024-07-18` → `gpt-4o-mini`, `claude-sonnet-4-5-20250929` → `claude-sonnet-4-5`). Unknown models are counted with `$0` cost and an `unknown-model` warning instead of failing.
- Cost math: `input_tokens` is the total input including cached tokens; per-record cost = uncached input × input rate + cached input × cached rate + output × output rate; prompt-cache savings = cached tokens × (input − cached rate); cost-without-cache total and cache hit rate in the summary.
- Daily spike detection: baseline is the median cost of the previous up to `--window-days` (default 7) active days, requires `--min-history` (default 2) prior active days and a positive baseline; a day is a spike when `cost >= --spike-factor × baseline` (default 2.0, must be > 1.0); report shows baseline, ratio and excess cost.
- Three report formats: terminal text (aligned tables), GitHub Step Summary-ready Markdown and JSON; `--output FILE` writes the report and prints a stderr note; `--fail-over USD` exits `1` (with the report still produced) when total cost exceeds the budget.
- `llm-cost-calc models [--pricing FILE] [--format text|json|markdown]`, `llm-cost-calc version`, `--version`.
- Exit codes: `0` success, `1` input/parsing error or `--fail-over` exceeded, `2` invalid option value or unwritable output path; option validation for `--spike-factor`, `--window-days`, `--min-history` and `--fail-over`.
- Demo assets: `examples/usage.jsonl` (238 records, 12 days, 6 models, cache hits, spike on 2026-12-22 at 4.15x), `examples/usage.csv` (16 records with aliased columns), `examples/pricing-custom.json`, `examples/run_demo.sh` and committed outputs `report.txt`, `report.md`, `report.json`, `report-csv.txt`, `models-custom.txt`.
- 115 pytest tests (pricing, parsing, report/spike logic, rendering, CLI exit codes, committed-example dogfood) and a CI workflow template in `ci/ci.yml` (Python 3.10–3.13, ruff, pytest, build, demo diff).

[0.1.0]: https://github.com/partrita/llm-cost-calc/releases/tag/v0.1.0
