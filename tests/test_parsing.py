import json

import pytest

from llm_cost_calc.parsing import InputError, load_usage


def write(tmp_path, name, content):
    path = tmp_path / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")
    return path


def record_line(**overrides):
    base = {
        "timestamp": "2026-12-20T10:00:00+09:00",
        "model": "gpt-5",
        "input_tokens": 1000,
        "cached_input_tokens": 200,
        "output_tokens": 300,
    }
    base.update(overrides)
    return json.dumps(base)


def test_jsonl_canonical_record(tmp_path):
    path = write(tmp_path, "usage.jsonl", record_line() + "\n")
    usage = load_usage([str(path)])
    assert len(usage.records) == 1
    rec = usage.records[0]
    assert rec.date == "2026-12-20"
    assert rec.model == "gpt-5"
    assert rec.input_tokens == 1000
    assert rec.cached_input_tokens == 200
    assert rec.output_tokens == 300
    assert rec.line == 1
    assert rec.source == path.as_posix()
    assert usage.files == [path.as_posix()]


def test_jsonl_aliases_and_extra_fields(tmp_path):
    line = json.dumps(
        {
            "ts": "2026-12-21",
            "model_name": " claude-sonnet-4-5 ",
            "prompt_tokens": "12,000",
            "cache_read_input_tokens": 4000,
            "completion_tokens": 500.0,
            "request_id": "abc",
            "metadata": {"ignored": True},
        }
    )
    path = write(tmp_path, "aliases.jsonl", "\n" + line + "\n\n")
    rec = load_usage([str(path)]).records[0]
    assert rec.date == "2026-12-21"
    assert rec.timestamp == "2026-12-21"
    assert rec.model == "claude-sonnet-4-5"
    assert rec.input_tokens == 12000
    assert rec.cached_input_tokens == 4000
    assert rec.output_tokens == 500
    assert rec.line == 2


def test_jsonl_missing_cached_defaults_to_zero(tmp_path):
    line = json.dumps({"timestamp": "2026-12-21T00:00:00Z", "model": "o3", "input": 10, "output": 5})
    path = write(tmp_path, "a.jsonl", line)
    rec = load_usage([str(path)]).records[0]
    assert rec.cached_input_tokens == 0
    assert rec.timestamp == "2026-12-21T00:00:00Z"


@pytest.mark.parametrize(
    ("timestamp", "expected_date"),
    [
        ("2026-12-20", "2026-12-20"),
        ("2026-12-20 09:30:00", "2026-12-20"),
        ("2026-12-20T23:59:59+09:00", "2026-12-20"),
        ("2026-12-20T23:59:59Z", "2026-12-20"),
        ("2026-12-20T23:59:59.123456-05:00", "2026-12-20"),
    ],
)
def test_timestamp_variants(tmp_path, timestamp, expected_date):
    path = write(tmp_path, "t.jsonl", record_line(timestamp=timestamp))
    assert load_usage([str(path)]).records[0].date == expected_date


@pytest.mark.parametrize(
    ("overrides", "fragment"),
    [
        ({"input_tokens": -1}, ">= 0"),
        ({"output_tokens": "abc"}, "must be an integer"),
        ({"input_tokens": True}, "boolean"),
        ({"input_tokens": 1.5}, "must be an integer"),
        ({"cached_input_tokens": 2000}, "exceeds input_tokens"),
        ({"timestamp": "20-12-2026"}, "YYYY-MM-DD"),
        ({"timestamp": "2026-02-30"}, "invalid calendar date"),
        ({"timestamp": "2026-12-20T25:00:00"}, "invalid timestamp"),
        ({"model": ""}, "missing required field(s): model"),
        ({"model": 123}, "non-empty string"),
    ],
)
def test_jsonl_invalid_values(tmp_path, overrides, fragment):
    path = write(tmp_path, "bad.jsonl", record_line(**overrides))
    with pytest.raises(InputError) as excinfo:
        load_usage([str(path)])
    assert fragment in str(excinfo.value)
    assert ":1:" in str(excinfo.value)


def test_jsonl_missing_required_fields_lists_names(tmp_path):
    path = write(tmp_path, "bad.jsonl", json.dumps({"timestamp": "2026-12-20", "model": "gpt-5"}))
    with pytest.raises(InputError) as excinfo:
        load_usage([str(path)])
    message = str(excinfo.value)
    assert "input_tokens" in message
    assert "output_tokens" in message


def test_jsonl_invalid_json_reports_line(tmp_path):
    path = write(tmp_path, "bad.jsonl", record_line() + "\n{not json}\n")
    with pytest.raises(InputError) as excinfo:
        load_usage([str(path)])
    assert ":2: invalid JSON" in str(excinfo.value)


def test_jsonl_non_object_line(tmp_path):
    path = write(tmp_path, "bad.jsonl", "[1, 2, 3]\n")
    with pytest.raises(InputError) as excinfo:
        load_usage([str(path)])
    assert "must be a JSON object" in str(excinfo.value)


def test_ndjson_supported(tmp_path):
    path = write(tmp_path, "usage.ndjson", record_line() + "\n")
    assert len(load_usage([str(path)]).records) == 1


def test_csv_with_aliases_and_quoted_numbers(tmp_path):
    content = (
        "date,model,prompt_tokens,cached_tokens,completion_tokens,note\n"
        '2026-12-27 09:00:00,gpt-4.1,"12,000",3000,500,first\n'
        "\n"
        "2026-12-28 10:00:00,claude-haiku-4-5,2000,,300,second\n"
    )
    path = write(tmp_path, "usage.csv", content)
    records = load_usage([str(path)]).records
    assert len(records) == 2
    assert records[0].date == "2026-12-27"
    assert records[0].input_tokens == 12000
    assert records[0].cached_input_tokens == 3000
    assert records[0].output_tokens == 500
    assert records[1].cached_input_tokens == 0
    assert records[1].line == 4


def test_csv_missing_header_column(tmp_path):
    path = write(tmp_path, "bad.csv", "date,model,prompt_tokens\n2026-12-27,gpt-4.1,100\n")
    with pytest.raises(InputError) as excinfo:
        load_usage([str(path)])
    assert "completion_tokens" in str(excinfo.value)


def test_csv_wrong_column_count(tmp_path):
    path = write(
        tmp_path,
        "bad.csv",
        "date,model,prompt_tokens,cached_tokens,completion_tokens\n2026-12-27,gpt-4.1,100,10\n",
    )
    with pytest.raises(InputError) as excinfo:
        load_usage([str(path)])
    assert "expected 5 columns, got 4" in str(excinfo.value)


def test_csv_empty_file(tmp_path):
    path = write(tmp_path, "empty.csv", "  \n")
    with pytest.raises(InputError) as excinfo:
        load_usage([str(path)])
    assert "empty CSV" in str(excinfo.value)


def test_json_array_input(tmp_path):
    data = [
        {"timestamp": "2026-12-20", "model": "gpt-5", "input_tokens": 10, "output_tokens": 5},
        {"timestamp": "2026-12-21", "model": "gpt-5", "input_tokens": 20, "output_tokens": 6},
    ]
    path = write(tmp_path, "usage.json", json.dumps(data))
    records = load_usage([str(path)]).records
    assert [r.line for r in records] == [1, 2]
    assert [r.date for r in records] == ["2026-12-20", "2026-12-21"]


def test_json_records_wrapper(tmp_path):
    data = {"records": [{"timestamp": "2026-12-20", "model": "gpt-5", "input_tokens": 10, "output_tokens": 5}]}
    path = write(tmp_path, "usage.json", json.dumps(data))
    assert len(load_usage([str(path)]).records) == 1


def test_json_invalid_shapes(tmp_path):
    path = write(tmp_path, "bad.json", json.dumps({"foo": 1}))
    with pytest.raises(InputError) as excinfo:
        load_usage([str(path)])
    assert "array of records" in str(excinfo.value)

    path2 = write(tmp_path, "bad2.json", json.dumps([1, 2]))
    with pytest.raises(InputError) as excinfo:
        load_usage([str(path2)])
    assert "record #1" in str(excinfo.value)

    path3 = write(tmp_path, "bad3.json", "{oops")
    with pytest.raises(InputError) as excinfo:
        load_usage([str(path3)])
    assert "invalid JSON" in str(excinfo.value)


def test_directory_recursive_collects_sorted_and_skips_noise(tmp_path):
    logdir = tmp_path / "logs"
    write(logdir, "b.jsonl", record_line(timestamp="2026-12-22"))
    write(logdir, "nested/a.csv", "date,model,input_tokens,output_tokens\n2026-12-21,gpt-5,100,10\n")
    write(logdir, ".venv/skip.jsonl", record_line())
    write(logdir, "__pycache__/skip.jsonl", record_line())
    write(logdir, "notes.txt", "ignore me")

    usage = load_usage([str(logdir)])
    assert [r.date for r in usage.records] == ["2026-12-22", "2026-12-21"]
    assert len(usage.files) == 2
    assert usage.files[0].endswith("b.jsonl")
    assert usage.files[1].endswith("nested/a.csv")


def test_directory_without_usage_files(tmp_path):
    write(tmp_path, "readme.txt", "hi")
    with pytest.raises(InputError) as excinfo:
        load_usage([str(tmp_path)])
    assert "no usage files" in str(excinfo.value)


def test_multiple_inputs_and_missing_path(tmp_path):
    a = write(tmp_path, "a.jsonl", record_line())
    b = write(tmp_path, "b.jsonl", record_line(timestamp="2026-12-25"))
    usage = load_usage([str(a), str(b)])
    assert len(usage.records) == 2
    assert len(usage.files) == 2

    with pytest.raises(InputError) as excinfo:
        load_usage([str(a), str(tmp_path / "nope.jsonl")])
    assert "input not found" in str(excinfo.value)


def test_unsupported_suffix(tmp_path):
    path = write(tmp_path, "usage.txt", "hello")
    with pytest.raises(InputError) as excinfo:
        load_usage([str(path)])
    assert "unsupported file type" in str(excinfo.value)


def test_empty_jsonl_yields_no_records_error(tmp_path):
    path = write(tmp_path, "empty.jsonl", "\n\n")
    with pytest.raises(InputError) as excinfo:
        load_usage([str(path)])
    assert "no usage records" in str(excinfo.value)
