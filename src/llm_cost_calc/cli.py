"""Command line interface for llm-cost-calc.

Exit codes:
  0  success
  1  input/parsing error, or total cost above --fail-over
  2  invalid command-line option
"""

from __future__ import annotations

import argparse
import math
import sys
from pathlib import Path

from . import __version__
from .parsing import InputError, load_usage
from .pricing import PricingError, builtin_pricing, load_pricing_file
from .render import (
    render_json,
    render_markdown,
    render_models_json,
    render_models_markdown,
    render_models_text,
    render_text,
)
from .report import build_report

PROG = "llm-cost-calc"


class _UsageError(Exception):
    """Invalid option value detected after argparse (mapped to exit code 2)."""


class _Parser(argparse.ArgumentParser):
    def error(self, message: str) -> None:  # type: ignore[override]
        self.print_usage(sys.stderr)
        print(f"{self.prog}: error: {message}", file=sys.stderr)
        raise _UsageError(message)


def _build_parser() -> argparse.ArgumentParser:
    parser = _Parser(
        prog=PROG,
        description="Offline LLM token-usage cost calculator: per-model cost, prompt-cache savings and daily spikes.",
    )
    parser.add_argument("--version", action="version", version=f"%(prog)s {__version__}")
    sub = parser.add_subparsers(dest="command", metavar="COMMAND", required=True, parser_class=_Parser)

    report = sub.add_parser(
        "report",
        help="build a cost report from JSONL/CSV usage logs (files or directories)",
        description="Read usage logs and print a cost / cache-savings / spike report.",
    )
    report.add_argument("paths", nargs="+", metavar="FILE_OR_DIR", help="JSONL, NDJSON, CSV or JSON files (or directories)")
    report.add_argument(
        "--format",
        dest="fmt",
        choices=("text", "json", "markdown"),
        default="text",
        help="output format (default: text)",
    )
    report.add_argument("--pricing", metavar="FILE", help="custom pricing JSON (merged over the built-in table)")
    report.add_argument(
        "--spike-factor",
        type=float,
        default=2.0,
        metavar="FLOAT",
        help="a day is a spike when its cost is >= FLOAT x the median of previous days (default: 2.0)",
    )
    report.add_argument(
        "--window-days",
        type=int,
        default=7,
        metavar="N",
        help="how many previous active days form the baseline window (default: 7)",
    )
    report.add_argument(
        "--min-history",
        type=int,
        default=2,
        metavar="N",
        help="minimum number of prior active days before spike detection starts (default: 2)",
    )
    report.add_argument(
        "--fail-over",
        type=float,
        default=None,
        metavar="USD",
        help="exit 1 when the total estimated cost exceeds USD (CI budget gate)",
    )
    report.add_argument("-o", "--output", metavar="FILE", help="write the report to FILE instead of stdout")

    models = sub.add_parser("models", help="list the built-in (or custom) pricing table")
    models.add_argument("--pricing", metavar="FILE", help="custom pricing JSON to merge over the built-in table")
    models.add_argument(
        "--format",
        dest="fmt",
        choices=("text", "json", "markdown"),
        default="text",
        help="output format (default: text)",
    )

    sub.add_parser("version", help="print the version")

    return parser


def _load_pricing(pricing_path: str | None):
    if pricing_path is None:
        return builtin_pricing()
    return load_pricing_file(pricing_path)


def _validate_report_options(args: argparse.Namespace) -> None:
    factor = args.spike_factor
    if not math.isfinite(factor) or factor <= 1.0:
        raise _UsageError(f"--spike-factor must be a finite number greater than 1.0, got {factor}")
    if args.window_days < 1:
        raise _UsageError(f"--window-days must be >= 1, got {args.window_days}")
    if args.min_history < 1:
        raise _UsageError(f"--min-history must be >= 1, got {args.min_history}")
    if args.min_history > args.window_days:
        raise _UsageError(
            f"--min-history ({args.min_history}) cannot be greater than --window-days ({args.window_days})"
        )
    if args.fail_over is not None and (not math.isfinite(args.fail_over) or args.fail_over < 0):
        raise _UsageError(f"--fail-over must be a finite USD amount >= 0, got {args.fail_over}")


def _cmd_report(args: argparse.Namespace) -> int:
    _validate_report_options(args)
    try:
        pricing = _load_pricing(args.pricing)
    except PricingError as exc:
        print(f"{PROG}: error: {exc}", file=sys.stderr)
        return 1
    try:
        usage = load_usage(args.paths)
    except InputError as exc:
        print(f"{PROG}: error: {exc}", file=sys.stderr)
        return 1

    report = build_report(
        usage.records,
        pricing,
        usage.files,
        spike_factor=args.spike_factor,
        window_days=args.window_days,
        min_history=args.min_history,
    )

    if args.fmt == "json":
        rendered = render_json(report)
    elif args.fmt == "markdown":
        rendered = render_markdown(report)
    else:
        rendered = render_text(report)

    if args.output:
        try:
            Path(args.output).write_text(rendered, encoding="utf-8")
        except OSError as exc:
            print(f"{PROG}: error: cannot write {args.output}: {exc}", file=sys.stderr)
            return 2
        print(f"wrote {args.fmt} report to {args.output}", file=sys.stderr)
    else:
        sys.stdout.write(rendered)

    if args.fail_over is not None and report.total_cost_usd > args.fail_over:
        print(
            f"{PROG}: error: total cost ${report.total_cost_usd:.4f} exceeds --fail-over ${args.fail_over:.4f}",
            file=sys.stderr,
        )
        return 1
    return 0


def _cmd_models(args: argparse.Namespace) -> int:
    try:
        pricing = _load_pricing(args.pricing)
    except PricingError as exc:
        print(f"{PROG}: error: {exc}", file=sys.stderr)
        return 1
    if args.fmt == "json":
        sys.stdout.write(render_models_json(pricing))
    elif args.fmt == "markdown":
        sys.stdout.write(render_models_markdown(pricing))
    else:
        sys.stdout.write(render_models_text(pricing))
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = _build_parser()
    try:
        args = parser.parse_args(argv)
    except _UsageError:
        return 2
    except SystemExit as exc:  # --version / --help
        code = exc.code
        return code if isinstance(code, int) else 0

    try:
        if args.command == "report":
            return _cmd_report(args)
        if args.command == "models":
            return _cmd_models(args)
        if args.command == "version":
            sys.stdout.write(f"{PROG} {__version__}\n")
            return 0
    except _UsageError as exc:
        print(f"{PROG}: error: {exc}", file=sys.stderr)
        return 2
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
