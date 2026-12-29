"""Render reports and the pricing table as text, Markdown or JSON."""

from __future__ import annotations

import json

from . import __version__
from .pricing import PricingTable
from .report import Report


def _r6(value: float) -> float:
    rounded = round(float(value) + 0.0, 6)
    return 0.0 if rounded == 0 else rounded


def _r4(value: float) -> float:
    rounded = round(float(value) + 0.0, 4)
    return 0.0 if rounded == 0 else rounded


def _fmt_int(value: int) -> str:
    return f"{value:,}"


def _fmt_usd(value: float, places: int = 4) -> str:
    return f"{value:,.{places}f}"


def _fmt_pct(value: float) -> str:
    return f"{value * 100:.1f}%"


def _fmt_rate(value: float) -> str:
    text = f"{value:.5f}".rstrip("0")
    if text.endswith("."):
        text += "00"
    elif len(text.split(".")[1]) == 1:
        text += "0"
    return text


def _table(headers: list[str], rows: list[list[str]], align: list[str]) -> list[str]:
    widths = [len(h) for h in headers]
    for row in rows:
        for index, cell in enumerate(row):
            widths[index] = max(widths[index], len(cell))

    def fmt_row(cells: list[str]) -> str:
        parts = [
            cell.ljust(widths[i]) if align[i] == "l" else cell.rjust(widths[i])
            for i, cell in enumerate(cells)
        ]
        return "  ".join(parts).rstrip()

    lines = [fmt_row(headers), "  ".join("-" * width for width in widths)]
    lines.extend(fmt_row(row) for row in rows)
    return lines


def report_to_dict(report: Report) -> dict:
    """Convert a Report into a JSON-serialisable dictionary."""
    return {
        "tool": "llm-cost-calc",
        "version": report.version,
        "pricing": {
            "source": report.pricing_source,
            "updated_at": report.pricing_updated_at,
            "models": report.pricing_model_count,
            "note": report.pricing_note,
        },
        "inputs": {
            "files": list(report.files),
            "records": report.record_count,
            "first_date": report.first_date,
            "last_date": report.last_date,
        },
        "options": {
            "spike_factor": report.spike_factor,
            "window_days": report.window_days,
            "min_history": report.min_history,
        },
        "summary": {
            "total_cost_usd": _r6(report.total_cost_usd),
            "total_cache_savings_usd": _r6(report.total_cache_savings_usd),
            "cost_without_cache_usd": _r6(report.cost_without_cache_usd),
            "input_tokens": report.input_tokens,
            "cached_input_tokens": report.cached_input_tokens,
            "output_tokens": report.output_tokens,
            "cache_hit_rate": _r6(report.cache_hit_rate),
            "models": len(report.models),
            "days": len(report.days),
            "spikes": len(report.spikes),
            "spike_excess_usd": _r6(report.total_excess_usd),
        },
        "models": [
            {
                "model": row.model,
                "pricing_key": row.pricing_key,
                "provider": row.provider,
                "priced": row.priced,
                "records": row.records,
                "input_tokens": row.input_tokens,
                "cached_input_tokens": row.cached_input_tokens,
                "output_tokens": row.output_tokens,
                "cache_hit_rate": _r6(row.cache_hit_rate),
                "cost_usd": _r6(row.cost_usd),
                "cache_savings_usd": _r6(row.cache_savings_usd),
            }
            for row in report.models
        ],
        "days": [
            {
                "date": day.date,
                "records": day.records,
                "input_tokens": day.input_tokens,
                "cached_input_tokens": day.cached_input_tokens,
                "output_tokens": day.output_tokens,
                "cost_usd": _r6(day.cost_usd),
                "cache_savings_usd": _r6(day.cache_savings_usd),
                "baseline_usd": _r6(day.baseline_usd) if day.baseline_usd is not None else None,
                "ratio": _r4(day.ratio) if day.ratio is not None else None,
                "is_spike": day.is_spike,
            }
            for day in report.days
        ],
        "spikes": [
            {
                "date": spike.date,
                "cost_usd": _r6(spike.cost_usd),
                "baseline_usd": _r6(spike.baseline_usd),
                "ratio": _r4(spike.ratio),
                "excess_usd": _r6(spike.excess_usd),
            }
            for spike in report.spikes
        ],
        "warnings": [
            {
                "code": warning.code,
                "message": warning.message,
                "source": warning.source,
                "line": warning.line,
            }
            for warning in report.warnings
        ],
    }


def render_json(report: Report) -> str:
    return json.dumps(report_to_dict(report), indent=2, ensure_ascii=False) + "\n"


def render_text(report: Report) -> str:
    lines: list[str] = []
    lines.append(
        f"llm-cost-calc {report.version} · {len(report.files)} file(s) · {report.record_count} record(s) · "
        f"{report.first_date} → {report.last_date}"
    )
    lines.append(
        f"Pricing: {report.pricing_source} · updated {report.pricing_updated_at} · "
        f"{report.pricing_model_count} models (override with --pricing FILE)"
    )
    lines.append(f"Note: {report.pricing_note}")
    lines.append("")

    lines.append("Summary")
    lines.append(f"  Total cost                ${_fmt_usd(report.total_cost_usd)}")
    lines.append(f"  Cost without caching      ${_fmt_usd(report.cost_without_cache_usd)}")
    lines.append(
        f"  Cache savings             ${_fmt_usd(report.total_cache_savings_usd)}  "
        f"(cache hit rate {_fmt_pct(report.cache_hit_rate)} · "
        f"{_fmt_int(report.cached_input_tokens)} of {_fmt_int(report.input_tokens)} input tokens)"
    )
    lines.append(
        f"  Tokens                    input {_fmt_int(report.input_tokens)} · "
        f"cached {_fmt_int(report.cached_input_tokens)} · output {_fmt_int(report.output_tokens)}"
    )
    lines.append(
        f"  Spikes                    {len(report.spikes)} day(s) at >= {report.spike_factor:g}x "
        f"(window {report.window_days}, min history {report.min_history}) · excess ${_fmt_usd(report.total_excess_usd)}"
    )
    lines.append("")

    lines.append(f"Models ({len(report.models)})")
    header = ["MODEL", "RECORDS", "INPUT", "CACHED", "OUTPUT", "HIT%", "COST USD", "SAVED USD"]
    align = ["l", "r", "r", "r", "r", "r", "r", "r"]
    rows: list[list[str]] = []
    for row in report.models:
        rows.append(
            [
                row.model,
                _fmt_int(row.records),
                _fmt_int(row.input_tokens),
                _fmt_int(row.cached_input_tokens),
                _fmt_int(row.output_tokens),
                _fmt_pct(row.cache_hit_rate),
                _fmt_usd(row.cost_usd),
                _fmt_usd(row.cache_savings_usd),
            ]
        )
    lines.extend("  " + line for line in _table(header, rows, align))
    lines.append("")

    lines.append(f"Daily cost ({len(report.days)} day(s))")
    header = ["DATE", "REC", "INPUT", "CACHED", "OUTPUT", "COST USD", "BASELINE", "RATIO", "FLAG"]
    align = ["l", "r", "r", "r", "r", "r", "r", "r", "l"]
    rows = []
    for day in report.days:
        rows.append(
            [
                day.date,
                _fmt_int(day.records),
                _fmt_int(day.input_tokens),
                _fmt_int(day.cached_input_tokens),
                _fmt_int(day.output_tokens),
                _fmt_usd(day.cost_usd),
                "-" if day.baseline_usd is None else _fmt_usd(day.baseline_usd),
                "-" if day.ratio is None else f"{day.ratio:.2f}x",
                "SPIKE" if day.is_spike else "",
            ]
        )
    lines.extend("  " + line for line in _table(header, rows, align))
    lines.append("")

    lines.append(
        f"Spikes (>= {report.spike_factor:g}x the median of the previous up to {report.window_days} active days, "
        f"min history {report.min_history})"
    )
    if report.spikes:
        header = ["DATE", "COST USD", "BASELINE", "RATIO", "EXCESS USD"]
        align = ["l", "r", "r", "r", "r"]
        rows = [
            [
                spike.date,
                _fmt_usd(spike.cost_usd),
                _fmt_usd(spike.baseline_usd),
                f"{spike.ratio:.2f}x",
                _fmt_usd(spike.excess_usd),
            ]
            for spike in report.spikes
        ]
        lines.extend("  " + line for line in _table(header, rows, align))
    else:
        lines.append("  none")
    lines.append("")

    if report.warnings:
        lines.append(f"Warnings ({len(report.warnings)})")
        for warning in report.warnings:
            location = ""
            if warning.source:
                location = f"{warning.source}:{warning.line}: " if warning.line else f"{warning.source}: "
            lines.append(f"  [{warning.code}] {location}{warning.message}")
        lines.append("")

    return "\n".join(lines).rstrip("\n") + "\n"


def render_markdown(report: Report) -> str:
    lines: list[str] = []
    lines.append("# llm-cost-calc report")
    lines.append("")
    lines.append(f"- **Tool**: llm-cost-calc {report.version}")
    files = ", ".join(f"`{name}`" for name in report.files)
    lines.append(
        f"- **Inputs**: {files} — {report.record_count} record(s), {report.first_date} → {report.last_date}"
    )
    lines.append(
        f"- **Pricing**: {report.pricing_source}, updated {report.pricing_updated_at} — {report.pricing_note}"
    )
    lines.append("")
    lines.append("## Summary")
    lines.append("")
    lines.append("| Metric | Value |")
    lines.append("|---|---:|")
    lines.append(f"| Total cost (USD) | ${_fmt_usd(report.total_cost_usd)} |")
    lines.append(f"| Cost without caching (USD) | ${_fmt_usd(report.cost_without_cache_usd)} |")
    lines.append(f"| Prompt-cache savings (USD) | ${_fmt_usd(report.total_cache_savings_usd)} |")
    lines.append(f"| Cache hit rate | {_fmt_pct(report.cache_hit_rate)} ({_fmt_int(report.cached_input_tokens)} / {_fmt_int(report.input_tokens)} input tokens) |")
    lines.append(
        f"| Tokens | input {_fmt_int(report.input_tokens)} · cached {_fmt_int(report.cached_input_tokens)} · output {_fmt_int(report.output_tokens)} |"
    )
    lines.append(
        f"| Spike days | {len(report.spikes)} (>= {report.spike_factor:g}x median of previous up to {report.window_days} active days, min history {report.min_history}) |"
    )
    lines.append(f"| Spike excess cost (USD) | ${_fmt_usd(report.total_excess_usd)} |")
    lines.append("")
    lines.append(f"## Cost by model ({len(report.models)})")
    lines.append("")
    lines.append("| Model | Records | Input tokens | Cached input | Output tokens | Cache hit rate | Cost (USD) | Cache savings (USD) |")
    lines.append("|---|---:|---:|---:|---:|---:|---:|---:|")
    for row in report.models:
        lines.append(
            f"| `{row.model}` | {_fmt_int(row.records)} | {_fmt_int(row.input_tokens)} | "
            f"{_fmt_int(row.cached_input_tokens)} | {_fmt_int(row.output_tokens)} | "
            f"{_fmt_pct(row.cache_hit_rate)} | {_fmt_usd(row.cost_usd)} | {_fmt_usd(row.cache_savings_usd)} |"
        )
    lines.append("")
    lines.append(f"## Daily cost ({len(report.days)} day(s))")
    lines.append("")
    lines.append("| Date | Records | Input tokens | Cached input | Output tokens | Cost (USD) | Baseline (USD) | Ratio | Spike |")
    lines.append("|---|---:|---:|---:|---:|---:|---:|---:|---|")
    for day in report.days:
        baseline = "-" if day.baseline_usd is None else _fmt_usd(day.baseline_usd)
        ratio = "-" if day.ratio is None else f"{day.ratio:.2f}x"
        lines.append(
            f"| {day.date} | {_fmt_int(day.records)} | {_fmt_int(day.input_tokens)} | "
            f"{_fmt_int(day.cached_input_tokens)} | {_fmt_int(day.output_tokens)} | "
            f"{_fmt_usd(day.cost_usd)} | {baseline} | {ratio} | {'SPIKE' if day.is_spike else ''} |"
        )
    lines.append("")
    lines.append("## Spikes")
    lines.append("")
    if report.spikes:
        lines.append("| Date | Cost (USD) | Baseline (USD) | Ratio | Excess (USD) |")
        lines.append("|---|---:|---:|---:|---:|")
        for spike in report.spikes:
            lines.append(
                f"| {spike.date} | {_fmt_usd(spike.cost_usd)} | {_fmt_usd(spike.baseline_usd)} | "
                f"{spike.ratio:.2f}x | {_fmt_usd(spike.excess_usd)} |"
            )
    else:
        lines.append("No daily cost reaches the spike threshold.")
    lines.append("")
    if report.warnings:
        lines.append(f"## Warnings ({len(report.warnings)})")
        lines.append("")
        for warning in report.warnings:
            where = f" (`{warning.source}:{warning.line}`)" if warning.source and warning.line else ""
            lines.append(f"- **{warning.code}**{where} — {warning.message}")
        lines.append("")
    return "\n".join(lines).rstrip("\n") + "\n"


def models_to_dict(pricing: PricingTable) -> dict:
    return {
        "tool": "llm-cost-calc",
        "version": __version__,
        "pricing": {
            "source": pricing.source,
            "updated_at": pricing.updated_at,
            "models": len(pricing.models),
            "note": pricing.note,
        },
        "models": [
            {
                "model": name,
                "provider": pricing.models[name].provider,
                "input_per_1m": pricing.models[name].input,
                "cached_input_per_1m": pricing.models[name].cached_input,
                "output_per_1m": pricing.models[name].output,
            }
            for name in pricing.sorted_names()
        ],
    }


def render_models_text(pricing: PricingTable) -> str:
    names = pricing.sorted_names()
    lines = [
        f"llm-cost-calc {__version__} · pricing: {pricing.source} · updated {pricing.updated_at} · {len(names)} models",
        f"Note: {pricing.note}",
        "",
    ]
    header = ["MODEL", "PROVIDER", "INPUT $/1M", "CACHED $/1M", "OUTPUT $/1M"]
    align = ["l", "l", "r", "r", "r"]
    rows = [
        [
            name,
            pricing.models[name].provider,
            _fmt_rate(pricing.models[name].input),
            _fmt_rate(pricing.models[name].cached_input),
            _fmt_rate(pricing.models[name].output),
        ]
        for name in names
    ]
    lines.extend(_table(header, rows, align))
    return "\n".join(lines).rstrip("\n") + "\n"


def render_models_markdown(pricing: PricingTable) -> str:
    names = pricing.sorted_names()
    lines = [
        "# llm-cost-calc pricing table",
        "",
        f"- **Source**: {pricing.source}",
        f"- **Updated**: {pricing.updated_at}",
        f"- **Models**: {len(names)}",
        f"- **Note**: {pricing.note}",
        "",
        "| Model | Provider | Input $/1M | Cached input $/1M | Output $/1M |",
        "|---|---|---:|---:|---:|",
    ]
    for name in names:
        price = pricing.models[name]
        lines.append(
            f"| `{name}` | {price.provider} | {_fmt_rate(price.input)} | "
            f"{_fmt_rate(price.cached_input)} | {_fmt_rate(price.output)} |"
        )
    return "\n".join(lines).rstrip("\n") + "\n"


def render_models_json(pricing: PricingTable) -> str:
    return json.dumps(models_to_dict(pricing), indent=2, ensure_ascii=False) + "\n"
