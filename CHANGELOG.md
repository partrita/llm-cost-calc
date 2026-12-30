# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project adheres to [Semantic Versioning](https://semver.org/).

## [0.2.0] - 2026-12-30

### Changed

- **Rewritten in pure Rust** — the CLI is now a single statically linked binary (x86_64 Linux musl, 705,144 B / 0.70 MB,
  stripped, static-pie) with **zero crate dependencies** (1 package in `Cargo.lock`; no C compiler, no Python runtime, no
  libc needed). The v0.1.0 Python implementation remains in git history at tag `v0.1.0`.
- CLI parity preserved 1:1: `report`, `models`, `version`, `--version`, `--help`, verbatim argparse help/usage texts,
  argparse error messages, option validation messages and exit codes (`0` ok · `1` input/pricing error or `--fail-over`
  exceeded · `2` invalid option / unwritable output), all three report formats, `--output` stderr notes and identical
  JSON structure, ordering and Python float formatting. Verified by a **506-case Python-vs-Rust parity harness: 506/506
  byte-identical** (stdout, stderr, exit code and generated files; 0 mismatches) — argparse surface, JSONL/NDJSON/CSV/JSON
  parsing with every alias, ~150 valid/invalid timestamp forms, directory walks (skipped dirs, symlinks, hidden dirs), 23
  invalid pricing files, aggregation/spike edge cases, 24 seeded fuzz logs × 5 option sets and 4 fuzz CSV tables.
- In-crate CPython-compatible components: `datetime.fromisoformat` port (`src/isodate.rs`), `csv.reader` port
  (`src/csv.rs`, excel dialect incl. line counting and lone-CR error), JSON parser/serializer with `JSONDecodeError`
  positions, unbounded ints and `repr(float)` (`src/json.rs`), Neumaier `sum`, `round(x, n)` and `%.4f`/`%g` formatting
  (`src/pyfmt.rs`), and `Path.read_text()` universal newlines.
- Deliberate difference: long options must be spelled out in full (argparse's unambiguous-prefix abbreviation is reported
  as `unrecognized arguments`). Known edge: JSON nested thousands of levels deep parses up to ~9,996 levels and then
  returns a clean error, while CPython raises an uncaught `RecursionError` above ~1,000–9,000 levels (both exit `1`).
- Performance: 3.1×–4.6× faster than v0.1.0 on 300k-record JSONL, 200k-row CSV, directory and custom-pricing reports;
  65×–79× faster on `models`/`version` startup (warm median of 3 runs, parity-checked). Loading uses a zero-allocation
  path for already-normalised JSON keys.
- Python packaging removed (`pyproject.toml`, `src/llm_cost_calc/`, pytest suite); the pytest suite (119 tests) was ported
  to Rust integration tests under `tests/` plus in-crate unit tests. Example reports regenerated with the v0.2.0 binary
  (version string only). `ci/ci.yml` is now a Rust CI workflow; README updated with Rust install, benchmark table and
  parity notes.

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
