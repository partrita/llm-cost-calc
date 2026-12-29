"""Model price table, built-in reference rates and custom ``--pricing`` loader.

Prices are expressed in USD per 1,000,000 tokens. Every built-in entry is a
reference list price kept in the repository for offline estimation only — check
the provider's official pricing page before relying on the result, and use
``--pricing FILE`` to override or extend the table.
"""

from __future__ import annotations

import json
import math
from dataclasses import dataclass
from pathlib import Path

PRICING_UPDATED_AT = "2026-12-29"
PRICING_NOTE = (
    "Reference list prices for illustration only - verify against the provider's official "
    "pricing page and override with --pricing FILE."
)


class PricingError(ValueError):
    """Raised when a custom pricing file cannot be read or fails validation."""


@dataclass(frozen=True)
class ModelPrice:
    """USD per 1M tokens for one model."""

    input: float
    cached_input: float
    output: float
    provider: str = "custom"

    def cost(self, input_tokens: int, cached_input_tokens: int, output_tokens: int) -> float:
        """Cost in USD. ``input_tokens`` is the total input and already includes cached tokens."""
        uncached = input_tokens - cached_input_tokens
        return (
            uncached * self.input
            + cached_input_tokens * self.cached_input
            + output_tokens * self.output
        ) / 1_000_000.0

    def cache_savings(self, cached_input_tokens: int) -> float:
        """USD saved by serving cached input tokens instead of paying the full input rate."""
        discount = max(self.input - self.cached_input, 0.0)
        return cached_input_tokens * discount / 1_000_000.0


# (model id, provider, input $/1M, cached_input $/1M, output $/1M)
_BUILTIN_ROWS: tuple[tuple[str, str, float, float, float], ...] = (
    # OpenAI
    ("gpt-5", "openai", 1.25, 0.125, 10.00),
    ("gpt-5-mini", "openai", 0.25, 0.025, 2.00),
    ("gpt-5-nano", "openai", 0.05, 0.005, 0.40),
    ("gpt-4.1", "openai", 2.00, 0.50, 8.00),
    ("gpt-4.1-mini", "openai", 0.40, 0.10, 1.60),
    ("gpt-4.1-nano", "openai", 0.10, 0.025, 0.40),
    ("gpt-4o", "openai", 2.50, 1.25, 10.00),
    ("gpt-4o-mini", "openai", 0.15, 0.075, 0.60),
    ("o3", "openai", 2.00, 0.50, 8.00),
    ("o3-mini", "openai", 1.10, 0.55, 4.40),
    ("o4-mini", "openai", 1.10, 0.275, 4.40),
    # Anthropic
    ("claude-opus-4-5", "anthropic", 5.00, 0.50, 25.00),
    ("claude-sonnet-4-5", "anthropic", 3.00, 0.30, 15.00),
    ("claude-haiku-4-5", "anthropic", 1.00, 0.10, 5.00),
    ("claude-opus-4-1", "anthropic", 15.00, 1.50, 75.00),
    ("claude-opus-4", "anthropic", 15.00, 1.50, 75.00),
    ("claude-sonnet-4", "anthropic", 3.00, 0.30, 15.00),
    ("claude-3-5-sonnet", "anthropic", 3.00, 0.30, 15.00),
    ("claude-3-5-haiku", "anthropic", 0.80, 0.08, 4.00),
    ("claude-3-haiku", "anthropic", 0.25, 0.03, 1.25),
    # Google
    ("gemini-2.5-pro", "google", 1.25, 0.31, 10.00),
    ("gemini-2.5-flash", "google", 0.30, 0.075, 2.50),
    ("gemini-2.5-flash-lite", "google", 0.10, 0.025, 0.40),
    ("gemini-2.0-flash", "google", 0.10, 0.025, 0.40),
    ("gemini-2.0-flash-lite", "google", 0.075, 0.01875, 0.30),
)


@dataclass(frozen=True)
class PricingTable:
    """A model -> price lookup with fuzzy matching for dated model ids."""

    models: dict[str, ModelPrice]
    updated_at: str
    source: str = "builtin"
    note: str = PRICING_NOTE

    def resolve(self, model: str) -> tuple[str | None, str | None]:
        """Resolve ``model`` to a pricing key.

        Returns ``(key, kind)`` where ``kind`` is ``"exact"``, ``"casefold"`` or
        ``"prefix"`` (e.g. ``gpt-4o-mini-2024-07-18`` -> ``gpt-4o-mini``), or
        ``(None, None)`` when no entry matches.
        """
        if model in self.models:
            return model, "exact"
        lowered = model.lower()
        for key in self.models:
            if key.lower() == lowered:
                return key, "casefold"
        best_key: str | None = None
        best_len = -1
        for key in self.models:
            k = key.lower()
            if len(k) <= best_len:
                continue
            if lowered.startswith(k + "-") or lowered.startswith(k + "@") or lowered.startswith(k + ":"):
                best_key = key
                best_len = len(k)
        if best_key is not None:
            return best_key, "prefix"
        return None, None

    def sorted_names(self) -> list[str]:
        """Built-in rows stay in provider order; extra rows follow alphabetically."""
        order = [row[0] for row in _BUILTIN_ROWS if row[0] in self.models]
        seen = set(order)
        extras = sorted(name for name in self.models if name not in seen)
        return order + extras


def builtin_pricing() -> PricingTable:
    """Return a fresh copy of the built-in reference pricing table."""
    models = {
        name: ModelPrice(input=inp, cached_input=cached, output=out, provider=provider)
        for name, provider, inp, cached, out in _BUILTIN_ROWS
    }
    return PricingTable(models=models, updated_at=PRICING_UPDATED_AT, source="builtin", note=PRICING_NOTE)


def _price_number(entry: dict, key: str, model: str, *, required: bool) -> float | None:
    if key not in entry:
        if required:
            raise PricingError(f"model '{model}': missing required key '{key}'")
        return None
    value = entry[key]
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise PricingError(f"model '{model}': '{key}' must be a number")
    number = float(value)
    if not math.isfinite(number) or number < 0:
        raise PricingError(f"model '{model}': '{key}' must be a finite number >= 0")
    return number


def load_pricing_file(path: str | Path, base: PricingTable | None = None) -> PricingTable:
    """Load a custom pricing JSON file and merge it over the built-in table.

    File shape::

        {
          "updated_at": "2026-12-29",
          "mode": "merge",            // or "replace"
          "models": {
            "gpt-5": {"input": 1.25, "cached_input": 0.125, "output": 10.0},
            "my-model": {"input": 0.2, "cached_input": 0.1, "output": 0.6, "provider": "internal"}
          }
        }
    """
    pricing_path = Path(path)
    try:
        text = pricing_path.read_text(encoding="utf-8-sig")
    except OSError as exc:
        raise PricingError(f"cannot read pricing file {path}: {exc}") from exc
    try:
        data = json.loads(text)
    except json.JSONDecodeError as exc:
        raise PricingError(
            f"{path}: invalid JSON at line {exc.lineno} column {exc.colno}: {exc.msg}"
        ) from exc
    if not isinstance(data, dict):
        raise PricingError(f"{path}: top-level JSON value must be an object")

    base_table = base if base is not None else builtin_pricing()
    mode = data.get("mode", "merge")
    if mode not in ("merge", "replace"):
        raise PricingError(f"{path}: 'mode' must be \"merge\" or \"replace\", got {mode!r}")

    raw_models = data.get("models")
    if not isinstance(raw_models, dict) or not raw_models:
        raise PricingError(f"{path}: 'models' must be a non-empty object")

    parsed: dict[str, ModelPrice] = {}
    for name, entry in raw_models.items():
        if not isinstance(name, str) or not name.strip():
            raise PricingError(f"{path}: model names must be non-empty strings")
        if not isinstance(entry, dict):
            raise PricingError(f"{path}: model '{name}' must be an object")
        inp = _price_number(entry, "input", name, required=True)
        out = _price_number(entry, "output", name, required=True)
        cached = _price_number(entry, "cached_input", name, required=False)
        assert inp is not None and out is not None
        if cached is None:
            cached = inp
        if cached > inp:
            raise PricingError(
                f"{path}: model '{name}': cached_input ({cached}) cannot exceed input ({inp})"
            )
        provider = entry.get("provider")
        if provider is None:
            inherited = base_table.models.get(name) if mode == "merge" else None
            provider = inherited.provider if inherited is not None else "custom"
        if not isinstance(provider, str):
            raise PricingError(f"{path}: model '{name}': 'provider' must be a string")
        parsed[name.strip()] = ModelPrice(input=inp, cached_input=cached, output=out, provider=provider)

    if mode == "replace":
        models = dict(parsed)
        updated_at = str(data.get("updated_at", "unknown"))
        note = str(data.get("note", PRICING_NOTE))
    else:
        models = dict(base_table.models)
        models.update(parsed)
        updated_at = str(data.get("updated_at", base_table.updated_at))
        note = str(data.get("note", base_table.note))

    return PricingTable(models=models, updated_at=updated_at, source=str(path), note=note)
