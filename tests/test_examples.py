import json
from pathlib import Path

from llm_cost_calc.cli import main

ROOT = Path(__file__).resolve().parents[1]


def run_in_root(monkeypatch, argv):
    monkeypatch.chdir(ROOT)
    return main(argv)


def test_committed_reports_match_fresh_runs(tmp_path, monkeypatch, capsys):
    examples = ROOT / "examples"
    cases = [
        (["report", "examples/usage.jsonl", "--format", "text"], "report.txt"),
        (["report", "examples/usage.jsonl", "--format", "markdown"], "report.md"),
        (["report", "examples/usage.jsonl", "--format", "json"], "report.json"),
        (["report", "examples/usage.csv", "--format", "text"], "report-csv.txt"),
        (["models", "--pricing", "examples/pricing-custom.json"], "models-custom.txt"),
    ]
    for argv, filename in cases:
        assert run_in_root(monkeypatch, argv) == 0, filename
        rendered = capsys.readouterr().out
        committed = (examples / filename).read_text(encoding="utf-8")
        assert rendered == committed, f"examples/{filename} is stale - run examples/run_demo.sh"


def test_jsonl_example_report_numbers(monkeypatch, tmp_path, capsys):
    out = tmp_path / "report.json"
    assert run_in_root(
        monkeypatch,
        ["report", "examples/usage.jsonl", "--format", "json", "--output", str(out)],
    ) == 0
    capsys.readouterr()
    data = json.loads(out.read_text(encoding="utf-8"))
    assert data["inputs"]["records"] == 238
    assert data["inputs"]["first_date"] == "2026-12-15"
    assert data["inputs"]["last_date"] == "2026-12-26"
    assert len(data["models"]) == 6
    assert data["summary"]["total_cost_usd"] == 14.853854
    assert data["summary"]["total_cache_savings_usd"] == 3.080825
    assert data["summary"]["spikes"] == 1
    assert data["spikes"][0]["date"] == "2026-12-22"
    assert data["warnings"] == []
    # every record in the main example carries a cache hit somewhere and a spike day exists
    days = {day["date"]: day for day in data["days"]}
    assert days["2026-12-22"]["is_spike"] is True
    assert all(day["is_spike"] is False for day in data["days"] if day["date"] != "2026-12-22")
    assert sum(day["cached_input_tokens"] for day in data["days"]) == data["summary"]["cached_input_tokens"]


def test_csv_example_report_numbers(monkeypatch, tmp_path, capsys):
    out = tmp_path / "report-csv.json"
    assert run_in_root(
        monkeypatch,
        ["report", "examples/usage.csv", "--format", "json", "--output", str(out)],
    ) == 0
    capsys.readouterr()
    data = json.loads(out.read_text(encoding="utf-8"))
    assert data["inputs"]["records"] == 16
    assert data["inputs"]["first_date"] == "2026-12-27"
    assert data["inputs"]["last_date"] == "2026-12-28"
    assert len(data["models"]) == 4
    assert data["summary"]["spikes"] == 0
    assert data["summary"]["cached_input_tokens"] > 0


def test_fail_over_on_example(monkeypatch, capsys):
    assert run_in_root(monkeypatch, ["report", "examples/usage.jsonl", "--fail-over", "10"]) == 1
    captured = capsys.readouterr()
    assert "exceeds --fail-over" in captured.err
