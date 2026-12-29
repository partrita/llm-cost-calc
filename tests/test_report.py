import pytest

from llm_cost_calc.parsing import UsageRecord
from llm_cost_calc.pricing import ModelPrice, PricingTable, builtin_pricing
from llm_cost_calc.report import build_report


def rec(date, model, input_tokens, cached, output_tokens, line=1):
    return UsageRecord(
        timestamp=f"{date}T10:00:00+09:00",
        date=date,
        model=model,
        input_tokens=input_tokens,
        cached_input_tokens=cached,
        output_tokens=output_tokens,
        source="test.jsonl",
        line=line,
    )


def flat_pricing():
    return PricingTable(
        models={"m-a": ModelPrice(input=10.0, cached_input=1.0, output=20.0, provider="test")},
        updated_at="2026-12-29",
    )


def test_per_model_aggregation_and_totals():
    records = [
        rec("2026-12-01", "m-a", 1_000_000, 200_000, 100_000),
        rec("2026-12-02", "m-a", 500_000, 0, 100_000),
    ]
    report = build_report(records, flat_pricing(), ["test.jsonl"])
    assert report.record_count == 2
    assert len(report.models) == 1
    row = report.models[0]
    assert row.model == "m-a"
    assert row.pricing_key == "m-a"
    assert row.provider == "test"
    assert row.priced is True
    assert row.records == 2
    assert row.input_tokens == 1_500_000
    assert row.cached_input_tokens == 200_000
    assert row.output_tokens == 200_000
    # day1: 0.8M*10 + 0.2M*1 + 0.1M*20 = 8+0.2+2 = 10.2 ; day2: 0.5M*10 + 0.1M*20 = 7.0
    assert row.cost_usd == pytest.approx(17.2)
    assert row.cache_savings_usd == pytest.approx(0.2 * 9.0)
    assert row.cache_hit_rate == pytest.approx(200_000 / 1_500_000)
    assert report.total_cost_usd == pytest.approx(17.2)
    assert report.total_cache_savings_usd == pytest.approx(1.8)
    assert report.cost_without_cache_usd == pytest.approx(19.0)
    assert report.input_tokens == 1_500_000
    assert report.cached_input_tokens == 200_000
    assert report.output_tokens == 200_000
    assert report.cache_hit_rate == pytest.approx(200_000 / 1_500_000)
    assert report.first_date == "2026-12-01"
    assert report.last_date == "2026-12-02"
    assert len(report.days) == 2
    assert report.days[0].cost_usd == pytest.approx(10.2)
    assert report.days[1].cost_usd == pytest.approx(7.0)
    assert report.spikes == ()
    assert report.warnings == ()


def test_models_sorted_by_cost_then_name():
    pricing = PricingTable(
        models={
            "cheap": ModelPrice(1.0, 1.0, 1.0),
            "pricey": ModelPrice(10.0, 10.0, 10.0),
            "equal-b": ModelPrice(5.0, 5.0, 5.0),
            "equal-a": ModelPrice(5.0, 5.0, 5.0),
        },
        updated_at="2026-12-29",
    )
    records = [
        rec("2026-12-01", "cheap", 1000, 0, 0),
        rec("2026-12-01", "pricey", 1000, 0, 0),
        rec("2026-12-01", "equal-b", 1000, 0, 0),
        rec("2026-12-01", "equal-a", 1000, 0, 0),
    ]
    report = build_report(records, pricing, ["x"])
    assert [row.model for row in report.models] == ["pricey", "equal-a", "equal-b", "cheap"]


def test_unknown_model_warns_and_costs_zero():
    records = [
        rec("2026-12-01", "m-a", 1_000_000, 0, 0, line=3),
        rec("2026-12-01", "mystery-1", 1_000_000, 100_000, 500_000, line=7),
        rec("2026-12-02", "mystery-1", 1_000_000, 0, 0, line=9),
    ]
    report = build_report(records, flat_pricing(), ["test.jsonl"])
    assert len(report.warnings) == 1
    warning = report.warnings[0]
    assert warning.code == "unknown-model"
    assert "mystery-1" in warning.message
    assert "2 record(s)" in warning.message
    assert warning.source == "test.jsonl"
    assert warning.line == 7
    unknown_row = next(row for row in report.models if row.model == "mystery-1")
    assert unknown_row.priced is False
    assert unknown_row.pricing_key is None
    assert unknown_row.provider == ""
    assert unknown_row.cost_usd == 0.0
    assert unknown_row.cache_savings_usd == 0.0
    assert unknown_row.input_tokens == 2_000_000
    assert report.total_cost_usd == pytest.approx(10.0)
    assert report.input_tokens == 3_000_000


def test_prefix_dated_model_uses_prefix_price():
    records = [rec("2026-12-01", "m-a-2026-01-01", 1_000_000, 0, 0)]
    report = build_report(records, flat_pricing(), ["x"])
    row = report.models[0]
    assert row.model == "m-a-2026-01-01"
    assert row.pricing_key == "m-a"
    assert row.priced is True
    assert row.cost_usd == pytest.approx(10.0)


def make_daily(costs, start=1):
    records = []
    for index, cost in enumerate(costs):
        # flat_pricing m-a: 1M input = $10 -> tokens = cost/10 * 1M
        tokens = int(round(cost / 10.0 * 1_000_000))
        records.append(rec(f"2026-12-{start + index:02d}", "m-a", tokens, 0, 0))
    return records


def test_spike_detection_with_median_baseline():
    # days: 1, 1, 1, 5, 1 -> day 4 baseline median(1,1,1)=1, factor 2 -> spike
    records = make_daily([10.0, 10.0, 10.0, 50.0, 10.0])
    report = build_report(records, flat_pricing(), ["x"], spike_factor=2.0, window_days=7, min_history=2)
    days = {day.date: day for day in report.days}
    assert days["2026-12-01"].baseline_usd is None
    assert days["2026-12-02"].baseline_usd is None
    assert days["2026-12-03"].baseline_usd == pytest.approx(10.0)
    assert days["2026-12-03"].is_spike is False
    spike_day = days["2026-12-04"]
    assert spike_day.is_spike is True
    assert spike_day.baseline_usd == pytest.approx(10.0)
    assert spike_day.ratio == pytest.approx(5.0)
    assert len(report.spikes) == 1
    spike = report.spikes[0]
    assert spike.date == "2026-12-04"
    assert spike.cost_usd == pytest.approx(50.0)
    assert spike.baseline_usd == pytest.approx(10.0)
    assert spike.ratio == pytest.approx(5.0)
    assert spike.excess_usd == pytest.approx(40.0)
    assert report.total_excess_usd == pytest.approx(40.0)
    # day after the spike has baseline median(10,10,10,50) = 10 -> not a spike
    assert days["2026-12-05"].baseline_usd == pytest.approx(10.0)
    assert days["2026-12-05"].is_spike is False


def test_spike_threshold_boundary_is_inclusive():
    records = make_daily([10.0, 10.0, 20.0])
    report = build_report(records, flat_pricing(), ["x"], spike_factor=2.0, min_history=2)
    assert report.days[-1].is_spike is True
    assert report.days[-1].ratio == pytest.approx(2.0)

    report_higher = build_report(records, flat_pricing(), ["x"], spike_factor=2.01, min_history=2)
    assert report_higher.days[-1].is_spike is False
    assert report_higher.spikes == ()


def test_min_history_prevents_early_flags():
    records = make_daily([10.0, 100.0])
    report = build_report(records, flat_pricing(), ["x"], spike_factor=2.0, min_history=2)
    assert report.days[1].baseline_usd is None
    assert report.days[1].is_spike is False
    report_one = build_report(records, flat_pricing(), ["x"], spike_factor=2.0, min_history=1)
    assert report_one.days[1].baseline_usd == pytest.approx(10.0)
    assert report_one.days[1].is_spike is True


def test_window_days_limits_history():
    # costs: 100, then six days of 10, then 15. With window=3, baseline = median(10,10,10)=10 -> 15 < 20 not spike
    # With window=7, baseline includes 100 -> median(100,10,10,10,10,10)=10 -> same. Use factor 1.5 to tell apart.
    records = make_daily([100.0, 10.0, 10.0, 10.0, 15.0])
    narrow = build_report(records, flat_pricing(), ["x"], spike_factor=1.4, window_days=3, min_history=2)
    wide = build_report(records, flat_pricing(), ["x"], spike_factor=1.4, window_days=7, min_history=2)
    # window=3 day5 history = [10,10,10] median 10 -> 15 >= 14 spike
    assert narrow.days[-1].is_spike is True
    # window=7 day5 history = [100,10,10,10] median = 10 -> also spike; check day 5 baseline both 10
    assert wide.days[-1].baseline_usd == pytest.approx(10.0)
    assert narrow.days[-1].baseline_usd == pytest.approx(10.0)

    # window=2 -> day5 history [10,10] median 10; day4 history [10,10]; day3 history [100,10] median 55
    tiny = build_report(records, flat_pricing(), ["x"], spike_factor=1.4, window_days=2, min_history=2)
    assert tiny.days[2].baseline_usd == pytest.approx(55.0)
    assert tiny.days[2].is_spike is False


def test_zero_cost_baseline_never_spikes():
    records = [
        rec("2026-12-01", "mystery", 1000, 0, 10),
        rec("2026-12-02", "mystery", 1000, 0, 10),
        rec("2026-12-03", "mystery", 1000, 0, 10),
    ]
    report = build_report(records, flat_pricing(), ["x"])
    for day in report.days:
        assert day.is_spike is False
        assert day.baseline_usd is None
        assert day.ratio is None
    assert report.spikes == ()


def test_days_sorted_and_aggregated_across_models():
    records = [
        rec("2026-12-03", "m-a", 1_000_000, 0, 0),
        rec("2026-12-01", "m-a", 1_000_000, 0, 0),
        rec("2026-12-01", "unknown-x", 50, 0, 5),
        rec("2026-12-02", "m-a", 500_000, 100_000, 0),
    ]
    report = build_report(records, flat_pricing(), ["x"])
    assert [day.date for day in report.days] == ["2026-12-01", "2026-12-02", "2026-12-03"]
    assert report.days[0].records == 2
    assert report.days[0].input_tokens == 1_000_050
    assert report.days[1].cost_usd == pytest.approx(4.1)


def test_builtin_pricing_report_smoke():
    records = [
        rec("2026-12-01", "gpt-5", 1_000_000, 0, 200_000),
        rec("2026-12-01", "claude-sonnet-4-5-20250929", 1_000_000, 1_000_000, 0),
    ]
    report = build_report(records, builtin_pricing(), ["x"])
    assert len(report.models) == 2
    assert report.warnings == ()
    by_name = {row.model: row for row in report.models}
    assert by_name["gpt-5"].cost_usd == pytest.approx(1.25 + 2.0)
    assert by_name["claude-sonnet-4-5-20250929"].cost_usd == pytest.approx(0.30)
    assert by_name["claude-sonnet-4-5-20250929"].cache_savings_usd == pytest.approx(2.70)
    assert report.cache_hit_rate == pytest.approx(1_000_000 / 2_000_000)
