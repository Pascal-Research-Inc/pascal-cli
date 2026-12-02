# Commands

Every read uses Pascal's public API and needs no credentials. Run any command with
`--help` for its full options, or `pascal schema <command>` for its exact JSON
inputs and outputs.

## Markets

```sh
pascal market list --limit 5              # unresolved markets by 24-hour volume
pascal market list --sort symbol
pascal market search "election" --status live
pascal market event TIME_POTY_2026      # every market in one event
pascal market get TIME_POTY_2026.TUREK
pascal market book TIME_POTY_2026.TUREK
pascal market trades TIME_POTY_2026.TUREK --limit 20
pascal market candles TIME_POTY_2026.TUREK --interval 1h --limit 24
pascal market resolved --lookback 3d
```

- Symbols are `EVENT.MARKET` and case-insensitive. The event code is the part
  before the dot.
- `market list` ranks unresolved markets locally by contracts traded in the last 24
  hours, then applies `--limit` (default 20).
- `market get` and `market event` include resolved markets. `market get` shows the
  tick settings, fee rate, and expected resolution time.
- `market search` takes 1 to 32 characters and searches live markets. Add
  `--status resolved` or `--status all` to include resolved ones, and
  `--order-by volume_24h|volume_all_time` to rank them. When results include a
  resolved market, the table adds a STATUS column showing how it settled.
- `market get` shows one open interest. In MECE events, where exactly one outcome
  wins, a full set of Yes contracts can be backed by collateral instead of shorts,
  so long and short interest differ and both are shown.
- `market book` prints a ladder of Yes prices with each level's No price (1 minus
  it). Buying No takes a bid at its No price.
- Candles take `--interval 1m|5m|15m|1h|4h|12h|1d` and end before `--end-time-ms`
  (default now). Add `--start-time-ms` for a range instead of a count.
- `mark-price-candles` reads mark-price candles. `trades-batch` and
  `mark-price-candles-batch` take `--symbols` with up to 20 markets.

## Accounts

```sh
pascal account get                         # collateral, positions, open orders
pascal account get --symbol SYMBOL         # one market
pascal account fills --symbol SYMBOL
pascal account transfers
pascal account position-history --limit 20 # closed positions; alias closed-positions
pascal account resolutions
pascal account pnl --timeframe week        # day, week, month, or all_time
pascal account pnl-movers --window 7d      # markets that moved PnL most
```

Account commands default to your configured account. Pass `--owner OWNER`, a
base58 public key, to read any other public account. Positions show the outcome
held, Yes or No, at that outcome's prices, and each position's PnL after fees.
`pnl` and `pnl-movers` are after fees too. Closed positions and resolutions show
PnL before fees, as the API reports it, because their records do not include fees.

## Pages and freshness

Trades, fills, transfers, resolutions, and position history return one page. When
there is more, `data.next_cursor` continues it, passed back unchanged:

```sh
pascal market trades SYMBOL --before-cursor 'CURSOR'
```

`--at-or-before-seq SEQ` starts trades, fills, transfers, and resolutions from an
exchange sequence number instead. Keep position history's `--symbols`,
`--order-by`, and `--sort-order` unchanged across pages. The CLI never fetches more
pages or retries a request on its own.

`meta.seq` and `meta.state_time_ms` say how fresh a response is. Account and book
snapshots may be cached for up to a second.

## Streaming

```sh
pascal watch book SYMBOL
pascal watch trades SYMBOL
pascal watch all-trades
pascal watch candles SYMBOL --interval 1m
pascal watch account
pascal watch markets
```

Streams run until Ctrl-C, `--count N` messages, or `--duration SECONDS`. Piped or
with `-o json`, each event is one JSON line: `connected`, `message` (an API
snapshot or update in `data.message`), or `reconnecting`. After a reconnect,
updates may have been missed, so discard local state and wait for the next
snapshot. `--no-reconnect` exits instead.

## Output and errors

A terminal gets readable tables with UTC times. Pipes and `-o json` get one JSON
response with the API's exact data: decimal strings, Unix millisecond times, Yes
prices, signed position sizes, and any fields the API adds later.
`PASCAL_CLI_OUTPUT` sets the default.

```sh
pascal market list -o json | jq '.data[] | {symbol, mark_price}'
```

Successes are `{"ok": true, "data": ..., "meta": ...}`. Failures are
`{"ok": false, "error": {...}}` on stdout with these fields:

| Field | Meaning |
|---|---|
| `category` | A broad group, such as `validation`, `not_found`, or `unknown_outcome` |
| `code` | Pascal's API error code, or a CLI code such as `TIMEOUT` or `INVALID_RESPONSE` |
| `message` | Human-readable detail |
| `retryable` | Whether repeating the same read later may succeed; writes never are |
| `details` | Public request details for a failed write |
| `hint` | The fix, for errors that have one |

Exit codes: 0 success, 1 failure, 2 invalid arguments, 5 a write may have applied.
Help, `--version`, and `pascal agent context` print text. In a terminal, errors go
to stderr.

Requests go to Pascal's production API with a 15-second timeout, which `--timeout`
or `PASCAL_CLI_TIMEOUT` changes. They are never retried.

## Schema

`pascal schema` describes every command offline: its arguments, examples, and JSON
Schemas for its input and output. `pascal schema market list` narrows it to one
command. Validate a result against the shared `success` envelope and its `data`
against the command's `output`. Dry-run results use the shared `preview` schema,
and streams the `stream` envelope.

`meta.schema_version` is the JSON contract version, currently 2. It changes only
when output changes incompatibly, independently of the CLI version.
