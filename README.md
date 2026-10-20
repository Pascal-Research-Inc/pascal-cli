# Pascal CLI

A command line tool for [Pascal](https://pascal.trade), designed for people and agents alike.

Browse markets and retrieve full market details through Pascal's public API, with field selection, 
and human-readable or structured JSON output. Market reads require no credentials.
Use `version` to check your installation.

## Installation

### Binary download

Install the latest release on macOS or Linux, on x86_64 or ARM64:

```sh
curl -fsSL https://github.com/Pascal-Research-Inc/pascal-cli/releases/latest/download/install.sh | sh
```

The installer verifies the archive's SHA-256 checksum and installs `pascal` to
`~/.local/bin`. Override the directory with `PASCAL_INSTALL_DIR`. Add it to your PATH:

```sh
export PATH="$HOME/.local/bin:$PATH"
```

To pin a version:

```sh
curl -fsSL https://github.com/Pascal-Research-Inc/pascal-cli/releases/download/v0.1.0/install.sh | sh -s -- v0.1.0
```

Binary installation requires a published release. Use Cargo until the first release
is available.

### Cargo

Requires Rust 1.97 or later. Install it through [rustup](https://rustup.rs), then
install from GitHub:

```sh
cargo install --locked --git https://github.com/Pascal-Research-Inc/pascal-cli.git
```

Add `--tag v0.1.0` to pin the Cargo installation to a release.

Or install from a local checkout:

```sh
cargo install --locked --path .
```

## Usage

```sh
pascal --help
pascal version
pascal market list --limit 5
pascal market list --sort symbol
pascal market list --limit 5 -o json
pascal market list --limit 1 --fields all
pascal market get EXAMPLE.ALICE
```

`version` runs locally without making an API request. Examples use `EXAMPLE.ALICE`
as a placeholder; replace it with a symbol returned by `market list`.

## Markets

`market list` fetches unresolved markets from `GET https://data.pascal.trade/api/v1/markets`
and ranks them by rolling 24-hour contract volume, highest first, with symbols
ascending to break ties. Use `--sort symbol` for alphabetical order. `--limit`
defaults to 20 and bounds displayed results; this endpoint returns the whole list,
so sorting and limiting happen locally, in that order.

Example table output:

```text
SYMBOL         EVENT DESCRIPTION  MARKET DESCRIPTION  MARK PRICE  BEST BID  BEST ASK  VOLUME 24H
EXAMPLE.ALICE  Example election   Alice               0.615000    0.610000  0.620000  210
EXAMPLE.BOB    Example election   Bob                 0.380000    0.375000  -         14
```

By default, rows contain `symbol`, `event_description`, `market_description`,
`mark_price`, `best_bid`, `best_ask`, and `volume_24h`. Prices are exact USD
strings per contract. Missing selected values are `null` in JSON and display as `-`
in human output. The CLI does no floating-point arithmetic.

`volume_24h` is the sum of taker buy and sell contract volumes in `stats.last_24h`,
counting each trade once. It is an exact integer string, rather than a USD amount.
Unavailable volume is `null` in JSON and sorts after known volumes, including zero.

```json
{"ok":true,"data":[{"symbol":"EXAMPLE.ALICE","event_description":"Example election","market_description":"Alice","mark_price":"0.615000","best_bid":"0.610000","best_ask":"0.620000","volume_24h":"210"}],"meta":{"schema_version":1,"seq":"9007199254740993","state_time_ms":"1791900000000","server_time_ms":"1791900000010","total":2,"truncated":true}}
```

`meta.total` is the number returned by the API before limiting, and `truncated` tells
an agent whether the CLI omitted rows. The length of `data` gives the displayed count.
Sequence numbers and timestamps are preserved as strings when provided by the API.

`market get <SYMBOL>` returns one market, including resolved markets. It uses the
public, read-only `POST /api/v1/markets/search` endpoint with an exact symbol filter.
Symbols are trimmed and normalized to uppercase. They must use `EVENT.MARKET` format
with exactly one dot and nonempty parts; invalid formats return `USAGE` with exit
code 2 before any request. By default, `data` contains the full market object. Human
output displays its fields as key/value lines, with nested objects and arrays shown
as indented JSON. A valid symbol with no matching market returns `SYMBOL_NOT_FOUND`
with exit code 1. Freshness metadata accompanies the JSON result.

For example, `market get EXAMPLE.ALICE --fields symbol,mark_price,stats -o table`:

```text
symbol      EXAMPLE.ALICE
mark_price  0.615000
stats:
  {
    "all_time": {
      "taker_buy_volume": "1200"
    }
  }
```

### Field selection

Use `--fields` on either command to select comma-separated top-level fields.
`--fields all` returns full details, including nested display attributes, statistics,
and resolution data supplied by the API. Both formats support every selectable
field. List columns and detail lines follow the requested field order.

`event_description` and `market_description` copy the corresponding fields from
`display_attributes`. These and the calculated `volume_24h` field are available
on both list and get, including with `--fields all`.

```sh
pascal market list --fields symbol,mark_price,taker_fee_rate -o table
pascal market list --limit 1 --fields all -o json
pascal market get EXAMPLE.ALICE -o json
pascal market get EXAMPLE.ALICE --fields symbol,rules_url,resolution -o json
```

Selection leaves metadata intact; duplicate names are ignored. Empty or unknown
names, and combining `all` with other names, produce a usage error before any API
request. `all` preserves the API's fields and omissions, including new fields,
while selected missing fields become `null`. Fields and limits shape the local
output; they do not reduce the list endpoint's response size.

Requests default to a 15-second timeout covering connection and response body reads.
Override with `--timeout` or `PASCAL_CLI_TIMEOUT`. Requests are not automatically retried.
Requests use Pascal's production API at `https://data.pascal.trade`.

## Planned features

Future development includes command discovery, additional market data, account
reads, streams, and trading:

| Feature | Purpose |
| --- | --- |
| `schema [COMMAND...]` | Offline descriptions of arguments, output fields, effects, and credentials. |
| `market search`, `book`, `trades`, `candles` | Filtered discovery and ordering, liquidity, and history. |
| `account show`, `positions`, `orders`, `fills`, `transfers`, `history`, `pnl` | Public account state, history, and summaries. |
| `watch book`, `trades`, `candles`, `markets`, `account` | NDJSON streams bounded by duration or message count. |
| `credentials import`, `status`, `remove` | Select an account and configure its delegated trading key. |
| `orders place`, `replace`, `cancel` | Signed requests with order identifiers and outcome reconciliation. |
| `mcp` | Local MCP server exposing the same commands, starting with public reads. |

## Output contract

Output defaults to human-readable `table` format on a terminal and JSON when piped.
Choose explicitly with `-o json` or `-o table`; command-line flags override
`PASCAL_CLI_OUTPUT`. The output flag works before or after the command.

```sh
pascal version -o table
# version  0.1.0

pascal version -o json
# {"ok":true,"data":{"version":"0.1.0"},"meta":{"schema_version":1}}
```

JSON mode writes one compact response followed by a newline to stdout. Failures use
`{"ok":false,"error":{"category":"validation","code":"USAGE","message":"unexpected argument '--unknown' found"}}`.
Categories provide stable failure groups; codes identify specific failures.
Messages are for people and may change.
Notes and diagnostics use stderr.
JSON usage errors use a concise, single-line message, preserving required argument
names. In table mode, usage errors use clap's help and suggestions on stderr.

Human-readable output displays arrays of objects as tables, falling back to vertical
records when a table would exceed 120 characters. Single objects use key/value lines.
Table columns include keys from every row, with missing values shown as `-`. Nested
values use compact JSON in tables and indented JSON in vertical layouts. Arrays of
scalar or mixed values use a single `VALUE` column.

API errors preserve Pascal's `code` and `message`. Transport failures use `TIMEOUT` or
`NETWORK_ERROR`. Invalid JSON or response shapes use `INVALID_RESPONSE`; responses
without a usable API error fall back to `HTTP_<status>`, such as `HTTP_429`.

| Category | Examples | Handling |
| --- | --- | --- |
| `validation` | `USAGE`, `INVALID_JSON`, `INVALID_REQUEST` | Correct the input or request. |
| `not_found` | `SYMBOL_NOT_FOUND` | Check the symbol. |
| `rate_limit` | `RATE_LIMITED`, HTTP 429 | Slow down before retrying. |
| `network` | Transport `TIMEOUT`, `NETWORK_ERROR` | Consider a bounded retry for reads. |
| `unavailable` | `NOT_READY`, `BACKPRESSURE`, `HISTORY_NOT_READY`, API `TIMEOUT`, `BAD_GATEWAY`, `SERVICE_UNAVAILABLE`, HTTP 502/503/504 | Retry reads after a delay. |
| `api` | Unknown API errors, `INVALID_RESPONSE`, other HTTP errors | Inspect the code and message. |
| `io` | `OUTPUT_FAILED` | Address the output failure. |
| `internal` | `HTTP_CLIENT` | Investigate the local failure. |

Known API codes determine the category. For unknown codes, HTTP 429 maps to
`rate_limit`, HTTP 502/503/504 to `unavailable`, and other statuses to `api`.
The original code and message are preserved in every case. Categories describe
failures; they do not guarantee that repeating an operation is safe.

`--help` and `--version` always print text and exit successfully. Use the `version`
command for structured version information. Ordinary commands do not prompt.

Exit codes are `0` for success, `1` for command or output failure, and `2` for invalid
invocation. A closed output pipe exits quietly. If stdout fails for another reason,
the CLI exits nonzero and attempts to report the error on stderr.

`meta.schema_version` identifies the JSON output contract. Breaking changes increment
it; additive fields may be introduced within a version. Consumers should tolerate
unknown fields.

## Development

The Rust toolchain is pinned in `rust-toolchain.toml`. Run commands from a checkout
without installing:

```sh
cargo run -- market list --limit 5
```

Run the checks:

```sh
cargo fmt --all -- --check
sh -n install.sh
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
python3 -m unittest discover -s tests -p test_install.py
```

With [just](https://github.com/casey/just), run `just ci` for the same checks. The
[Fast workflow](.github/workflows/fast.yml) runs separate lint and test jobs for pull
requests, pushes to `main`, and merge queues. Both jobs use the pinned Rust toolchain.
They share a dependency cache, with cache writes restricted to `main` runs.
Process tests run the actual binary and check stdout, stderr, response shapes, and
exit codes. Shared-dispatch tests use a private local mock API and cover list/detail
reads, field selection, exact values, missing symbols, error decoding, and request
timeout. Ordering tests cover exact volume sums, ties, unavailable statistics, and
sorting before the limit. Installer tests use local archives and a stub downloader
to check platform selection, version pinning, checksum verification, and download failures.

Command definitions live in `src/cli.rs`, with handlers in `src/commands/`.
The shared `commands::run` entry point returns structured data and metadata.
`src/api.rs` handles HTTP requests and API responses; `src/output.rs` renders results.

### Releases

After committing and pushing the release changes, push a tag matching the package
version in `Cargo.toml`:

```sh
git tag v0.1.0
git push origin v0.1.0
```

The [Release workflow](.github/workflows/release.yml) tests and builds all four
platforms, then publishes their archives, `SHA256SUMS`, and `install.sh` together.
Tags with a prerelease suffix publish prereleases. To check builds without
publishing, run the workflow manually against a branch from GitHub Actions.
