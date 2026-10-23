# Pascal CLI

A command line tool for [Pascal](https://pascal.trade), built for agents and usable by people.

Browse markets through Pascal's public API. Market reads require no credentials.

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
- `response`: the complete successful response, including metadata.

The catalog also includes global options and a `failure` schema shared by usage and
runtime errors. `pascal schema market list` limits discovery to that command;
`pascal schema market` describes the group.

Input types are shared by CLI parsing and JSON callers. Market output schemas
currently describe a **partial view** of Pascal's API: known fields are documented,
additional API fields are allowed and preserved, and complex display metadata is
exposed as opaque objects. `x-pascal-schema-coverage: partial` marks these views.
This catalog is not a complete API specification. Backend-owned contract generation
is planned before expanding API coverage.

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

`src/models.rs` contains the current public API views, and `src/api.rs` handles
transport and response decoding. `Raw<T>` pairs preserved API JSON with its typed
view. Human rendering and final JSON serialization live in `src/output.rs` and
`src/output/`.

Register each command's parameter type, result alias, and network requirement in
`src/commands/schema.rs`. Contract tests check catalog coverage against the command
tree, validate actual results against their schemas, and exercise CLI/JSON input
validation. API tests use local mocks and do not require production connectivity.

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
