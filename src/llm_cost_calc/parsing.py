"""Read token-usage records from JSONL / NDJSON / CSV / JSON files and directories.

Convention: ``input_tokens`` is the **total** input (prompt) tokens and already
includes ``cached_input_tokens``. Every record becomes one :class:`UsageRecord`
with the calendar date written in the timestamp (the first ``YYYY-MM-DD``).
"""

from __future__ import annotations

import csv
import io
import json
import re
from dataclasses import dataclass
from datetime import date, datetime
from pathlib import Path
from typing import Any

SUPPORTED_SUFFIXES = (".jsonl", ".ndjson", ".csv", ".json")
SKIP_DIR_NAMES = frozenset(
    {".git", ".hg", ".svn", ".venv", "venv", "node_modules", "__pycache__", ".mypy_cache", ".pytest_cache", ".ruff_cache"}
)

FIELD_ALIASES: dict[str, tuple[str, ...]] = {
    "timestamp": ("timestamp", "ts", "time", "datetime", "created_at", "date"),
    "model": ("model", "model_name", "model_id"),
    "input_tokens": ("input_tokens", "prompt_tokens", "input", "prompt"),
    "output_tokens": ("output_tokens", "completion_tokens", "output", "completion"),
    "cached_input_tokens": (
        "cached_input_tokens",
        "cache_read_input_tokens",
        "cache_read_tokens",
        "cached_tokens",
        "cache_read",
        "cached_input",
    ),
}
REQUIRED_FIELDS = ("timestamp", "model", "input_tokens", "output_tokens")
ALL_FIELDS = ("timestamp", "model", "input_tokens", "output_tokens", "cached_input_tokens")


class InputError(ValueError):
    """Raised for unreadable, unparsable or invalid usage input (CLI exit code 1)."""


@dataclass(frozen=True)
class UsageRecord:
    timestamp: str
    date: str
    model: str
    input_tokens: int
    cached_input_tokens: int
    output_tokens: int
    source: str
    line: int


@dataclass(frozen=True)
class LoadedUsage:
    records: list[UsageRecord]
    files: list[str]


_DATE_PREFIX = re.compile(r"^(\d{4})-(\d{2})-(\d{2})(.*)$")


def _norm_key(key: Any) -> str:
    return re.sub(r"[\s\-]+", "_", str(key).strip().lower())


def _parse_int(value: Any, field: str, where: str) -> int:
    if isinstance(value, bool):
        raise InputError(f"{where}: '{field}' must be an integer, got a boolean")
    if isinstance(value, int):
        number = value
    elif isinstance(value, float):
        if not value.is_integer():
            raise InputError(f"{where}: '{field}' must be an integer, got {value!r}")
        number = int(value)
    elif isinstance(value, str):
        cleaned = value.strip().replace(",", "").replace("_", "")
        if not cleaned:
            raise InputError(f"{where}: '{field}' is empty")
        try:
            number = int(cleaned)
        except ValueError:
            raise InputError(f"{where}: '{field}' must be an integer, got {value!r}") from None
    else:
        raise InputError(f"{where}: '{field}' must be an integer, got {type(value).__name__}")
    if number < 0:
        raise InputError(f"{where}: '{field}' must be >= 0, got {number}")
    return number


def _parse_timestamp(value: Any, where: str) -> tuple[str, str]:
    if isinstance(value, datetime):
        return value.date().isoformat(), value.isoformat()
    if isinstance(value, date):
        return value.isoformat(), value.isoformat()
    if not isinstance(value, str):
        raise InputError(f"{where}: 'timestamp' must be an ISO-8601 string, got {type(value).__name__}")
    text = value.strip()
    match = _DATE_PREFIX.match(text)
    if not match:
        raise InputError(f"{where}: timestamp must start with YYYY-MM-DD, got {value!r}")
    try:
        day = date(int(match.group(1)), int(match.group(2)), int(match.group(3)))
    except ValueError:
        raise InputError(f"{where}: invalid calendar date in timestamp {value!r}") from None
    rest = match.group(4)
    if rest:
        iso = text[:-1] + "+00:00" if text.endswith(("Z", "z")) else text
        try:
            datetime.fromisoformat(iso)
        except ValueError:
            raise InputError(f"{where}: invalid timestamp {value!r}") from None
    return day.isoformat(), text


def _build_record(row: dict[str, Any], source: str, line: int) -> UsageRecord:
    normalized: dict[str, Any] = {}
    for raw_key, value in row.items():
        if raw_key is None:
            continue
        key = _norm_key(raw_key)
        if key not in normalized:
            normalized[key] = value

    picked: dict[str, Any] = {}
    for canonical, aliases in FIELD_ALIASES.items():
        chosen: Any = None
        for alias in aliases:
            value = normalized.get(alias)
            if value is not None and value != "":
                chosen = value
                break
        picked[canonical] = chosen

    where = f"{source}:{line}"
    missing = [field for field in REQUIRED_FIELDS if picked[field] is None]
    if missing:
        raise InputError(
            f"{where}: missing required field(s): {', '.join(missing)} "
            f"(accepted aliases: {'; '.join(f'{f}={list(FIELD_ALIASES[f])}' for f in missing)})"
        )

    day, timestamp = _parse_timestamp(picked["timestamp"], where)

    model_raw = picked["model"]
    if not isinstance(model_raw, str) or not model_raw.strip():
        raise InputError(f"{where}: 'model' must be a non-empty string")
    model = model_raw.strip()

    input_tokens = _parse_int(picked["input_tokens"], "input_tokens", where)
    output_tokens = _parse_int(picked["output_tokens"], "output_tokens", where)
    cached_raw = picked["cached_input_tokens"]
    cached = 0 if cached_raw is None else _parse_int(cached_raw, "cached_input_tokens", where)
    if cached > input_tokens:
        raise InputError(
            f"{where}: cached_input_tokens ({cached}) exceeds input_tokens ({input_tokens}); "
            "input_tokens must include cached tokens"
        )
    return UsageRecord(
        timestamp=timestamp,
        date=day,
        model=model,
        input_tokens=input_tokens,
        cached_input_tokens=cached,
        output_tokens=output_tokens,
        source=source,
        line=line,
    )


def _read_text(path: Path, display: str) -> str:
    try:
        return path.read_text(encoding="utf-8-sig")
    except OSError as exc:
        raise InputError(f"cannot read {display}: {exc}") from exc
    except UnicodeDecodeError as exc:
        raise InputError(f"{display}: file is not valid UTF-8 text") from exc


def _load_jsonl(path: Path, display: str) -> list[UsageRecord]:
    text = _read_text(path, display)
    records: list[UsageRecord] = []
    for lineno, raw in enumerate(text.splitlines(), start=1):
        line = raw.strip()
        if not line:
            continue
        try:
            obj = json.loads(line)
        except json.JSONDecodeError as exc:
            raise InputError(f"{display}:{lineno}: invalid JSON: {exc.msg}") from exc
        if not isinstance(obj, dict):
            raise InputError(f"{display}:{lineno}: each JSONL line must be a JSON object")
        records.append(_build_record(obj, display, lineno))
    return records


def _load_csv(path: Path, display: str) -> list[UsageRecord]:
    text = _read_text(path, display)
    if not text.strip():
        raise InputError(f"{display}: empty CSV file")
    reader = csv.reader(io.StringIO(text))
    header: list[str] | None = None
    records: list[UsageRecord] = []
    try:
        for row in reader:
            if not row or all(not cell.strip() for cell in row):
                continue
            if header is None:
                header = [_norm_key(cell) for cell in row]
                header_set = set(header)
                missing_columns: list[str] = []
                for field in REQUIRED_FIELDS:
                    aliases = FIELD_ALIASES[field]
                    if not any(alias in header_set for alias in aliases):
                        missing_columns.append(f"{field} (one of {', '.join(aliases)})")
                if missing_columns:
                    raise InputError(
                        f"{display}: CSV header is missing required column(s): {'; '.join(missing_columns)}"
                    )
                continue
            if len(row) != len(header):
                raise InputError(
                    f"{display}:{reader.line_num}: expected {len(header)} columns, got {len(row)}"
                )
            mapping = dict(zip(header, row, strict=True))
            records.append(_build_record(mapping, display, reader.line_num))
    except csv.Error as exc:
        raise InputError(f"{display}:{reader.line_num}: CSV parse error: {exc}") from exc
    if header is None:
        raise InputError(f"{display}: CSV file has no header row")
    return records


def _load_json(path: Path, display: str) -> list[UsageRecord]:
    text = _read_text(path, display)
    try:
        data = json.loads(text)
    except json.JSONDecodeError as exc:
        raise InputError(
            f"{display}: invalid JSON at line {exc.lineno} column {exc.colno}: {exc.msg}"
        ) from exc
    if isinstance(data, dict) and isinstance(data.get("records"), list):
        items: list[Any] = data["records"]
    elif isinstance(data, list):
        items = data
    else:
        raise InputError(f"{display}: JSON input must be an array of records or {{\"records\": [...]}}")
    records: list[UsageRecord] = []
    for index, item in enumerate(items, start=1):
        if not isinstance(item, dict):
            raise InputError(f"{display}: record #{index} must be a JSON object")
        records.append(_build_record(item, display, index))
    return records


def _load_file(path: Path, display: str) -> list[UsageRecord]:
    suffix = path.suffix.lower()
    if suffix in (".jsonl", ".ndjson"):
        return _load_jsonl(path, display)
    if suffix == ".csv":
        return _load_csv(path, display)
    if suffix == ".json":
        return _load_json(path, display)
    raise InputError(
        f"unsupported file type '{suffix or path.name}' for {display} "
        f"(supported: {', '.join(SUPPORTED_SUFFIXES)})"
    )


def _collect_directory(directory: Path, given: str) -> list[Path]:
    found: list[Path] = []
    for candidate in directory.rglob("*"):
        try:
            rel_parts = candidate.relative_to(directory).parts
        except ValueError:
            continue
        if any(part in SKIP_DIR_NAMES for part in rel_parts[:-1]):
            continue
        if candidate.is_file() and candidate.suffix.lower() in SUPPORTED_SUFFIXES:
            found.append(candidate)
    found.sort(key=lambda p: p.relative_to(directory).as_posix())
    if not found:
        raise InputError(
            f"no usage files ({', '.join(SUPPORTED_SUFFIXES)}) found under {given}"
        )
    return found


def load_usage(paths: list[str] | tuple[str, ...]) -> LoadedUsage:
    """Load all usage records from the given files and directories."""
    records: list[UsageRecord] = []
    files: list[str] = []
    for given in paths:
        path = Path(given)
        if not path.exists():
            raise InputError(f"input not found: {given}")
        if path.is_dir():
            for candidate in _collect_directory(path, given):
                display = candidate.as_posix()
                records.extend(_load_file(candidate, display))
                files.append(display)
        elif path.is_file():
            display = path.as_posix()
            records.extend(_load_file(path, display))
            files.append(display)
        else:
            raise InputError(f"input is neither a file nor a directory: {given}")
    if not records:
        raise InputError("no usage records found in: " + ", ".join(paths))
    return LoadedUsage(records=records, files=files)
