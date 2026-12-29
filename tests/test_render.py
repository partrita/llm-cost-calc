import json

from llm_cost_calc.parsing import UsageRecord
from llm_cost_calc.pricing import ModelPrice, PricingTable, builtin_pricing
from llm_cost_calc.render import (
    render_json,
    render_markdown,
    render_models_json,
    render_models_markdown,
    render_models_text,
    render_text,
    report_to_dict,
)
from llm_cost_calc.report import build_report


def rec(date, model, input_tokens, cached, output_tokens):
    return UsageRecord(
        timestamp=f"{date}T10:00:00+09:00",
        date=date,
        model=model,
        input_tokens=input_tokens,
        cached_input_tokens=cached,
        output_tokens=output_tokens,
        source="synthetic.jsonl",
        line=1,
    )


def sample_report(with_warning=False, with_spike=True):
    pricing = PricingTable(
        models={"m-a": ModelPrice(10.0, 1.0, 20.0, provider="test")},
        updated_at="2026-12-29",
    )
    records = [
        rec("2026-12-01", "m-a", 1_000_000, 200_000, 100_000),
        rec("2026-12-02", "m-a", 1_000_000, 0, 100_000),
        rec("2026-12-03", "m-a", 1_000_000, 500_000, 100_000),
    ]
    if with_spike:
        records.append(rec("2026-12-04", "m-a", 8_000_000, 0, 100_000))
    if with_warning:
        records.append(rec("2026-12-05", "mystery-1", 1000, 0, 100))
    return build_report(records, pricing, ["synthetic.jsonl"], spike_factor=2.0, window_days=7, min_history=2)


def test_report_to_dict_structure():
    report = sample_report(with_warning=True)
    data = report_to_dict(report)
    assert data["tool"] == "llm-cost-calc"
    assert data["version"] == report.version
    assert data["pricing"]["source"] == "builtin"
    assert data["pricing"]["updated_at"] == "2026-12-29"
    assert data["inputs"] == {
        "files": ["synthetic.jsonl"],
        "records": 5,
        "first_date": "2026-12-01",
        "last_date": "2026-12-05",
    }
    assert data["options"] == {"spike_factor": 2.0, "window_days": 7, "min_history": 2}
    summary = data["summary"]
    assert summary["models"] == 2
    assert summary["days"] == 5
    assert summary["spikes"] == 1
    assert summary["input_tokens"] == 11_001_000
    assert data["models"][0]["model"] == "m-a"
    assert data["models"][0]["pricing_key"] == "m-a"
    assert data["models"][0]["priced"] is True
    assert data["models"][1]["priced"] is False
    assert data["spikes"][0]["date"] == "2026-12-04"
    assert data["days"][3]["is_spike"] is True
    assert data["warnings"][0]["code"] == "unknown-model"
    assert data["warnings"][0]["line"] == 1
    json.dumps(data)  # must be serialisable


def test_render_json_is_valid_deterministic_json():
    report = sample_report()
    first = render_json(report)
    second = render_json(report)
    assert first == second
    assert first.endswith("\n")
    parsed = json.loads(first)
    assert parsed == report_to_dict(report)


def test_render_text_contains_summary_and_tables():
    report = sample_report(with_warning=True)
    text = render_text(report)
    assert text.startswith(f"llm-cost-calc {report.version} · 1 file(s) · 5 record(s) · 2026-12-01 → 2026-12-05")
    assert "Summary" in text
    assert "Total cost" in text
    assert "Cache savings" in text
    assert "Models (2)" in text
    assert "m-a" in text
    assert "mystery-1" in text
    assert "Daily cost (5 day(s))" in text
    assert "SPIKE" in text
    assert "Spikes (>= 2x" in text
    assert "Warnings (1)" in text
    assert "[unknown-model] synthetic.jsonl:1:" in text
    assert text.endswith("\n")


def test_render_text_without_spikes_or_warnings():
    report = build_report(
        [rec("2026-12-01", "m-a", 1000, 0, 100)],
        PricingTable(models={"m-a": ModelPrice(1, 1, 1)}, updated_at="2026-12-29"),
        ["x.jsonl"],
    )
    text = render_text(report)
    assert "Spikes (>= 2x" in text
    assert "  none" in text
    assert "Warnings" not in text
    assert "SPIKE" not in text


def test_render_markdown_sections():
    report = sample_report(with_warning=True)
    markdown = render_markdown(report)
    assert markdown.startswith("# llm-cost-calc report")
    assert "## Summary" in markdown
    assert "| Total cost (USD) |" in markdown
    assert "## Cost by model (2)" in markdown
    assert "## Daily cost (5 day(s))" in markdown
    assert "## Spikes" in markdown
    assert "| 2026-12-04 |" in markdown
    assert "## Warnings (1)" in markdown
    assert "**unknown-model**" in markdown
    assert "`synthetic.jsonl:1`" in markdown
    assert markdown.endswith("\n")


def test_render_markdown_without_spikes_or_warnings():
    report = build_report(
        [rec("2026-12-01", "m-a", 1000, 0, 100)],
        PricingTable(models={"m-a": ModelPrice(1, 1, 1)}, updated_at="2026-12-29"),
        ["x.jsonl"],
    )
    markdown = render_markdown(report)
    assert "No daily cost reaches the spike threshold." in markdown
    assert "## Warnings" not in markdown


def test_models_rendering():
    pricing = builtin_pricing()
    text = render_models_text(pricing)
    assert "pricing: builtin" in text
    assert "MODEL" in text
    assert "INPUT $/1M" in text
    assert "gpt-5" in text
    assert "anthropic" in text

    markdown = render_models_markdown(pricing)
    assert markdown.startswith("# llm-cost-calc pricing table")
    assert "| `gpt-5` | openai | 1.25 | 0.125 | 10.00 |" in markdown

    data = json.loads(render_models_json(pricing))
    assert data["tool"] == "llm-cost-calc"
    assert data["pricing"]["models"] == len(pricing.models)
    first = data["models"][0]
    assert first == {
        "model": "gpt-5",
        "provider": "openai",
        "input_per_1m": 1.25,
        "cached_input_per_1m": 0.125,
        "output_per_1m": 10.0,
    }
