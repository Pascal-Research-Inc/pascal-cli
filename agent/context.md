# Pascal CLI: guide for AI agents

Pascal is a prediction-market exchange. `pascal` reads public market and account
data, and places and cancels orders with a trading key. Read this guide before
using it. `pascal schema <command>` gives the exact inputs and outputs of any
command; the public API docs are at https://docs.pascal.trade/llms.txt.

## Calling the CLI

- Pass `-o json`. Every command prints one JSON response on stdout, including
  failures, and `watch` prints one per event. Help, `--version`, and this guide
  are plain text.
- Success: `{"ok": true, "data": ..., "meta": {...}}`. `meta.seq` and
  `meta.state_time_ms` say how fresh the data is.
- Failure: `{"ok": false, "error": {"category", "code", "message", "retryable"}}`,
  sometimes with `details` (public request data) and `hint` (the fix).
- Exit status: 0 success, 1 failure, 2 invalid arguments, 5 a write may have
  applied. `order batch`, `order cancel-all --all-markets`, and `doctor` return
  `ok: true` but exit 1 when an item or check failed.
- `retryable: true` means repeating the same read later may succeed. Writes are
  never retryable.
- Account commands default to the configured account; pass `--owner` to read
  another public account.

## Units and mechanics

- Each market (`EVENT.MARKET`, such as `NYCMAYOR_25NOV04.MAMDANI`) has one
  contract. It settles at a price from 0 to 1 USD, usually 1 if the market's
  outcome happens and 0 if not.
- Holding Yes is a long position, paid the settlement price; holding No is a short
  position, paid 1 minus it. Account positions show a signed `size`: positive for
  Yes, negative for No.
- Prices are USD per contract, exact decimal strings from 0 to 1 with up to six
  decimal places, such as `"0.300000"`. Sizes are whole contracts. Never use
  floating point for either.
- Trade Yes and No with `order buy` and `order sell`. They take the price of the
  outcome you trade and send the matching exchange order:

  | Command | Sent to the exchange as |
  |---|---|
  | `buy --outcome yes --price P` | `BID` at P |
  | `sell --outcome yes --price P` | `ASK` at P, reduce-only |
  | `buy --outcome no --price P` | `ASK` at 1 - P |
  | `sell --outcome no --price P` | `BID` at 1 - P, reduce-only |

- Sells only reduce what you hold and never open the opposite side. Buying the
  opposite outcome nets against your position: holding 10 Yes and buying 15 No
  leaves 5 No.
- Positions are fully collateralized, with no leverage. A buy locks size × the
  price of the outcome bought; in exchange terms a bid locks size × price and an
  ask locks size × (1 - price). You cannot lose more than the collateral locked.
- Tick sizes depend on the price. With `p' = min(price, 1 - price)`, the tick is
  `max(tick_size_min, 10^(floor(log10(p')) - tick_sig_figs + 1))`, using the
  market's `tick_size_min` and `tick_sig_figs` from `pascal market get`. With two
  significant figures, 0.55 is valid but 0.555 is not. Off-tick prices are rejected
  with `INVALID_PRICE`.
- A fill that takes liquidity pays `size × price × (1 - price) × taker_fee_rate`.
  The resting side earns `maker_rebate_share` of that fee.
- An account may hold at most 50 resting orders per market
  (`RESTING_ORDER_LIMIT_EXCEEDED`). Client order IDs must be unique among the
  account's open orders; the CLI assigns one when you omit `--client-order-id`.

## The safe trading loop

1. `pascal doctor -o json`. Submit orders only when `data.ready` is true; each
   failed check has a `remedy`. Reads and `--dry-run` previews work either way, so
   you can still find markets and show the human a preview. The human configures
   the trading key with `pascal auth configure` in their own terminal. Never ask
   for, read, or handle the private key, and never change the CLI's configuration.
2. Find the market: `pascal market event EVENT` lists every market in an event,
   `pascal market search QUERY` searches live markets (add `--status all` to
   include resolved ones), and `pascal market get SYMBOL` returns one market. A
   market with a `resolution` no longer trades.
3. Read prices: `pascal market book SYMBOL`.
4. Preview: `pascal order buy SYMBOL --outcome yes --price 0.30 --size 10 --dry-run`.
   Nothing is signed or sent. Check `data.exchange_order`.
5. Show the human the outcome, price, size, and the most it can cost (size × the
   outcome price), and get approval, unless the operator explicitly allowed you
   to trade on your own. A cancel the human explicitly asked for needs no further
   approval, since cancels only reduce exposure.
6. Submit the same command with `--yes` instead of `--dry-run`. Keep the
   `client_order_id` from the result.
7. Check it: `pascal order status --client-order-id ID --symbol SYMBOL`.
8. Cancel with `pascal order cancel --client-order-id ID`, one market with
   `pascal order cancel-all SYMBOL`, or everything with
   `pascal order cancel-all --all-markets`.

Other tools:

- `pascal order list` shows open orders; `pascal account get` shows collateral,
  positions, and orders; `pascal account fills` shows executions. Account value
  is `data.collateral_usd` plus each position at the mark: size × `mark_price`
  for Yes (positive size), |size| × (1 - `mark_price`) for No. Open orders hold
  no collateral. Add
  `--symbol SYMBOL` for one market, which keeps the output small on accounts with
  many positions.
- `pascal order place SYMBOL --side bid --price P --size N` quotes bids and asks
  directly, and `--replace-client-order-id` replaces an order atomically.
- `pascal order batch --file FILE` sends up to 50 orders, or 50 cancels, in one
  request.
- `--max-order-usd X` or `PASCAL_CLI_MAX_ORDER_USD` rejects any order that could
  lock more than X USD (`MAX_ORDER_USD_EXCEEDED`); `pascal doctor` shows the limit
  in effect. Never raise or remove a limit the operator set, and never split an
  order to get around it; ask the human instead.

## When something goes wrong

- Read `error.hint` first, and run `pascal doctor` for clock, key, and collateral
  problems.
- `WRITE_OUTCOME_UNKNOWN` (exit 5) means the order may have reached the exchange.
  Never resend it as is. Run the command in `error.details.check_command`:
  - `open` or `closed` means it arrived.
  - `not_found` does not prove a rejection. Snapshots can lag by a second, so
    check again. A write is only accepted within `recv_window_ms` of
    `client_ts_ms` (both in `error.details`). Once `order status` reports
    `not_found` from a snapshot whose `meta.state_time_ms` is more than a second
    past that window, the order never rested or filled and never will, so placing
    it again cannot duplicate it.
- A batch or `cancel-all --all-markets` reports each item on its own, and
  `meta.failed` counts failures. Resend only the failed items, never the whole
  batch. Items with `WRITE_OUTCOME_UNKNOWN` carry their own `check_command`.
- `INSUFFICIENT_COLLATERAL` means free collateral is too low; check
  `pascal account get` and reduce the size.

## Streaming

`pascal watch book SYMBOL`, `pascal watch trades SYMBOL`, and the other `watch`
commands print one JSON line per event until `--count` or `--duration` is
reached. `data.event` is `connected`, `message`, or `reconnecting`. A message's
`data.message.type` is `snapshot`, which replaces your state, or `update`, which
changes it. After `reconnecting`, updates may have been missed: discard your state
and wait for the next snapshot.

## MCP

`pascal mcp` serves the same operations as tools named like `pascal_market_get`,
with the same inputs and JSON results. Order tools exist only when the operator
starts the server with `--enable-trading`. Preview an order with
`"dry_run": true`, which sends nothing; submitting it needs `"acknowledged": true`.
The operator may also set `--max-order-usd`. Call `pascal_doctor` first. For an unknown outcome, call `pascal_order_status`, or
`pascal_order_list` after a cancel-all, with the arguments in
`error.details.check_command`.
