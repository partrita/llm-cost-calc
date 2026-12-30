# llm-cost-calc

[![CI](https://github.com/partrita/llm-cost-calc/actions/workflows/ci.yml/badge.svg)](https://github.com/partrita/llm-cost-calc/actions/workflows/ci.yml)
[![GitHub release](https://img.shields.io/github/v/release/partrita/llm-cost-calc?color=blue)](https://github.com/partrita/llm-cost-calc/releases)
[![Python 3.10+](https://img.shields.io/badge/python-3.10%2B-3776AB.svg?logo=python&logoColor=white)](pyproject.toml)
[![dependencies: none](https://img.shields.io/badge/dependencies-none-brightgreen.svg)](pyproject.toml)
[![License: MIT](https://img.shields.io/badge/license-MIT-yellow.svg)](LICENSE)

**Point it at your token usage logs. Get the bill, the prompt-cache savings and the day the bill tripled — offline, in one command.**

`llm-cost-calc` reads JSONL, NDJSON, CSV or JSON usage logs (one record per request), prices every record against a built-in reference table for OpenAI, Anthropic and Google models (or your own `--pricing` file), and prints:

- **estimated cost per model and per day** (USD),
- **prompt-cache savings** — what full-price input would have cost minus what cached input actually cost, plus the cache hit rate,
- **daily cost spikes** — days whose cost is at least `--spike-factor` (default 2.0x) the median of the previous up to 7 active days,
- reports as **terminal text**, **GitHub Step Summary-ready Markdown**, or **JSON**.

- **Zero runtime dependencies** — Python 3.10+ standard library only
- **Offline** — no API keys, no network calls, nothing leaves your machine
- **CI-ready exit codes** — `0` ok · `1` input error or `--fail-over` budget exceeded · `2` invalid option
- **Deterministic output** — no timestamps in reports, so `git diff --exit-code` makes a clean CI dogfood test

> The built-in prices are **reference list prices** (updated `2026-12-29`, USD per 1M tokens). They are meant for offline estimates — verify against the provider's official pricing page and override with `--pricing FILE` when your contract differs. Batch discounts, long-context surcharges and cache-write premiums are not modeled.

## Quick start

No install needed — run straight from git with [`uvx`](https://docs.astral.sh/uv/):

```bash
uvx --from git+https://github.com/partrita/llm-cost-calc \
  llm-cost-calc report usage.jsonl
```

Or install it:

```bash
pip install git+https://github.com/partrita/llm-cost-calc
# PyPI release is planned — until then install from git (or clone + pip install -e .)
```

Try the bundled demo log (238 requests over 12 days, cache hits, one spike day):

```bash
llm-cost-calc report examples/usage.jsonl               # terminal table
llm-cost-calc report examples/usage.jsonl --format markdown --output report.md
llm-cost-calc report examples/usage.jsonl --format json   # machine-readable
llm-cost-calc report examples/usage.jsonl --fail-over 10  # exit 1: total $14.85 > $10
llm-cost-calc report examples/usage.csv                   # CSV with aliased columns
llm-cost-calc models                                      # list the pricing table
llm-cost-calc models --pricing examples/pricing-custom.json
llm-cost-calc version
```

A directory argument is scanned recursively for `*.jsonl`, `*.ndjson`, `*.csv` and `*.json` (`.venv`, `.git`, `node_modules`, caches are skipped):

```bash
llm-cost-calc report ./logs --format markdown --output cost.md
```

## What goes in: usage log formats

One record per request (or per daily aggregate). Field names are matched case-insensitively, with `-`/space normalized to `_`, and these aliases are accepted:

| Canonical field | Required | Accepted aliases |
|---|---|---|
| `timestamp` | yes | `ts`, `time`, `datetime`, `created_at`, `date` — any ISO-8601 date or datetime (`2026-12-20`, `2026-12-20T09:15:00+09:00`, `...Z`) |
| `model` | yes | `model_name`, `model_id` |
| `input_tokens` | yes | `prompt_tokens`, `input`, `prompt` |
| `output_tokens` | yes | `completion_tokens`, `output`, `completion` |
| `cached_input_tokens` | no (0) | `cache_read_input_tokens`, `cache_read_tokens`, `cached_tokens`, `cache_read`, `cached_input` |

**Convention: `input_tokens` is the total input (prompt) tokens and already includes `cached_input_tokens`.** That matches OpenAI's `prompt_tokens` / `cached_tokens` shape. If your provider reports cached tokens *separately* (Anthropic's `input_tokens` excludes `cache_read_input_tokens`), add them together before logging:

```python
total_input = usage.input_tokens + usage.cache_read_input_tokens + usage.cache_creation_input_tokens
cached_input = usage.cache_read_input_tokens
```

`usage.jsonl` (one JSON object per line; extra keys such as `request_id` are ignored):

```json
{"timestamp": "2026-12-22T14:05:11+09:00", "model": "claude-sonnet-4-5", "input_tokens": 42000, "cached_input_tokens": 18000, "output_tokens": 2100, "request_id": "req_1234"}
```

`usage.csv` (header row with any accepted column names; quoted numbers like `"12,000"` are fine):

```csv
date,model,prompt_tokens,cached_tokens,completion_tokens
2026-12-27 09:14:03,gpt-4.1,"12,000",3000,500
```

`usage.json` may be a JSON array of records or `{"records": [...]}`.

Records whose `cached_input_tokens` exceed `input_tokens`, have negative tokens, or use an unknown date are rejected with `file:line` and exit code `1`.

## How the numbers are computed

For each record with a priced model (rates in USD per 1M tokens):

```
uncached_input   = input_tokens - cached_input_tokens
cost             = (uncached_input * input + cached_input * cached_input_rate + output_tokens * output) / 1,000,000
cache_savings    = cached_input_tokens * (input - cached_input_rate) / 1,000,000
cost_without_cache = total_cost + total_cache_savings
```

**Model matching** — exact id first, then case-insensitive, then the longest pricing key that is a prefix of the model id followed by `-`, `@` or `:` (so `gpt-4o-mini-2024-07-18` → `gpt-4o-mini` and `claude-sonnet-4-5-20250929` → `claude-sonnet-4-5`). A model that matches nothing is still reported (tokens counted) with cost `$0` and an `unknown-model` warning; it never fails the run.

**Daily spike detection** — days are the calendar date written in each timestamp (first `YYYY-MM-DD`, the log's local date). Active days are sorted; for each day the baseline is the **median cost of the previous up to `--window-days` (default 7) active days**. A day is a **spike** when at least `--min-history` (default 2) prior active days exist, the baseline is `> 0`, and `day_cost >= --spike-factor × baseline` (default `2.0`). The report shows baseline, ratio and excess cost (`cost - baseline`) for every spike day.

## CLI reference

```
llm-cost-calc report FILE_OR_DIR [FILE_OR_DIR ...]
    [--format text|json|markdown]   output format (default: text)
    [--pricing FILE]                custom pricing JSON merged over the built-in table
    [--spike-factor FLOAT]          default 2.0 (must be > 1.0)
    [--window-days N]               baseline window in active days, default 7
    [--min-history N]               prior active days needed before flagging, default 2
    [--fail-over USD]               exit 1 when total cost > USD (budget gate)
    [-o, --output FILE]             write the report to FILE instead of stdout

llm-cost-calc models [--pricing FILE] [--format text|json|markdown]
llm-cost-calc version
llm-cost-calc --version
```

| Exit code | Meaning |
|---|---|
| `0` | report produced (or `models` / `version` / `--help`), total cost within `--fail-over` if given |
| `1` | input not found, unsupported file, parse/validation error, invalid pricing file — **or** total cost above `--fail-over` (the report is still written) |
| `2` | invalid command-line option or unwritable `--output` path |

With `--output FILE` the report goes to the file and a one-line `wrote <format> report to <path>` note goes to stderr; stdout stays empty.

## Custom pricing (`--pricing FILE`)

Default `mode` is `merge`: entries override built-in models of the same id (inheriting the provider unless given) and add new ones. Use `"mode": "replace"` to price only the models in your file. `cached_input` is optional and defaults to `input`; `cached_input` cannot exceed `input`.

```json
{
  "updated_at": "2026-12-29",
  "mode": "merge",
  "models": {
    "gpt-5": {"provider": "openai", "input": 1.1, "cached_input": 0.11, "output": 8.8},
    "my-finetune-7b": {"provider": "internal", "input": 0.2, "cached_input": 0.1, "output": 0.6}
  }
}
```

A complete example is in [`examples/pricing-custom.json`](examples/pricing-custom.json); its `models` listing is committed as [`examples/models-custom.txt`](examples/models-custom.txt).

## The demo: actual output

[`examples/usage.jsonl`](examples/usage.jsonl) holds 238 synthetic requests from `2026-12-15` to `2026-12-26` across six models (`gpt-5`, `gpt-5-mini`, `o3`, `claude-sonnet-4-5`, `claude-opus-4-5`, `gemini-2.5-flash`), with prompt-cache hits and a busy day on `2026-12-22` (54 requests instead of ~16).

```text
$ llm-cost-calc report examples/usage.jsonl
llm-cost-calc 0.1.0 · 1 file(s) · 238 record(s) · 2026-12-15 → 2026-12-26
Pricing: builtin · updated 2026-12-29 · 25 models (override with --pricing FILE)
Note: Reference list prices for illustration only - verify against the provider's official pricing page and override with --pricing FILE.

Summary
  Total cost                $14.8539
  Cost without caching      $17.9347
  Cache savings             $3.0808  (cache hit rate 36.6% · 2,805,962 of 7,666,644 input tokens)
  Tokens                    input 7,666,644 · cached 2,805,962 · output 907,840
  Spikes                    1 day(s) at >= 2x (window 7, min history 2) · excess $2.6848

Models (6)
  MODEL              RECORDS      INPUT     CACHED   OUTPUT   HIT%  COST USD  SAVED USD
  -----------------  -------  ---------  ---------  -------  -----  --------  ---------
  claude-sonnet-4-5       43  1,503,060    505,113  172,944  33.6%    5.7395     1.3638
  claude-opus-4-5         16    506,624    199,823   74,900  39.4%    3.5064     0.8992
  o3                      34    614,480    168,760  209,572  27.5%    2.6524     0.2531
  gpt-5                   25    399,576    144,352   88,568  36.1%    1.2228     0.1624
  gemini-2.5-flash        70  3,057,064  1,224,625  195,484  40.1%    1.1303     0.2755
  gpt-5-mini              50  1,585,840    563,289  166,372  35.5%    0.6025     0.1267

Daily cost (12 day(s))
  DATE        REC      INPUT   CACHED   OUTPUT  COST USD  BASELINE  RATIO  FLAG
  ----------  ---  ---------  -------  -------  --------  --------  -----  -----
  2026-12-15   16    502,508  196,743   58,888    1.1532         -      -
  2026-12-16   19    592,376  237,637   59,820    0.8514         -      -
  2026-12-17   15    378,504  105,600   58,164    0.8124    1.0023  0.81x
  2026-12-18   16    514,872  217,814   54,940    0.7451    0.8514  0.88x
  2026-12-19   15    585,900  195,190   54,204    0.8510    0.8319  1.02x
  2026-12-20   19    575,156  187,674   87,248    1.1379    0.8510  1.34x
  2026-12-21   19    730,488  229,976   79,436    1.6298    0.8512  1.91x
  2026-12-22   54  1,683,796  556,901  210,580    3.5363    0.8514  4.15x  SPIKE
  2026-12-23   15    377,564  123,664   55,000    0.8401    0.8514  0.99x
  2026-12-24   18    662,444  302,970   73,544    1.1302    0.8510  1.33x
  2026-12-25   17    527,708  212,066   63,380    1.2580    1.1302  1.11x
  2026-12-26   15    535,328  239,727   52,636    0.9083    1.1379  0.80x

Spikes (>= 2x the median of the previous up to 7 active days, min history 2)
  DATE        COST USD  BASELINE  RATIO  EXCESS USD
  ----------  --------  --------  -----  ----------
  2026-12-22    3.5363    0.8514  4.15x      2.6848
```

The same run is committed verbatim as [`examples/report.txt`](examples/report.txt), [`examples/report.md`](examples/report.md) and [`examples/report.json`](examples/report.json). [`examples/report-csv.txt`](examples/report-csv.txt) is the report for the CSV example (`date`,`prompt_tokens`,`cached_tokens`,`completion_tokens` aliases, 16 requests, 4 models, no spikes).

JSON shape (`--format json`, abbreviated):

```json
{
  "tool": "llm-cost-calc",
  "version": "0.1.0",
  "pricing": {"source": "builtin", "updated_at": "2026-12-29", "models": 25, "note": "Reference list prices ..."},
  "inputs": {"files": ["examples/usage.jsonl"], "records": 238, "first_date": "2026-12-15", "last_date": "2026-12-26"},
  "options": {"spike_factor": 2.0, "window_days": 7, "min_history": 2},
  "summary": {"total_cost_usd": 14.853854, "total_cache_savings_usd": 3.080825, "cost_without_cache_usd": 17.934679,
              "input_tokens": 7666644, "cached_input_tokens": 2805962, "output_tokens": 907840,
              "cache_hit_rate": 0.365996, "models": 6, "days": 12, "spikes": 1, "spike_excess_usd": 2.684846},
  "models": [{"model": "claude-sonnet-4-5", "pricing_key": "claude-sonnet-4-5", "provider": "anthropic", "priced": true,
              "records": 43, "input_tokens": 1503060, "cached_input_tokens": 505113, "output_tokens": 172944,
              "cache_hit_rate": 0.336057, "cost_usd": 5.739491, "cache_savings_usd": 1.363775}],
  "days": [{"date": "2026-12-22", "records": 54, "input_tokens": 1683796, "cached_input_tokens": 556901,
            "output_tokens": 210580, "cost_usd": 3.536273, "cache_savings_usd": 0.630318,
            "baseline_usd": 0.851427, "ratio": 4.1533, "is_spike": true}],
  "spikes": [{"date": "2026-12-22", "cost_usd": 3.536273, "baseline_usd": 0.851427, "ratio": 4.1533, "excess_usd": 2.684846}],
  "warnings": []
}
```

### Built-in pricing table

`llm-cost-calc models` prints all 25 reference entries (USD per 1M tokens):

```text
llm-cost-calc 0.1.0 · pricing: builtin · updated 2026-12-29 · 25 models
Note: Reference list prices for illustration only - verify against the provider's official pricing page and override with --pricing FILE.

MODEL                  PROVIDER   INPUT $/1M  CACHED $/1M  OUTPUT $/1M
---------------------  ---------  ----------  -----------  -----------
gpt-5                  openai           1.25        0.125        10.00
gpt-5-mini             openai           0.25        0.025         2.00
gpt-5-nano             openai           0.05        0.005         0.40
gpt-4.1                openai           2.00         0.50         8.00
...
claude-opus-4-5        anthropic        5.00         0.50        25.00
claude-sonnet-4-5      anthropic        3.00         0.30        15.00
...
gemini-2.5-pro         google           1.25         0.31        10.00
gemini-2.5-flash       google           0.30        0.075         2.50
```

Families covered: OpenAI (`gpt-5`, `gpt-5-mini`, `gpt-5-nano`, `gpt-4.1`, `gpt-4.1-mini`, `gpt-4.1-nano`, `gpt-4o`, `gpt-4o-mini`, `o3`, `o3-mini`, `o4-mini`), Anthropic (`claude-opus-4-5`, `claude-sonnet-4-5`, `claude-haiku-4-5`, `claude-opus-4-1`, `claude-opus-4`, `claude-sonnet-4`, `claude-3-5-sonnet`, `claude-3-5-haiku`, `claude-3-haiku`), Google (`gemini-2.5-pro`, `gemini-2.5-flash`, `gemini-2.5-flash-lite`, `gemini-2.0-flash`, `gemini-2.0-flash-lite`).

## Use in CI

```yaml
- name: Estimate LLM cost and guard the budget
  run: |
    uvx --from git+https://github.com/partrita/llm-cost-calc \
      llm-cost-calc report usage/*.jsonl \
      --format markdown --output cost-report.md \
      --fail-over 50 --spike-factor 2.0

- name: Publish the cost report
  if: always()
  run: cat cost-report.md >> "$GITHUB_STEP_SUMMARY"
```

The step fails (exit 1) when the estimated cost exceeds `--fail-over`, and `cost-report.md` is ready for the job summary.

This repository keeps its workflow template in [`ci/ci.yml`](ci/ci.yml) (because the publishing token had no `workflows` scope). **Copy `ci/ci.yml` to `.github/workflows/ci.yml`** to enable it: ruff + pytest on Python 3.10–3.13, wheel/sdist build, and a dogfood step that runs `examples/run_demo.sh` and fails if the committed example reports are stale.

## Development

```bash
python -m venv .venv && . .venv/bin/activate
pip install -e ".[dev]"
ruff check .
pytest                 # 115 tests
bash examples/run_demo.sh   # regenerate the committed example reports
```

## How this project is tested

- Pricing: built-in sanity (cached ≤ input, providers), exact/casefold/prefix resolution incl. longest-prefix wins, merge/replace custom pricing, every validation error.
- Parsing: JSONL/NDJSON/CSV/JSON, every alias, timestamp variants, quoted CSV numbers, recursion and skipped dirs, line-numbered errors for bad tokens, timestamps, cached > input, malformed JSON and missing header columns.
- Report: formula checks, per-model/per-day aggregation, sorting, unknown-model warnings, spike median/window/min-history/boundary behaviour and zero-baseline guard.
- Rendering: text/Markdown/JSON structure and values, warnings and empty-spike cases, models listing in all formats.
- CLI: all exit codes (`0`/`1`/`2`), `--fail-over`, `--output`, invalid option values, `python -m llm_cost_calc`.
- Dogfood: the committed `examples/report.{txt,md,json}`, `report-csv.txt` and `models-custom.txt` must match fresh runs byte-for-byte.

## Roadmap

- [ ] `--since` / `--until` date filters and `--group-by week|month`
- [ ] Per-project / per-user cost breakdown from an arbitrary `--tag` field (e.g. `user_id`, `feature`)
- [ ] Anomaly baseline options: rolling mean, day-of-week adjusted median
- [ ] Optional cache-write (`cache_creation_input_tokens`) pricing
- [ ] `compare` subcommand: two periods or two pricing tables side by side
- [ ] `pricing update` helper that checks a local override file for missing models
- [ ] PyPI release (`pip install llm-cost-calc`)

## License

MIT © 2026 Taeyoon Kim — see [LICENSE](LICENSE).
