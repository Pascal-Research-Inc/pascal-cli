# Pascal CLI

A command line tool for [Pascal](https://pascal.trade), built for agents and usable by people.

The public API and its documentation are the integration contract. Building,
testing, and generating schemas require only this repository and public dependencies.

Read market data, account snapshots, and account history through Pascal's public
API. These commands require no credentials. Agents can use the same operations
through the built-in read-only MCP server.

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

Use Cargo to install changes that have not been published in a release.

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
pascal market list --limit 5
pascal market list --sort symbol
pascal market get EXAMPLE.ALICE
pascal market search "election" --limit 5
pascal market book EXAMPLE.ALICE
pascal market trades EXAMPLE.ALICE --limit 20
pascal market candles EXAMPLE.ALICE --interval 1h --limit 24
pascal account get OWNER
pascal account fills OWNER --symbol EXAMPLE.ALICE
pascal account transfers OWNER
pascal schema
pascal version -o json
```

Examples use `EXAMPLE.ALICE` as a placeholder; replace it with a symbol returned by
`market list`.

`market list` returns unresolved markets ranked by contracts traded in the last 24
hours, highest first, with symbols ascending to break ties. Use `--sort symbol` for
alphabetical order. The API returns every market, so the CLI sorts locally and then
applies `--limit` (default 20).

`market get <SYMBOL>` returns one market, including resolved markets. Symbols are
case-insensitive and must use `EVENT.MARKET` format.

`OWNER` is the account owner's base58 Solana public key. Account reads always
require an explicit owner. `account get` shows collateral, open orders, positions,
and pending transfers; `--symbol` filters orders and positions, and
`--exclude-orders` omits orders.

Search accepts 3 to 64 characters after trimming, `--status live|resolved|all`, and
`--sort volume_24h|volume_all_time`. Its limit is 1 to 100, default 20. Candles
accept `--interval 1m|5m|15m|1h|4h|12h|1d`, `--end-time-ms` (exclusive, defaults to
now), and a limit of 1 to 500, default 20.

### Pagination and freshness

Trades, fills, and transfers return one page per invocation, with a limit of 1 to
500 (default 20). JSON pages have `data.items` and an optional `data.next_cursor`.
Continue with the cursor unchanged:

```sh
pascal market trades EXAMPLE.ALICE --before-cursor 'CURSOR'
```

Use `--at-or-before-seq 'SEQUENCE'` to start from an inclusive exchange sequence
number, then continue with cursors. The two starting-point flags are mutually
exclusive. Fill history also supports a single-market `--symbol` filter.

Freshness metadata is preserved in `meta`; an account or book snapshot may be
served from a short-lived cache. These are bounded REST reads, not live streams.
The CLI does not fetch subsequent pages or retry automatically.

## Output

On a terminal, commands print a fixed human-readable view. When stdout is piped, or
with `-o json`, they print one JSON response with complete data. To choose specific
fields, filter the JSON with a tool such as [jq](https://jqlang.org):

```sh
pascal market list -o json | jq '.data[] | {symbol, mark_price}'
```

`-o` overrides `PASCAL_CLI_OUTPUT`. Successful responses look like this:

```json
{"ok":true,"data":[{"symbol":"EXAMPLE.ALICE","mark_price":"0.615000","...":"..."}],"meta":{"schema_version":2,"seq":"9007199254740993","state_time_ms":"1791900000000","server_time_ms":"1791900000010","total":2,"truncated":true}}
```

`data` keeps the field names and exact decimal strings of
[Pascal's API](https://docs.pascal.trade/llms.txt), including fields added to the API
after this release. `meta.total` counts results before `--limit`, and `truncated` says
whether any were omitted.

Failures exit with status 1:

```json
{"ok":false,"error":{"category":"not_found","code":"SYMBOL_NOT_FOUND","message":"Market not found: EXAMPLE.CAROL","retryable":false}}
```

`code` is Pascal's API error code when the API returned one. Otherwise it is a CLI
code: `TIMEOUT`, `NETWORK_ERROR`, `INVALID_RESPONSE`, or `HTTP_<status>`.
`INVALID_RESPONSE` means the API returned data the CLI did not expect, such as a
missing required field. Invalid arguments exit with status 2 and a structured
`USAGE` error in JSON mode. In table mode, errors are text on stderr; JSON
responses, including failures, use stdout. Help and `--version` are text exceptions.

Requests use Pascal's production API at `https://data.pascal.trade` with a 15-second
timeout, which `--timeout` or `PASCAL_CLI_TIMEOUT` overrides. Requests are not retried.

## Schema

`pascal schema` is an offline command catalog for the installed binary. Each command
includes its arguments, examples, authentication and network requirements, and
standalone JSON Schemas for:

- `input`: shared operation parameters, including typed defaults, bounds, and enums.
- `output`: the successful response's `data`.

The catalog describes the `success` envelope once, including metadata. Validate a
successful result against `success` and its `data` against the command's `output`.
The shared `failure` schema covers usage and runtime errors. Global options are
described separately. `pascal schema market list` limits discovery to that command;
`pascal schema market` describes the group.

Input types are shared by CLI parsing and JSON callers. Response models in
`src/models.rs` follow the [public API reference](https://docs.pascal.trade/llms/api.txt),
with documented fields and descriptions. JSON Schemas are derived from these local
Rust types. Output enum values remain strings to accept new values, and optional
category-specific metadata fields describe the documented variants. JSON output
preserves complete API objects, including additional fields.

The catalog describes finite operations. `mcp` is a stdio service with its own
protocol, rather than a command returning one JSON response.

## MCP

Start the server with:

```sh
pascal mcp
```

For a host that accepts an `mcpServers` configuration:

```json
{"mcpServers":{"pascal":{"command":"pascal","args":["mcp"]}}}
```

The server exposes nine public read tools: market list, get, search, book, trades,
and candles; account get, fills, and transfers. Names use the form
`pascal_market_search`. Tool input schemas come from the same catalog as
`pascal schema`, and calls use the same operations as the CLI. Tool definitions
omit the optional MCP `outputSchema` to keep discovery small; response schemas
remain available through `pascal schema`. Successful and failed CLI envelopes are
returned as structured content, with a text fallback.
API and validation failures set `isError`; unknown tool names are protocol errors.

The server uses stdin/stdout exclusively for MCP messages, regardless of `-o`.
`--timeout` applies to each API request. It supports neither signing nor mutations
and needs no credentials. Closing stdin stops it. Existing CLI configuration files
are not written or changed.

### Output compatibility

This development branch targets CLI **0.2.0** and JSON contract **2**. The contract
version is independent of the CLI release and the API's `/api/v1` route version.

Compared with contract 1, market JSON now returns complete API objects by default.
Descriptions live under `display_attributes`, and `volume_24h` is derived from
`stats.last_24h` for human output rather than injected into the API object. The
`--fields` option has been removed; use JSON filters for projections. The `version`
subcommand remains available and returns the CLI and JSON contract versions.

Scripts depending on the former projections should stay pinned to their existing
release until updated for contract 2. Unknown additive API fields pass through;
known incompatible API shape changes produce `INVALID_RESPONSE`.

## Development

The Rust toolchain is pinned in `rust-toolchain.toml`. Run commands from a checkout:

```sh
cargo run -- market list --limit 5
```

Run the checks with [just](https://github.com/casey/just) using `just ci`, or directly:

```sh
cargo fmt --all -- --check
sh -n install.sh
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
python3 -m unittest discover -s tests -p test_install.py
```

`src/lib.rs` exposes the shared operations for future adapters. Command syntax lives
in `src/cli.rs`; validated operation parameters live in `src/params.rs`. Handlers in
`src/commands/` return typed `Success<T>` results without printing or constructing
human views. `src/response.rs` owns the versioned envelopes and metadata.

`src/models.rs` defines documented API responses and derives their schemas;
`src/api.rs` handles transport and response decoding. `Raw<T>` pairs preserved API
JSON with its typed model. Human rendering and final JSON serialization live in
`src/output.rs` and `src/output/`.

Register each command's parameter type, result alias, and network requirement in
`src/commands/schema.rs`. Contract tests check catalog coverage against the command
tree, validate actual results against their schemas, and exercise CLI/JSON input
validation. API and MCP tests use public documentation examples and local mocks;
they do not require production connectivity. The stdio test exercises a real MCP
handshake and tool discovery through the binary.

When the public API changes, update the affected response models from the public
reference, refresh the examples in `tests/fixtures/`, and run `just ci`. Review
`pascal schema` output for compatibility before releasing. Fixture sources and
test-specific adaptations are recorded in [tests/fixtures/README.md](tests/fixtures/README.md).

### Releases

After committing and pushing the release changes, push a tag matching the package
version in `Cargo.toml`:

```sh
git tag v0.2.0
git push origin v0.2.0
```

The [Release workflow](.github/workflows/release.yml) tests and builds all four
platforms, then publishes their archives, `SHA256SUMS`, and `install.sh` together.
Tags with a prerelease suffix publish prereleases. To check builds without
publishing, run the workflow manually against a branch from GitHub Actions.
