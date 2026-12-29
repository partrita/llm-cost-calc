"""Aggregate usage records into per-model, per-day and spike summaries."""

from __future__ import annotations

import statistics
from dataclasses import dataclass

from . import __version__
from .parsing import UsageRecord
from .pricing import PricingTable


def _r6(value: float) -> float:
    rounded = round(float(value) + 0.0, 6)
    return 0.0 if rounded == 0 else rounded


def _r4(value: float) -> float:
    rounded = round(float(value) + 0.0, 4)
    return 0.0 if rounded == 0 else rounded


@dataclass(frozen=True)
class ModelRow:
    model: str
    pricing_key: str | None
    provider: str
    priced: bool
    records: int
    input_tokens: int
    cached_input_tokens: int
    output_tokens: int
    cost_usd: float
    cache_savings_usd: float

    @property
    def cache_hit_rate(self) -> float:
        return self.cached_input_tokens / self.input_tokens if self.input_tokens else 0.0


@dataclass(frozen=True)
class DayRow:
    date: str
    records: int
    input_tokens: int
    cached_input_tokens: int
    output_tokens: int
    cost_usd: float
    cache_savings_usd: float
    baseline_usd: float | None
    ratio: float | None
    is_spike: bool


@dataclass(frozen=True)
class Spike:
    date: str
    cost_usd: float
    baseline_usd: float
    ratio: float
    excess_usd: float


@dataclass(frozen=True)
class WarningItem:
    code: str
    message: str
    source: str | None = None
    line: int | None = None


@dataclass(frozen=True)
class Report:
    version: str
    pricing_source: str
    pricing_updated_at: str
    pricing_note: str
    pricing_model_count: int
    files: tuple[str, ...]
    record_count: int
    first_date: str
    last_date: str
    spike_factor: float
    window_days: int
    min_history: int
    total_cost_usd: float
    total_cache_savings_usd: float
    cost_without_cache_usd: float
    input_tokens: int
    cached_input_tokens: int
    output_tokens: int
    total_excess_usd: float
    models: tuple[ModelRow, ...]
    days: tuple[DayRow, ...]
    spikes: tuple[Spike, ...]
    warnings: tuple[WarningItem, ...]

    @property
    def cache_hit_rate(self) -> float:
        return self.cached_input_tokens / self.input_tokens if self.input_tokens else 0.0


def _detect_spikes(
    ordered_days: list[tuple[str, float]], factor: float, window_days: int, min_history: int
) -> list[tuple[float | None, float | None, bool]]:
    """Return (baseline, ratio, is_spike) for each day in ascending date order.

    Baseline = median cost of the previous up to ``window_days`` active days.
    A day is a spike when its cost is >= ``factor`` x baseline and baseline > 0.
    At least ``min_history`` prior active days are required before a baseline is computed.
    """
    result: list[tuple[float | None, float | None, bool]] = []
    for index, (_, cost) in enumerate(ordered_days):
        history = [c for _, c in ordered_days[max(0, index - window_days) : index]]
        baseline: float | None = None
        ratio: float | None = None
        is_spike = False
        if len(history) >= min_history:
            median = statistics.median(history)
            if median > 0:
                baseline = median
                ratio = cost / median
                if cost > 0 and cost >= factor * median:
                    is_spike = True
        result.append((baseline, ratio, is_spike))
    return result


def build_report(
    records: list[UsageRecord],
    pricing: PricingTable,
    files: list[str] | tuple[str, ...],
    *,
    spike_factor: float = 2.0,
    window_days: int = 7,
    min_history: int = 2,
) -> Report:
    """Build a full report from parsed usage records."""
    model_acc: dict[str, dict[str, object]] = {}
    day_acc: dict[str, dict[str, object]] = {}
    unknown_counts: dict[str, int] = {}
    unknown_first: dict[str, UsageRecord] = {}

    for record in records:
        key, _kind = pricing.resolve(record.model)
        if key is None:
            price = None
            unknown_counts[record.model] = unknown_counts.get(record.model, 0) + 1
            unknown_first.setdefault(record.model, record)
        else:
            price = pricing.models[key]

        cost = price.cost(record.input_tokens, record.cached_input_tokens, record.output_tokens) if price else 0.0
        savings = price.cache_savings(record.cached_input_tokens) if price else 0.0

        m = model_acc.setdefault(
            record.model,
            {
                "pricing_key": key,
                "provider": price.provider if price else "",
                "priced": price is not None,
                "records": 0,
                "input_tokens": 0,
                "cached_input_tokens": 0,
                "output_tokens": 0,
                "cost": 0.0,
                "savings": 0.0,
            },
        )
        m["records"] = int(m["records"]) + 1
        m["input_tokens"] = int(m["input_tokens"]) + record.input_tokens
        m["cached_input_tokens"] = int(m["cached_input_tokens"]) + record.cached_input_tokens
        m["output_tokens"] = int(m["output_tokens"]) + record.output_tokens
        m["cost"] = float(m["cost"]) + cost
        m["savings"] = float(m["savings"]) + savings

        d = day_acc.setdefault(
            record.date,
            {
                "records": 0,
                "input_tokens": 0,
                "cached_input_tokens": 0,
                "output_tokens": 0,
                "cost": 0.0,
                "savings": 0.0,
            },
        )
        d["records"] = int(d["records"]) + 1
        d["input_tokens"] = int(d["input_tokens"]) + record.input_tokens
        d["cached_input_tokens"] = int(d["cached_input_tokens"]) + record.cached_input_tokens
        d["output_tokens"] = int(d["output_tokens"]) + record.output_tokens
        d["cost"] = float(d["cost"]) + cost
        d["savings"] = float(d["savings"]) + savings

    models: list[ModelRow] = []
    for name, m in model_acc.items():
        models.append(
            ModelRow(
                model=name,
                pricing_key=m["pricing_key"],  # type: ignore[arg-type]
                provider=str(m["provider"]),
                priced=bool(m["priced"]),
                records=int(m["records"]),
                input_tokens=int(m["input_tokens"]),
                cached_input_tokens=int(m["cached_input_tokens"]),
                output_tokens=int(m["output_tokens"]),
                cost_usd=_r6(float(m["cost"])),
                cache_savings_usd=_r6(float(m["savings"])),
            )
        )
    models.sort(key=lambda row: (-row.cost_usd, row.model))

    day_names = sorted(day_acc)
    spike_results = _detect_spikes(
        [(day, float(day_acc[day]["cost"])) for day in day_names],
        spike_factor,
        window_days,
        min_history,
    )

    days: list[DayRow] = []
    spikes: list[Spike] = []
    for day, (baseline, ratio, is_spike) in zip(day_names, spike_results, strict=True):
        d = day_acc[day]
        cost = _r6(float(d["cost"]))
        baseline_r = _r6(baseline) if baseline is not None else None
        ratio_r = _r4(ratio) if ratio is not None else None
        days.append(
            DayRow(
                date=day,
                records=int(d["records"]),
                input_tokens=int(d["input_tokens"]),
                cached_input_tokens=int(d["cached_input_tokens"]),
                output_tokens=int(d["output_tokens"]),
                cost_usd=cost,
                cache_savings_usd=_r6(float(d["savings"])),
                baseline_usd=baseline_r,
                ratio=ratio_r,
                is_spike=is_spike,
            )
        )
        if is_spike and baseline_r is not None and ratio_r is not None:
            spikes.append(
                Spike(
                    date=day,
                    cost_usd=cost,
                    baseline_usd=baseline_r,
                    ratio=ratio_r,
                    excess_usd=_r6(cost - baseline_r),
                )
            )

    warnings: list[WarningItem] = []
    for name in sorted(unknown_counts):
        first = unknown_first[name]
        warnings.append(
            WarningItem(
                code="unknown-model",
                message=(
                    f"no price for model '{name}' ({unknown_counts[name]} record(s)); "
                    "its tokens are reported but cost and cache savings are $0 - add it with --pricing FILE"
                ),
                source=first.source,
                line=first.line,
            )
        )

    total_cost = _r6(sum(row.cost_usd for row in models))
    total_savings = _r6(sum(row.cache_savings_usd for row in models))
    total_input = sum(row.input_tokens for row in models)
    total_cached = sum(row.cached_input_tokens for row in models)
    total_output = sum(row.output_tokens for row in models)
    total_excess = _r6(sum(spike.excess_usd for spike in spikes))

    return Report(
        version=__version__,
        pricing_source=pricing.source,
        pricing_updated_at=pricing.updated_at,
        pricing_note=pricing.note,
        pricing_model_count=len(pricing.models),
        files=tuple(files),
        record_count=len(records),
        first_date=day_names[0],
        last_date=day_names[-1],
        spike_factor=spike_factor,
        window_days=window_days,
        min_history=min_history,
        total_cost_usd=total_cost,
        total_cache_savings_usd=total_savings,
        cost_without_cache_usd=_r6(total_cost + total_savings),
        input_tokens=total_input,
        cached_input_tokens=total_cached,
        output_tokens=total_output,
        total_excess_usd=total_excess,
        models=tuple(models),
        days=tuple(days),
        spikes=tuple(spikes),
        warnings=tuple(warnings),
    )
