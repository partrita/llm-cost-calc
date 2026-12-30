//! Verbatim argparse help and usage texts (generated from the v0.1.0 baseline at COLUMNS=80).
pub const TOP_HELP: &str = r##"usage: llm-cost-calc [-h] [--version] COMMAND ...

Offline LLM token-usage cost calculator: per-model cost, prompt-cache savings
and daily spikes.

positional arguments:
  COMMAND
    report    build a cost report from JSONL/CSV usage logs (files or
              directories)
    models    list the built-in (or custom) pricing table
    version   print the version

options:
  -h, --help  show this help message and exit
  --version   show program's version number and exit
"##;
pub const TOP_USAGE: &str = r##"usage: llm-cost-calc [-h] [--version] COMMAND ...
"##;

pub const REPORT_HELP: &str = r##"usage: llm-cost-calc report [-h] [--format {text,json,markdown}]
                            [--pricing FILE] [--spike-factor FLOAT]
                            [--window-days N] [--min-history N]
                            [--fail-over USD] [-o FILE]
                            FILE_OR_DIR [FILE_OR_DIR ...]

Read usage logs and print a cost / cache-savings / spike report.

positional arguments:
  FILE_OR_DIR           JSONL, NDJSON, CSV or JSON files (or directories)

options:
  -h, --help            show this help message and exit
  --format {text,json,markdown}
                        output format (default: text)
  --pricing FILE        custom pricing JSON (merged over the built-in table)
  --spike-factor FLOAT  a day is a spike when its cost is >= FLOAT x the
                        median of previous days (default: 2.0)
  --window-days N       how many previous active days form the baseline window
                        (default: 7)
  --min-history N       minimum number of prior active days before spike
                        detection starts (default: 2)
  --fail-over USD       exit 1 when the total estimated cost exceeds USD (CI
                        budget gate)
  -o FILE, --output FILE
                        write the report to FILE instead of stdout
"##;
pub const REPORT_USAGE: &str = r##"usage: llm-cost-calc report [-h] [--format {text,json,markdown}]
                            [--pricing FILE] [--spike-factor FLOAT]
                            [--window-days N] [--min-history N]
                            [--fail-over USD] [-o FILE]
                            FILE_OR_DIR [FILE_OR_DIR ...]
"##;

pub const MODELS_HELP: &str = r##"usage: llm-cost-calc models [-h] [--pricing FILE]
                            [--format {text,json,markdown}]

options:
  -h, --help            show this help message and exit
  --pricing FILE        custom pricing JSON to merge over the built-in table
  --format {text,json,markdown}
                        output format (default: text)
"##;
pub const MODELS_USAGE: &str = r##"usage: llm-cost-calc models [-h] [--pricing FILE]
                            [--format {text,json,markdown}]
"##;

pub const VERSION_HELP: &str = r##"usage: llm-cost-calc version [-h]

options:
  -h, --help  show this help message and exit
"##;
pub const VERSION_USAGE: &str = r##"usage: llm-cost-calc version [-h]
"##;
