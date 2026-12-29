# llm-cost-calc report

- **Tool**: llm-cost-calc 0.1.0
- **Inputs**: `examples/usage.jsonl` — 238 record(s), 2026-12-15 → 2026-12-26
- **Pricing**: builtin, updated 2026-12-29 — Reference list prices for illustration only - verify against the provider's official pricing page and override with --pricing FILE.

## Summary

| Metric | Value |
|---|---:|
| Total cost (USD) | $14.8539 |
| Cost without caching (USD) | $17.9347 |
| Prompt-cache savings (USD) | $3.0808 |
| Cache hit rate | 36.6% (2,805,962 / 7,666,644 input tokens) |
| Tokens | input 7,666,644 · cached 2,805,962 · output 907,840 |
| Spike days | 1 (>= 2x median of previous up to 7 active days, min history 2) |
| Spike excess cost (USD) | $2.6848 |

## Cost by model (6)

| Model | Records | Input tokens | Cached input | Output tokens | Cache hit rate | Cost (USD) | Cache savings (USD) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `claude-sonnet-4-5` | 43 | 1,503,060 | 505,113 | 172,944 | 33.6% | 5.7395 | 1.3638 |
| `claude-opus-4-5` | 16 | 506,624 | 199,823 | 74,900 | 39.4% | 3.5064 | 0.8992 |
| `o3` | 34 | 614,480 | 168,760 | 209,572 | 27.5% | 2.6524 | 0.2531 |
| `gpt-5` | 25 | 399,576 | 144,352 | 88,568 | 36.1% | 1.2228 | 0.1624 |
| `gemini-2.5-flash` | 70 | 3,057,064 | 1,224,625 | 195,484 | 40.1% | 1.1303 | 0.2755 |
| `gpt-5-mini` | 50 | 1,585,840 | 563,289 | 166,372 | 35.5% | 0.6025 | 0.1267 |

## Daily cost (12 day(s))

| Date | Records | Input tokens | Cached input | Output tokens | Cost (USD) | Baseline (USD) | Ratio | Spike |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| 2026-12-15 | 16 | 502,508 | 196,743 | 58,888 | 1.1532 | - | - |  |
| 2026-12-16 | 19 | 592,376 | 237,637 | 59,820 | 0.8514 | - | - |  |
| 2026-12-17 | 15 | 378,504 | 105,600 | 58,164 | 0.8124 | 1.0023 | 0.81x |  |
| 2026-12-18 | 16 | 514,872 | 217,814 | 54,940 | 0.7451 | 0.8514 | 0.88x |  |
| 2026-12-19 | 15 | 585,900 | 195,190 | 54,204 | 0.8510 | 0.8319 | 1.02x |  |
| 2026-12-20 | 19 | 575,156 | 187,674 | 87,248 | 1.1379 | 0.8510 | 1.34x |  |
| 2026-12-21 | 19 | 730,488 | 229,976 | 79,436 | 1.6298 | 0.8512 | 1.91x |  |
| 2026-12-22 | 54 | 1,683,796 | 556,901 | 210,580 | 3.5363 | 0.8514 | 4.15x | SPIKE |
| 2026-12-23 | 15 | 377,564 | 123,664 | 55,000 | 0.8401 | 0.8514 | 0.99x |  |
| 2026-12-24 | 18 | 662,444 | 302,970 | 73,544 | 1.1302 | 0.8510 | 1.33x |  |
| 2026-12-25 | 17 | 527,708 | 212,066 | 63,380 | 1.2580 | 1.1302 | 1.11x |  |
| 2026-12-26 | 15 | 535,328 | 239,727 | 52,636 | 0.9083 | 1.1379 | 0.80x |  |

## Spikes

| Date | Cost (USD) | Baseline (USD) | Ratio | Excess (USD) |
|---|---:|---:|---:|---:|
| 2026-12-22 | 3.5363 | 0.8514 | 4.15x | 2.6848 |
