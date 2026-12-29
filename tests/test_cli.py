import json
import subprocess
import sys

import pytest

from llm_cost_calc import __version__
from llm_cost_calc.cli import main


def write_usage(path, records=None):
    if records is None:
        records = [
            {
                "timestamp": "2026-12-01T10:00:00+09:00",
                "model": "gpt-5",
                "input_tokens": 1_000_000,
                "cached_input_tokens": 0,
                "output_tokens": 100_000,
            },
            {
                "timestamp": "2026-12-02T10:00:00+09:00",
                "model": "gpt-5",
                "input_tokens": 1_000_000,
                "cached_input_tokens": 500_000,
                "output_tokens": 100_000,
            },
        ]
    path.write_text("\n".join(json.dumps(r) for r in records) + "\n", encoding="utf-8")
    return path


def test_version_command(capsys):
    assert main(["version"]) == 0
    assert capsys.readouterr().out == f"llm-cost-calc {__version__}\n"


def test_version_flag(capsys):
    assert main(["--version"]) == 0
    assert __version__ in capsys.readouterr().out


def test_help_exits_zero(capsys):
    assert main(["--help"]) == 0
    out = capsys.readouterr().out
    assert "report" in out
    assert "models" in out


def test_no_arguments_is_usage_error(capsys):
    assert main([]) == 2
    assert "error" in capsys.readouterr().err


def test_unknown_command_is_usage_error(capsys):
    assert main(["frobnicate"]) == 2
    assert capsys.readouterr().err


def test_models_text(capsys):
    assert main(["models"]) == 0
    out = capsys.readouterr().out
    assert "gpt-5" in out
    assert "gemini-2.5-pro" in out
    assert "updated 2026-12-29" in out


def test_models_json(capsys):
    assert main(["models", "--format", "json"]) == 0
    data = json.loads(capsys.readouterr().out)
    assert data["tool"] == "llm-cost-calc"
    assert any(m["model"] == "claude-opus-4-5" for m in data["models"])


def test_models_markdown(capsys):
    assert main(["models", "--format", "markdown"]) == 0
    out = capsys.readouterr().out
    assert out.startswith("# llm-cost-calc pricing table")


def test_models_custom_pricing(tmp_path, capsys):
    pricing = tmp_path / "pricing.json"
    pricing.write_text(json.dumps({"models": {"custom-model-x": {"input": 1, "output": 2}}}), encoding="utf-8")
    assert main(["models", "--pricing", str(pricing), "--format", "json"]) == 0
    data = json.loads(capsys.readouterr().out)
    names = [m["model"] for m in data["models"]]
    assert "custom-model-x" in names
    assert "gpt-5" in names


def test_models_bad_pricing_exit_1(tmp_path, capsys):
    pricing = tmp_path / "bad.json"
    pricing.write_text("{", encoding="utf-8")
    assert main(["models", "--pricing", str(pricing)]) == 1
    assert "error" in capsys.readouterr().err


def test_report_text_stdout(tmp_path, capsys):
    path = write_usage(tmp_path / "usage.jsonl")
    assert main(["report", str(path)]) == 0
    captured = capsys.readouterr()
    out = captured.out
    assert "llm-cost-calc" in out
    assert "Summary" in out
    assert "gpt-5" in out
    assert "2026-12-01" in out
    assert captured.err == ""


def test_report_json_format(tmp_path, capsys):
    path = write_usage(tmp_path / "usage.jsonl")
    assert main(["report", str(path), "--format", "json"]) == 0
    data = json.loads(capsys.readouterr().out)
    assert data["inputs"]["records"] == 2
    # gpt-5: day1 1M*1.25 + 0.1M*10 = 1.25+1.0 = 2.25; day2 0.5M*1.25 + 0.5M*0.125 + 0.1M*10 = 0.625+0.0625+1.0 = 1.6875
    assert data["summary"]["total_cost_usd"] == pytest.approx(3.9375)
    assert data["summary"]["total_cache_savings_usd"] == pytest.approx(0.5625)


def test_report_markdown_format(tmp_path, capsys):
    path = write_usage(tmp_path / "usage.jsonl")
    assert main(["report", str(path), "--format", "markdown"]) == 0
    out = capsys.readouterr().out
    assert "# llm-cost-calc report" in out
    assert "| Total cost (USD) |" in out


def test_report_output_file(tmp_path, capsys):
    path = write_usage(tmp_path / "usage.jsonl")
    out_file = tmp_path / "out" / "report.md"
    out_file.parent.mkdir()
    assert main(["report", str(path), "--format", "markdown", "--output", str(out_file)]) == 0
    captured = capsys.readouterr()
    assert captured.out == ""
    assert "wrote markdown report" in captured.err
    assert out_file.read_text(encoding="utf-8").startswith("# llm-cost-calc report")


def test_report_output_unwritable_is_exit_2(tmp_path, capsys):
    path = write_usage(tmp_path / "usage.jsonl")
    target = tmp_path / "missing-dir" / "report.txt"
    assert main(["report", str(path), "--output", str(target)]) == 2
    assert "cannot write" in capsys.readouterr().err


def test_report_directory_input(tmp_path, capsys):
    folder = tmp_path / "logs"
    folder.mkdir()
    write_usage(folder / "a.jsonl")
    assert main(["report", str(folder), "--format", "json"]) == 0
    data = json.loads(capsys.readouterr().out)
    assert data["inputs"]["records"] == 2
    assert len(data["inputs"]["files"]) == 1


def test_fail_over_threshold(tmp_path, capsys):
    path = write_usage(tmp_path / "usage.jsonl")  # total $3.9375
    assert main(["report", str(path), "--fail-over", "2"]) == 1
    captured = capsys.readouterr()
    assert "exceeds --fail-over" in captured.err
    assert "Summary" in captured.out  # report is still produced

    assert main(["report", str(path), "--fail-over", "3.9375"]) == 0
    assert capsys.readouterr().err == ""

    assert main(["report", str(path), "--fail-over", "10"]) == 0
    assert capsys.readouterr().err == ""


def test_report_custom_pricing(tmp_path, capsys):
    path = write_usage(tmp_path / "usage.jsonl")
    pricing = tmp_path / "pricing.json"
    pricing.write_text(
        json.dumps({"mode": "replace", "models": {"gpt-5": {"input": 10, "cached_input": 1, "output": 20}}}),
        encoding="utf-8",
    )
    assert main(["report", str(path), "--pricing", str(pricing), "--format", "json"]) == 0
    data = json.loads(capsys.readouterr().out)
    # day1: 1M*10 + 0.1M*20 = 12; day2: 0.5M*10 + 0.5M*1 + 0.1M*20 = 5+0.5+2 = 7.5
    assert data["summary"]["total_cost_usd"] == pytest.approx(19.5)
    assert data["pricing"]["source"] == str(pricing)


def test_report_spike_flags_cli(tmp_path, capsys):
    path = write_usage(tmp_path / "usage.jsonl")
    assert main(["report", str(path), "--format", "json", "--spike-factor", "1.2", "--min-history", "1"]) == 0
    data = json.loads(capsys.readouterr().out)
    # day2 cheaper than day1 -> no spike even at 1.2x
    assert data["summary"]["spikes"] == 0

    records = [
        {"timestamp": "2026-12-01", "model": "gpt-5", "input_tokens": 100_000, "output_tokens": 0},
        {"timestamp": "2026-12-02", "model": "gpt-5", "input_tokens": 100_000, "output_tokens": 0},
        {"timestamp": "2026-12-03", "model": "gpt-5", "input_tokens": 500_000, "output_tokens": 0},
    ]
    spike_path = write_usage(tmp_path / "spike.jsonl", records)
    args = ["report", str(spike_path), "--format", "json", "--min-history", "2"]
    assert main(args) == 0
    data = json.loads(capsys.readouterr().out)
    assert data["summary"]["spikes"] == 1
    assert data["spikes"][0]["date"] == "2026-12-03"


@pytest.mark.parametrize(
    "extra",
    [
        ["--spike-factor", "1.0"],
        ["--spike-factor", "0.5"],
        ["--spike-factor", "nan"],
        ["--spike-factor", "inf"],
        ["--window-days", "0"],
        ["--min-history", "0"],
        ["--window-days", "3", "--min-history", "5"],
        ["--fail-over", "-1"],
        ["--fail-over", "nan"],
    ],
)
def test_invalid_option_values_exit_2(tmp_path, capsys, extra):
    path = write_usage(tmp_path / "usage.jsonl")
    assert main(["report", str(path), *extra]) == 2
    assert "error" in capsys.readouterr().err


def test_invalid_format_exit_2(tmp_path, capsys):
    path = write_usage(tmp_path / "usage.jsonl")
    assert main(["report", str(path), "--format", "yaml"]) == 2
    assert capsys.readouterr().err


def test_report_input_errors_exit_1(tmp_path, capsys):
    assert main(["report", str(tmp_path / "missing.jsonl")]) == 1
    assert "input not found" in capsys.readouterr().err

    bad = tmp_path / "bad.jsonl"
    bad.write_text("{broken\n", encoding="utf-8")
    assert main(["report", str(bad)]) == 1
    assert "invalid JSON" in capsys.readouterr().err

    txt = tmp_path / "usage.txt"
    txt.write_text("x", encoding="utf-8")
    assert main(["report", str(txt)]) == 1
    assert "unsupported file type" in capsys.readouterr().err


def test_report_bad_pricing_exit_1(tmp_path, capsys):
    path = write_usage(tmp_path / "usage.jsonl")
    pricing = tmp_path / "pricing.json"
    pricing.write_text('{"models": {"x": {"input": 1}}}', encoding="utf-8")
    assert main(["report", str(path), "--pricing", str(pricing)]) == 1
    assert "output" in capsys.readouterr().err


def test_unknown_model_warning_still_exit_0(tmp_path, capsys):
    records = [{"timestamp": "2026-12-01", "model": "mystery", "input_tokens": 1000, "output_tokens": 10}]
    path = write_usage(tmp_path / "u.jsonl", records)
    assert main(["report", str(path), "--format", "json"]) == 0
    data = json.loads(capsys.readouterr().out)
    assert data["warnings"][0]["code"] == "unknown-model"


def test_module_entry_point_subprocess():
    result = subprocess.run(
        [sys.executable, "-m", "llm_cost_calc", "version"],
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0
    assert result.stdout.strip() == f"llm-cost-calc {__version__}"
