# Pascal CLI

A command line tool for [Pascal](https://pascal.trade), built for agents and usable by people.

The public API and its documentation are the integration contract. Building,
testing, and generating schemas require only this repository and public dependencies.

Read market data, account snapshots, and account history through Pascal's public
API. These commands require no credentials. Agents can use the same operations
through the built-in MCP server. Order writes use an explicitly configured trading
key; MCP trading is opt-in. AI agents should start with `pascal agent context`, which
prints a short guide to calling the CLI, units, Yes and No orders, the safe trading
loop, and recovery; it is built into the binary, so it always matches the installed
version.

For Claude Code or Codex, install the `pascal` skill, for reading markets and
trading, and the `pascal-setup` skill, for first-time setup, so the agent finds the
CLI on its own:

```sh
pascal agent install --target claude              # ~/.claude/skills
pascal agent install --target codex               # ~/.agents/skills
pascal agent install --target codex --scope project   # .agents/skills here
```

Run it again after upgrading. It updates the copies it installed, leaves files you
have edited alone unless you pass `--force`, and reports what it did for each skill.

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
pascal market event EXAMPLE
pascal market search "election" --limit 5
pascal market book EXAMPLE.ALICE
pascal market trades EXAMPLE.ALICE --limit 20
pascal market candles EXAMPLE.ALICE --interval 1h --limit 24
pascal account get
pascal account fills --owner OWNER --symbol EXAMPLE.ALICE
pascal account transfers --owner OWNER
pascal schema
pascal version -o json
```

Replace example symbols such as `EXAMPLE.ALICE` with symbols returned by
`market list`.

`market list` returns unresolved markets ranked by contracts traded in the last 24
hours, highest first, with symbols ascending to break ties. Use `--sort symbol` for
alphabetical order. The API returns every market, so the CLI sorts locally and then
applies `--limit` (default 20).

`market get <SYMBOL>` returns one market, including resolved markets. Symbols are
case-insensitive and must use `EVENT.MARKET` format. `market event <EVENT>` returns
every market in one event, such as each candidate in an election, including resolved
markets and ordered by symbol; the event code is the part of a symbol before the dot.

`OWNER` is the account owner's base58 Solana public key. Account reads and
`watch account` default to the configured account (see [Trading](#trading)); pass
`--owner OWNER` to read another public account. `account get` shows collateral,
open orders, positions, and pending transfers; `--symbol` filters orders and
positions, and `--exclude-orders` omits orders.

Search accepts 1 to 32 characters after trimming, `--status live|resolved|all`, and
`--order-by volume_24h|volume_all_time`. Its limit is 1 to 100, default 20. Candles
accept `--interval 1m|5m|15m|1h|4h|12h|1d`, `--end-time-ms` (exclusive, defaults to
now), and a limit of 1 to 500, default 20. Add an inclusive `--start-time-ms` for an
explicit range instead of a candle count.

### History

```sh
pascal account position-history --symbols EXAMPLE.ALICE --limit 20
pascal account resolutions
pascal account pnl --timeframe week
pascal account pnl-movers --window 7d
pascal market resolved --lookback 3d
pascal market mark-price-candles EXAMPLE.ALICE --interval 1h
pascal market mark-price-candles-batch --symbols EXAMPLE.ALICE,EXAMPLE.BOB
pascal market trades-batch --symbols EXAMPLE.ALICE,EXAMPLE.BOB
```

`account closed-positions` aliases `position-history`. Position and resolution
PnL excludes fees. `pnl` returns the API's complete stored histories for all four
timeframes (`day`, `week`, `month`, `all_time`); `--timeframe` keeps only one, which
makes the response several times smaller. Its table shows the latest sample per series. PnL and rewards are
cumulative since account inception, with no live point added by the CLI.
`pnl-movers` shows net trading PnL changes, including closed and resolved positions.

Batch reads accept up to 20 symbols; unknown symbols are omitted. Batch mark-price
candles are capped at 200 per market. Batch trades return recent trades; use
`market trades` to page further back. See each command's `--help` for filters and limits.

### Pagination and freshness

Trades, fills, transfers, and resolutions return one page per invocation, with a limit of 1 to
500 (default 20). JSON pages have `data.items` and an optional `data.next_cursor`.
Continue with the cursor unchanged:

```sh
pascal market trades EXAMPLE.ALICE --before-cursor 'CURSOR'
```

Use `--at-or-before-seq 'SEQUENCE'` to start from an inclusive exchange sequence
number, then continue with cursors. The two starting-point flags are mutually
exclusive. Fill history also supports a single-market `--symbol` filter.

Position history uses `--before-cursor` with a limit of 1 to 1,000 (default 20).
Keep `--symbols`, `--order-by close_time|realized_pnl`, and `--sort-order asc|desc`
unchanged when continuing from a cursor. It does not accept a sequence boundary.

Freshness metadata is preserved in `meta`; an account or book snapshot may be
served from a short-lived cache. These are bounded REST reads, not live streams.
The CLI does not fetch subsequent pages or retry REST requests automatically.

## WebSocket watch

Stream public market and account data over [WebSocket](https://docs.pascal.trade/llms/api.txt#market-data-websocket), without credentials:

```sh
pascal watch book EXAMPLE.ALICE
pascal watch trades EXAMPLE.ALICE
pascal watch all-trades
pascal watch filtered-trades
pascal watch candles EXAMPLE.ALICE --interval 1m
pascal watch mark-price-candles EXAMPLE.ALICE --interval 1m
pascal watch account
pascal watch markets
```

Terminals show readable updates; pipes and `-o json` produce JSON Lines, with API
snapshots and updates in `data.message`. Use `--count N` to limit data messages or
`--duration SECONDS` to limit runtime. Ctrl-C stops the stream.

Reconnects start a fresh subscription and report possible gaps; missed history is
not replayed. Use `--no-reconnect` to exit on disconnect. See
`pascal watch <command> --help` for options.

## Trading

Create a trading key in the Pascal web app (**Trading Keys > Create Key**; see the
[public onboarding instructions](https://docs.pascal.trade/llms/api.txt#generate-a-trading-key-in-the-browser)).
The app shows your account public key and the new key's private key. Give both to
the CLI:

```sh
pascal auth configure --owner OWNER   # paste the trading key's private key at the hidden prompt
pascal auth status
pascal auth check
```

The private key is never accepted as an argument, so it stays out of shell history
and process listings. Scripts can pipe it on stdin instead, for example
`pascal auth configure --owner OWNER < trading-key.txt`. It may be base58, 64-character
hex, or a Solana JSON byte array, holding a 32-byte seed or a 64-byte keypair. The
CLI checks that a keypair's public half matches its seed and rejects the owner's
wallet key.

A trading key can place and cancel orders only. Deposits, withdrawals, and
creating or revoking trading keys need the owner's wallet and stay in the web app.

`auth configure` stores the owner and trading key in one configuration file that
only you can read (mode 600), and reconfiguring replaces it atomically. The default
location is `$XDG_CONFIG_HOME/pascal/config.json`, or `~/.config/pascal/config.json`
when that variable is unset. Use `--config PATH` or `PASCAL_CLI_CONFIG` for another
file, such as one per bot. The CLI refuses to load a configuration readable by group
or other users. `auth configure` does not register a key on the exchange.

Instead of a file, you can set `PASCAL_OWNER_PUBLIC_KEY` and
`PASCAL_TRADING_PRIVATE_KEY`, the names used by the public Python quickstart. When
both are set, they replace the default file but not a file named with `--config` or
`PASCAL_CLI_CONFIG`. Setting only one is an error. Any process that can read the
environment can read the key, so prefer the file on shared machines. `auth status`
shows the owner, the derived signer, and whether they came from the environment or a
file, without contacting the exchange.

`auth check` reads the owner's active trading keys through the public API, matches
the locally derived signer, and checks expiration against the system clock. It
returns the owner, matching public key record, and API freshness metadata. Missing
keys return `TRADING_KEY_INACTIVE`; expired records return `TRADING_KEY_EXPIRED`.
This is an explicit check, separate from order submission; authorization can
change afterward. Keep the system clock synchronized.

`pascal doctor` checks everything an order depends on in one read-only command, and
gives a fix for each problem:

```sh
pascal doctor
```

| Check | Fails or warns when |
|---|---|
| `api_clock` | the API is unreachable, or this clock is more than 2 seconds off Pascal's (fail) |
| `credentials` | no usable configuration or environment variables (fail) |
| `trading_key` | the key is not registered or has expired (fail), or expires within 7 days (warn) |
| `collateral` | there is no free collateral (warn) |
| `open_orders` | never; it counts open orders and their markets |
| `order_limit` | `PASCAL_CLI_MAX_ORDER_USD` is not a valid amount (fail); otherwise it reports the limit in effect, or that none is set |

Each check reports `ok`, `warn`, `fail`, or `skipped`, a detail, and a `remedy` for
anything not ok. `data.ready` is false and the exit status is 1 when any check fails;
warnings alone do not block trading. Over MCP, `pascal_doctor` reports the server's
own `--max-order-usd`. The clock matters because writes expire 5,000 ms
after they are signed, and a drifting clock otherwise shows up only as
`CLIENT_TS_EXPIRED` or `CLIENT_TS_TOO_FAR_IN_FUTURE` rejections. Agents should run
`doctor` before trading; MCP exposes it as `pascal_doctor`.

Order commands use the configured owner; an optional `--owner` must match it.
These commands submit to production:

```sh
pascal order buy EXAMPLE.ALICE --outcome no --price 0.30 --size 10
pascal order sell EXAMPLE.ALICE --outcome no --price 0.45 --size 10
pascal order place EXAMPLE.ALICE --side bid --price 0.55 --size 10
pascal order cancel --client-order-id 1764547200000000
pascal order cancel --order-id 987654321
pascal order cancel-all EXAMPLE.ALICE
pascal order cancel-all --all-markets
```

Two read-only commands check orders without a key:

```sh
pascal order list --symbol EXAMPLE.ALICE
pascal order status --client-order-id 1764547200000000 --symbol EXAMPLE.ALICE
```

`order list` returns the account's open orders. `order status` looks up one order by
`--client-order-id` or `--order-id`. Pascal has no endpoint for fetching one order,
so it reads the account snapshot and the newest 500 fills together and reports:

- `open`: resting on the book, with the order and its fills so far.
- `closed`: no longer open, with its fills and the contracts filled. The CLI cannot
  tell a full fill from a partial fill that was later cancelled or expired.
- `not_found`: neither open nor in the newest fills. It may have been rejected,
  cancelled before filling, or never received; this does not prove a rejection.

Pass `--symbol` so other markets do not crowd the order's fills out of the page. When
older fills exist, `data.next_cursor` continues the search with `account fills
--before-cursor`. Fills from more than one exchange order mean the client order ID
was reused, and `data.order_ids` lists them all.

Order inputs, local credentials, and the owner match are checked before
confirmation. An interactive terminal shows the owner, signer, and operation,
then asks for confirmation. The same loaded key is used for submission. Scripts
must pass `--yes` to authorize submission; `--yes` also skips the terminal prompt.
Prices use exact decimal strings, never floating point.

Without `--client-order-id`, placement uses the current Unix time in microseconds
as the client order ID, and IDs assigned by one process always increase. Any ID must
be below `18446744073709551615` and unique across the owner's open orders. The ID
appears in the confirmation prompt, the result, and the details of any write error.

Add `--dry-run` to any order command for an unsigned local preview:

```sh
pascal order place EXAMPLE.ALICE --side bid --price 0.55 --size 1 --dry-run
```

A preview validates and normalizes the inputs, using the configured owner unless
`--owner` is supplied. It never loads the key, makes HTTP requests, or requires
confirmation. With an explicit owner, no configuration is needed.
It returns `data.dry_run: true` and the operation with its normalized parameters,
including an assigned client order ID. To submit exactly the previewed operation,
pass that ID with `--client-order-id`.
It does not verify account authorization, balances, tick rules, or exchange
acceptance. Use `auth check` separately to inspect the configured key. `--dry-run`
applies only to CLI order commands; MCP order tools still require acknowledgement
and submit writes when called.

`order place` supports limit orders with `--tif gtc|gtt|ioc` (default `gtc`),
`--post-only`, and `--reduce-only`. GTT requires `--expires-ts-ms`; other time-in-force
values forbid it. Atomic replacement uses `--replace-client-order-id` and optionally
one of `--allow-missing-replace` or `--replace-with-open-size`. Builder attribution
and market orders are not included in this stage.

`cancel-all SYMBOL` cancels the owner's resting orders in **one market**, across
all of the owner's trading keys. Its timestamp also affects orders in flight; see the
[public mass-cancel semantics](https://docs.pascal.trade/llms/api.txt#mass-cancel-orders).

`cancel-all --all-markets` is the kill switch. Pascal cancels one market per mass
cancel, so the CLI reads the account snapshot, sends one mass cancel for every market
with open orders, 10 markets per request, and sends the requests together. The
response has one entry per market, in the same form as [batch](#batches) items, and
the exit status is 1 if any market failed or 5 if any outcome is unknown. A market
that first gets open orders after the snapshot, which may be cached for up to a
second, is not included; check with `order list` afterwards.

Requests use the documented production permit format, Ed25519 signatures, the
local Unix millisecond clock, and a 5,000 ms receive window. Keep the system clock
synchronized. Each call sends one signed item and unwraps its batch response;
HTTP success alone does not establish that an order succeeded.

### Yes and No orders

`order buy` and `order sell` trade an outcome at that outcome's price, as the Pascal
app does. The exchange has one contract per market: holding Yes is a long position
and holding No is a short position. The CLI sends each order as the bid or ask from
Pascal's [documented mapping](https://docs.pascal.trade/llms/general.txt):

| Command | Sent to the exchange as |
|---|---|
| `buy --outcome yes --price P` | `BID` at P |
| `sell --outcome yes --price P` | `ASK` at P, reduce-only |
| `buy --outcome no --price P` | `ASK` at 1 - P |
| `sell --outcome no --price P` | `BID` at 1 - P, reduce-only |

Sells only reduce what you hold, so they never open the opposite position. Buying
the opposite outcome nets against your position: holding 10 Yes and buying 15 No
leaves 5 No. Yes is always the market's long outcome, even where the app names the
outcomes differently, for example after teams. The preview and confirmation prompt
show the order and the bid or ask it becomes; results and account positions use
exchange terms (bids and asks, positive sizes for long and negative for short).
Buys and sells accept `--tif`, `--expires-ts-ms`, `--post-only`, and
`--client-order-id`. Use `order place` to quote bids and asks directly or to replace
an order.

### Order size limit

`--max-order-usd X`, or `PASCAL_CLI_MAX_ORDER_USD`, rejects any buy, sell, place, or
batch item that could lock more than X USD of collateral, before anything is signed:

```sh
pascal order buy EXAMPLE.ALICE --outcome yes --price 0.60 --size 100 --max-order-usd 50
```

An order locks size × price for a bid and size × (1 - price) for an ask, so a buy
always locks size × the price of the outcome bought; fees are not included.
Reduce-only orders, including every sell, and cancels are never limited, so the limit
cannot block closing a position. Over the limit, the order fails with
`MAX_ORDER_USD_EXCEEDED` and exit status 1.

The limit is enforced by this CLI, not the exchange: anyone with the trading key can
bypass it by calling the API directly. The exchange's own limit is collateral, since
positions are fully collateralized, so fund a trading account with only what it may
risk. For agents, set the limit on the MCP server (see [MCP](#mcp)), where tool calls
cannot change it.

### Batches

`order batch` sends up to 50 orders in one request, so they reach the exchange
together instead of one CLI run at a time:

```sh
pascal order batch --file ladder.json --dry-run
pascal order batch --file ladder.json
```

The file is a JSON array. Each item uses its command's JSON input, which
`pascal schema order buy` and the other order commands describe:

```json
[
  {"buy": {"symbol": "EXAMPLE.ALICE", "outcome": "yes", "price": "0.30", "size": "10"}},
  {"buy": {"symbol": "EXAMPLE.ALICE", "outcome": "yes", "price": "0.29", "size": "10"}},
  {"place": {"symbol": "EXAMPLE.ALICE", "side": "ASK", "price": "0.35", "size": "10", "post_only": true}}
]
```

A batch holds only placements (`buy`, `sell`, and `place`) or only cancels, because
the API takes them at separate endpoints; `cancel-all` cannot be batched. `--file -`
reads stdin and therefore requires `--yes`. Before anything is signed, every item is
validated, given an owner and a client order ID, and checked against the key; one
invalid item rejects the whole batch locally. The prompt and `--dry-run` list every
item.

Each item succeeds or fails on its own. The response is `ok: true` with one entry per
item, in order, each exactly the response that order would have produced alone, and
`meta.failed` counts the failures. The exit status is 0 when every item succeeded, 1
when any failed, and 5 when any item's outcome is unknown; those items carry their
own `check_command`. If the request as a whole fails, the CLI returns one error, and
for an unknown outcome `error.details.items` lists each item's parameters and
`check_command`. After a partial failure, resend only the failed items, never the
whole batch.

### Uncertain write outcomes

Writes are never retried or redirected. A timeout, lost acknowledgement, or
unreadable response returns `WRITE_OUTCOME_UNKNOWN` with `retryable: false` and exit
status 5. The operation may already have applied. Errors include public request
details (owner, parameters, timestamp, and receive window) in `error.details`; table
mode prints the same details on stderr. Private keys and signatures are excluded.

`error.details.check_command` is the command that checks the write, for example:

```sh
pascal order status --client-order-id 1764547200000000 --symbol EXAMPLE.ALICE --owner OWNER
```

After a place, buy, or sell, `open` or `closed` means the order arrived. After a
cancel, `open` means the cancel did not apply. After `cancel-all`, the check is
`order list` for that market; with `--all-markets`, each market that failed names
its own check. Account snapshots may be cached for up to a second,
so compare `meta.state_time_ms` with `error.details.client_ts_ms` and check again
if the snapshot predates the write. `not_found` does not prove a rejection, and
client order IDs are unique only across open orders, so resubmitting after an order
closes can create another one. The CLI never resolves an uncertain write by itself.

### Controlled integration test

The automated workflow test uses local mocks. For a live verification, first
choose the configured owner, a real market, an acceptable one-contract limit
price, and a client order ID you have not used. These values must be reviewed
before submission. A post-only order avoids an immediate crossing execution but
can still fill while resting.

```sh
test_owner=OWNER_PUBLIC_KEY
test_symbol=EVENT.MARKET
test_price=YOUR_LIMIT_PRICE
test_client_order_id=UNUSED_CLIENT_ORDER_ID

pascal auth status
pascal auth check
pascal market book "$test_symbol"
pascal account get --owner "$test_owner" --symbol "$test_symbol"
pascal order place "$test_symbol" --owner "$test_owner" --side bid --price "$test_price" --size 1 --client-order-id "$test_client_order_id" --post-only --dry-run
```

Review the preview. Only after approving these exact production parameters,
submit the same operation and confirm the terminal prompt:

```sh
pascal order place "$test_symbol" --owner "$test_owner" --side bid --price "$test_price" --size 1 --client-order-id "$test_client_order_id" --post-only
pascal order status --owner "$test_owner" --client-order-id "$test_client_order_id" --symbol "$test_symbol" -o json
pascal order cancel --owner "$test_owner" --client-order-id "$test_client_order_id"
pascal order status --owner "$test_owner" --client-order-id "$test_client_order_id" --symbol "$test_symbol" -o json
```

Check that the order was open before the cancel and not open after it, and retain
the results. Cancel only that
order; `cancel-all` would affect unrelated orders in the market. If it has already
filled or closed, cancellation may return not found. For an unknown outcome,
follow the reconciliation guidance above instead of resubmitting. Refresh cached
snapshots and page through fills as needed. This manual test is not run by CI.

## Output

On a terminal, commands print a fixed human-readable view. When stdout is piped, or
with `-o json`, they print one JSON response with complete data (one per event for
watch). The human view shows times in UTC, prints the order book as a ladder with Yes
and No prices and the spread, shows positions as the outcome held (Yes or No) at that
outcome's prices, and summarizes PnL as each window's start, latest value, and change.
JSON keeps the API's exact fields: Unix millisecond timestamps, prices for the Yes
contract, and signed position sizes. To choose specific fields, filter the JSON with a tool such as [jq](https://jqlang.org):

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

`code` is Pascal's API error code when the API returned a definite rejection. Otherwise it is a CLI
code: `TIMEOUT`, `NETWORK_ERROR`, `INVALID_RESPONSE`, or `HTTP_<status>`. Errors with
one known fix also carry a `hint`: clock rejections, unauthorized or expired trading
keys, and insufficient collateral.
`INVALID_RESPONSE` means the API returned data the CLI did not expect, such as a
missing required field. Invalid arguments exit with status 2 and a structured
`USAGE` error in JSON mode. A write whose outcome is unknown exits with status 5
(see [Uncertain write outcomes](#uncertain-write-outcomes)). A batch with failed
items returns `ok: true` and exits with status 1, or 5 when an item's outcome is
unknown (see [Batches](#batches)). In table mode, errors are text on stderr; JSON
responses, including failures, use stdout. Help, `--version`, and `agent context` are
text exceptions.

Requests use Pascal's production API at `https://data.pascal.trade` with a 15-second
timeout, which `--timeout` or `PASCAL_CLI_TIMEOUT` overrides. REST requests are not retried.

## Schema

`pascal schema` is an offline command catalog for the installed binary. Each command
includes its arguments, examples, authentication and network requirements, and
standalone JSON Schemas for:

- `input`: shared operation parameters, including typed defaults, bounds, and enums.
- `output`: the successful response's `data`, or `data.message.data` for watch.

The catalog describes the `success` envelope once, including metadata. Validate a
successful result against `success` and its `data` against the command's `output`.
The shared `failure` schema covers usage and runtime errors. Global options are
described separately. `pascal schema market list` limits discovery to that command;
`pascal schema market` describes the group.

Watch commands use the shared `stream` envelope; validate `data.message.data`
against their `output`. Discover them with `pascal schema watch`.

Order commands with `--dry-run` return preview data instead of the normal exchange
result. Validate that data against the catalog's shared `preview` schema. Command
authentication and network metadata describe normal execution; previews are local.

Input types are shared by CLI parsing and JSON callers. Response models in
`src/models.rs` and `src/watch/models.rs` follow the [public API reference](https://docs.pascal.trade/llms/api.txt),
with documented fields and descriptions. JSON Schemas are derived from these local
Rust types. Output enum values remain strings to accept new values, and optional
category-specific metadata fields describe the documented variants. JSON output
preserves complete API objects, including additional fields.

The MCP stdio service is excluded from the catalog. Watch streams are CLI-only.

## MCP

Start the server with:

```sh
pascal mcp
```

For a host that accepts an `mcpServers` configuration:

```json
{"mcpServers":{"pascal":{"command":"pascal","args":["mcp"]}}}
```

The server exposes public market and account reads by default, including history,
batch reads, `pascal_order_list`, `pascal_order_status`, and `pascal_doctor`. Names use the form
`pascal_market_search`. Tool input schemas come from the same catalog as
`pascal schema`, and calls use the same operations as the CLI. Tool descriptions are
each command's full `--help` text, which explains Yes and No prices, order status,
and similar details agents get wrong. Successful and failed CLI envelopes are
returned as structured content, with a text fallback.
API and validation failures set `isError`; unknown tool names are protocol errors.

The server's instructions name the trading owner, any order limit, and the
recovery rule for unknown outcomes. It also serves read-only resources:
`pascal://context` (the `pascal agent context` guide), `pascal://skills/pascal` and
`pascal://skills/pascal-setup` (the installable skills), and `pascal://schema` (the
full catalog, including the output schemas that tool definitions omit to keep
discovery small).

A successful result over 100 KB of JSON, about 25,000 tokens, fails with
`RESULT_TOO_LARGE` instead of flooding the agent's context. Its `hint` names the
optional inputs that narrow it, such as `limit`, `symbol`, or `timeframe`.

The server uses stdin/stdout exclusively for MCP messages, regardless of `-o`.
`--timeout` applies to each API request. Public reads need no credentials.
Closing stdin stops the server. MCP does not modify configuration files.

To authorize trading tools, explicitly start the server with:

```sh
pascal mcp --enable-trading --max-order-usd 50 --config /path/to/config.json
```

This adds `pascal_order_buy`, `pascal_order_sell`, `pascal_order_place`,
`pascal_order_batch`, `pascal_order_cancel`, and
`pascal_order_cancel_all`. Enabling them grants the connected MCP client permission
to submit these order operations with the configured trading key. The
server reports the configured public owner, and any `--max-order-usd` limit, in its
instructions. The limit applies to every order tool call, including batch items, and
tool calls cannot change it. Omitted owners
default to that account; an explicit order owner must match it. Trading tools are
marked as mutating and require no terminal confirmation. Order tools accept
`"dry_run": true`, the MCP equivalent of `--dry-run`: it returns the same preview,
applies the order limit, signs and sends nothing, and needs no acknowledgement.
Every other order call must include `"acknowledged": true`, the MCP
equivalent of CLI `--yes`. Missing, false, or non-boolean acknowledgements fail
before signing or sending. Key material and configuration operations are not
exposed as tools.

The trading opt-in is restricted to the order tools above. It does not grant
access to other authenticated or mutating commands added to the catalog. Local
configuration and `auth check` remain CLI operations.

Every tool call writes one JSON line to the server's stderr, which MCP clients
usually keep in a log, so the operator can review what an agent attempted,
including rejected orders and dry runs:

```json
{"mcp_audit":{"time_ms":1796140621102,"tool":"pascal_order_buy","arguments":{"symbol":"EXAMPLE.ALICE","outcome":"no","price":"0.30","size":"10","dry_run":true},"outcome":"ok","duration_ms":3}}
```

`outcome` is `ok` or the error code. Tool arguments never contain secrets.
The server does not yet ask the human to confirm orders through MCP elicitation;
the operator's `--enable-trading`, `--max-order-usd`, `acknowledged`, and the
client's own tool approval prompts are the safeguards.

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
in `src/cli.rs`; validated inputs live in `src/params.rs` and `src/params/`. Handlers in
`src/commands/` return typed `Success<T>` results without printing or constructing
human views. `src/response.rs` owns the versioned envelopes and metadata.

`src/models.rs` and `src/models/` define documented responses and derive their schemas;
`src/api.rs` handles transport and response decoding. `Raw<T>` pairs preserved API
JSON with its typed model. Human rendering and final JSON serialization live in
`src/output.rs` and `src/output/`.

Register each command's parameter type, result alias, and network requirement in
`src/commands/schema.rs`. Contract tests check catalog coverage against the command
tree, validate actual results against their schemas, and exercise CLI/JSON input
validation. API and MCP tests use public documentation examples and local mocks;
they do not require production connectivity. Signing tests match the public
permit bytes and signatures. Write tests verify signatures, batch responses,
rejections, uncertain outcomes, and single-attempt behavior. Stdio tests exercise
both public-only and explicitly enabled trading servers through the binary.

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
