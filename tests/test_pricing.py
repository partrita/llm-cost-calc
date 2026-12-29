import json

import pytest

from llm_cost_calc.pricing import (
    PRICING_NOTE,
    PRICING_UPDATED_AT,
    ModelPrice,
    PricingError,
    PricingTable,
    builtin_pricing,
    load_pricing_file,
)


def test_builtin_table_has_reference_metadata():
    table = builtin_pricing()
    assert table.source == "builtin"
    assert table.updated_at == PRICING_UPDATED_AT
    assert table.note == PRICING_NOTE
    assert "reference" in table.note.lower()
    assert "--pricing" in table.note
    assert len(table.models) >= 20


def test_builtin_models_cover_major_providers():
    table = builtin_pricing()
    providers = {price.provider for price in table.models.values()}
    assert providers == {"openai", "anthropic", "google"}
    for name in ("gpt-5", "gpt-4o", "claude-sonnet-4-5", "gemini-2.5-pro"):
        assert name in table.models


def test_builtin_prices_are_sane():
    for name, price in builtin_pricing().models.items():
        assert price.input >= 0, name
        assert price.output >= 0, name
        assert 0 <= price.cached_input <= price.input, name


def test_builtin_returns_fresh_copy():
    first = builtin_pricing()
    first.models.pop("gpt-5")
    assert "gpt-5" in builtin_pricing().models


def test_resolve_exact_casefold_prefix_and_unknown():
    table = builtin_pricing()
    assert table.resolve("gpt-5") == ("gpt-5", "exact")
    assert table.resolve("GPT-5") == ("gpt-5", "casefold")
    assert table.resolve("gpt-5-2026-01-01") == ("gpt-5", "prefix")
    assert table.resolve("gpt-4o-mini-2024-07-18") == ("gpt-4o-mini", "prefix")
    assert table.resolve("claude-sonnet-4-5-20250929") == ("claude-sonnet-4-5", "prefix")
    assert table.resolve("claude-opus-4-5@20251101") == ("claude-opus-4-5", "prefix")
    assert table.resolve("o3-mini-2025-01-31") == ("o3-mini", "prefix")
    assert table.resolve("o3-deep-research") == ("o3", "prefix")
    assert table.resolve("totally-unknown-model") == (None, None)
    assert table.resolve("gpt-50") == (None, None)


def test_resolve_prefers_longest_prefix():
    table = PricingTable(
        models={
            "claude": ModelPrice(1, 0.1, 2),
            "claude-sonnet": ModelPrice(3, 0.3, 15),
            "claude-sonnet-4": ModelPrice(4, 0.4, 16),
        },
        updated_at="2026-01-01",
    )
    assert table.resolve("claude-sonnet-4-20260101") == ("claude-sonnet-4", "prefix")
    assert table.resolve("claude-sonnet-20260101") == ("claude-sonnet", "prefix")


def test_model_price_cost_and_savings():
    price = ModelPrice(input=2.5, cached_input=1.25, output=10.0)
    assert price.cost(1_000_000, 0, 0) == pytest.approx(2.5)
    assert price.cost(1_000_000, 400_000, 1_000_000) == pytest.approx(0.6 * 2.5 + 0.4 * 1.25 + 10.0)
    assert price.cache_savings(400_000) == pytest.approx(0.5)
    assert price.cache_savings(0) == 0.0


def test_model_price_savings_zero_when_no_discount():
    price = ModelPrice(input=1.0, cached_input=1.0, output=2.0)
    assert price.cache_savings(500_000) == 0.0


def test_load_pricing_merge_overrides_and_adds(tmp_path):
    path = tmp_path / "pricing.json"
    path.write_text(
        json.dumps(
            {
                "updated_at": "2026-12-30",
                "mode": "merge",
                "models": {
                    "gpt-5": {"input": 1.0, "cached_input": 0.1, "output": 8.0},
                    "my-model": {"input": 0.2, "output": 0.6, "provider": "internal"},
                },
            }
        ),
        encoding="utf-8",
    )
    table = load_pricing_file(path)
    assert table.source == str(path)
    assert table.updated_at == "2026-12-30"
    assert table.models["gpt-5"].input == 1.0
    assert table.models["gpt-5"].provider == "openai"
    assert table.models["my-model"].cached_input == 0.2  # defaults to input
    assert table.models["my-model"].provider == "internal"
    assert "claude-sonnet-4-5" in table.models
    assert table.resolve("my-model-2026") == ("my-model", "prefix")


def test_load_pricing_merge_keeps_base_updated_at_and_note(tmp_path):
    path = tmp_path / "pricing.json"
    path.write_text(json.dumps({"models": {"new-model": {"input": 1, "output": 2}}}), encoding="utf-8")
    table = load_pricing_file(path)
    assert table.updated_at == PRICING_UPDATED_AT
    assert table.note == PRICING_NOTE
    assert table.models["new-model"].provider == "custom"


def test_load_pricing_replace_mode_drops_builtin(tmp_path):
    path = tmp_path / "pricing.json"
    path.write_text(
        json.dumps(
            {
                "mode": "replace",
                "models": {"only-model": {"input": 1, "cached_input": 0.5, "output": 2}},
            }
        ),
        encoding="utf-8",
    )
    table = load_pricing_file(path)
    assert set(table.models) == {"only-model"}
    assert table.updated_at == "unknown"


@pytest.mark.parametrize(
    ("payload", "fragment"),
    [
        ("not json", "invalid JSON"),
        ("[]", "top-level"),
        ('{"models": {}}', "non-empty"),
        ('{"models": {"x": 1}}', "must be an object"),
        ('{"models": {"x": {"input": 1}}}', "missing required key 'output'"),
        ('{"models": {"x": {"output": 1}}}', "missing required key 'input'"),
        ('{"models": {"x": {"input": -1, "output": 1}}}', ">= 0"),
        ('{"models": {"x": {"input": "1", "output": 1}}}', "must be a number"),
        ('{"models": {"x": {"input": true, "output": 1}}}', "must be a number"),
        ('{"models": {"x": {"input": 1, "output": 1, "cached_input": 2}}}', "cannot exceed input"),
        ('{"mode": "weird", "models": {"x": {"input": 1, "output": 1}}}', "mode"),
        ('{"models": {"x": {"input": 1, "output": 1, "provider": 5}}}', "provider"),
        ('{"models": {" ": {"input": 1, "output": 1}}}', "non-empty strings"),
    ],
)
def test_load_pricing_rejects_invalid_files(tmp_path, payload, fragment):
    path = tmp_path / "bad.json"
    path.write_text(payload, encoding="utf-8")
    with pytest.raises(PricingError) as excinfo:
        load_pricing_file(path)
    assert fragment in str(excinfo.value)


def test_load_pricing_missing_file(tmp_path):
    with pytest.raises(PricingError) as excinfo:
        load_pricing_file(tmp_path / "missing.json")
    assert "cannot read pricing file" in str(excinfo.value)


def test_sorted_names_keeps_builtin_order_then_extras(tmp_path):
    path = tmp_path / "pricing.json"
    path.write_text(
        json.dumps(
            {
                "models": {
                    "zeta-model": {"input": 1, "output": 1},
                    "alpha-model": {"input": 1, "output": 1},
                }
            }
        ),
        encoding="utf-8",
    )
    names = load_pricing_file(path).sorted_names()
    assert names[0] == "gpt-5"
    assert names[-2:] == ["alpha-model", "zeta-model"]
