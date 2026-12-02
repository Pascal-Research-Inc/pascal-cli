# Trading

Order commands sign requests with a trading key and send them to Pascal's
production exchange. A trading key can only place and cancel orders.

## Credentials

Create a key in the Pascal web app under **Trading Keys > Create Key**, then:

```sh
pascal auth configure --owner YOUR_ACCOUNT_PUBLIC_KEY   # hidden prompt for the private key
pascal auth configure --owner YOUR_ACCOUNT_PUBLIC_KEY < key.txt   # or from stdin
pascal auth status    # owner, signer, and where they came from; offline
pascal doctor         # is the key registered and unexpired, and is everything else ready?
```

- The private key may be base58, 64-character hex, or a Solana JSON byte array. It
  is never accepted as an argument, and the owner's own wallet key is refused.
- The owner and key are stored in one file readable only by you (mode 600):
  `$XDG_CONFIG_HOME/pascal/config.json`, or `~/.config/pascal/config.json`.
  `--config PATH` or `PASCAL_CLI_CONFIG` selects another file, such as one per bot.
- `PASCAL_OWNER_PUBLIC_KEY` and `PASCAL_TRADING_PRIVATE_KEY`, set together, replace
  the default file, but not a file chosen with `--config`. On shared machines,
  prefer the file: other processes may be able to read the environment.

## Readiness

`pascal doctor` checks everything an order depends on and gives a fix for each
problem. It exits 1 when a check fails; warnings do not block trading.

| Check | Fails or warns when |
|---|---|
| `api_clock` | The API is unreachable, or this clock is more than 2 seconds off (fail) |
| `region` | `close_only` (warn: only reduce-only orders and cancels allowed); `withdraw_only` or `blocked` (fail) |
| `credentials` | No usable configuration or environment variables (fail) |
| `trading_key` | Not registered or expired (fail), or expiring within 7 days (warn) |
| `collateral` | No free collateral (warn) |
| `open_orders` | Never; it counts open orders and markets |
| `order_limit` | `PASCAL_CLI_MAX_ORDER_USD` is invalid (fail); otherwise it reports the limit |

The clock matters because signed requests expire after 5 seconds.

## Placing orders

`order buy` and `order sell` trade Yes or No at that outcome's price, like the
Pascal app. Each market has one contract: holding Yes is a long position, and
holding No is a short one. The CLI sends the matching exchange order:

| Command | Sent to the exchange as |
|---|---|
| `buy --outcome yes --price P` | `BID` at P |
| `sell --outcome yes --price P` | `ASK` at P, reduce-only |
| `buy --outcome no --price P` | `ASK` at 1 - P |
| `sell --outcome no --price P` | `BID` at 1 - P, reduce-only |

Sells only reduce what you hold. Buying the other outcome nets against your
position: holding 10 Yes and buying 15 No leaves 5 No. Yes is always the market's
long outcome, even when the app names outcomes, for example after teams.

`order place` quotes bids and asks on the contract directly:

```sh
pascal order place SYMBOL --side bid --price 0.55 --size 10 --post-only
pascal order place SYMBOL --side bid --price 0.56 --size 10 --replace-client-order-id OLD_ID
```

All placements accept `--tif gtc|gtt|ioc` (GTT needs `--expires-ts-ms`),
`--post-only`, and `--client-order-id`. `order place` adds `--reduce-only` and
atomic replacement with `--replace-client-order-id`, optionally with
`--allow-missing-replace` or `--replace-with-open-size`.

- **Prices** are decimal strings from 0 to 1 with up to six decimals, on the
  market's tick: see `tick_size_min` and `tick_sig_figs` in `pascal market get`.
- **Client order IDs** default to the current time in microseconds. An ID must be
  unique among your open orders. It appears in the prompt, the result, and any error.
- **Confirmation:** a terminal shows the order, and the bid or ask a buy or sell
  becomes, then asks. Scripts pass `--yes`.
- **Previews:** `--dry-run` validates the order and returns it with its assigned
  client order ID, without loading the key, signing, or sending anything. To submit
  exactly that preview, pass the same `--client-order-id`.

## Checking and cancelling

```sh
pascal order list --symbol SYMBOL
pascal order status --client-order-id ID --symbol SYMBOL
pascal order cancel --client-order-id ID          # or --order-id
pascal order cancel-all SYMBOL                    # one market
pascal order cancel-all --all-markets             # every market
```

`order status` reads open orders and the newest 500 fills, because Pascal has no
endpoint for one order. It reports `open`, `closed` (no longer open, with its
fills), or `not_found`, which does not prove the order was rejected. Pass `--symbol`
so other markets do not crowd out its fills.

`cancel-all` cancels orders placed with any of the account's trading keys.
`--all-markets` sends one cancel per market with open orders, 10 markets per
request, and reports each market separately. A market that gets its first order
after the snapshot is missed, so check with `order list` afterwards.

## Batches

`order batch` sends up to 50 orders, or up to 50 cancels, in one request. The file
holds a JSON array, each item shaped like its command's input (see
`pascal schema order buy`):

```json
[
  {"buy": {"symbol": "SYMBOL", "outcome": "yes", "price": "0.30", "size": "10"}},
  {"buy": {"symbol": "SYMBOL", "outcome": "yes", "price": "0.29", "size": "10"}},
  {"place": {"symbol": "SYMBOL", "side": "ASK", "price": "0.35", "size": "10", "post_only": true}}
]
```

```sh
pascal order batch --file ladder.json --dry-run
pascal order batch --file ladder.json
```

A batch holds only placements or only cancels. Every item is checked before
anything is signed, and one invalid item stops the whole batch. Each item then
succeeds or fails on its own: the response is `ok: true` with each item's own
result, and `meta.failed` counts failures. The exit status is 1 if any item failed,
or 5 if any outcome is unknown. Resend only the failed items, never the whole batch.
`--file -` reads stdin and needs `--yes`.

## Order size limit

`--max-order-usd X`, or `PASCAL_CLI_MAX_ORDER_USD`, rejects any order that could lock
more than X USD of collateral, with `MAX_ORDER_USD_EXCEEDED`. A bid locks size ×
price and an ask size × (1 - price), so a buy locks size × the price of the outcome
bought. Reduce-only orders, which include every sell, and cancels are never
limited.

The CLI enforces this limit; anyone holding the key could bypass it. The exchange's
own limit is collateral, since positions are fully collateralized, so fund a
trading account with only what it may lose.

## When the outcome is unknown

Writes are never retried. If a request times out or its answer is lost, the order
may still have reached the exchange. The command fails with
`WRITE_OUTCOME_UNKNOWN` and exit status 5, and `error.details.check_command` holds
the command that checks it, such as:

```sh
pascal order status --client-order-id 1764547200000000 --symbol SYMBOL --owner OWNER
```

- After a buy, sell, or place, `open` or `closed` means it arrived.
- After a cancel, `open` means the cancel did not apply.
- `not_found` can lag by a second. The exchange accepts a request only within
  `recv_window_ms` (5,000 ms) of `error.details.client_ts_ms`. Once `order status`
  reports `not_found` from a snapshot whose `meta.state_time_ms` is more than a
  second past that window, the order never arrived and placing it again cannot
  duplicate it.

## Testing against production

Before relying on a new setup, place one small post-only order far from the market,
then check and cancel it:

```sh
pascal order buy SYMBOL --outcome yes --price 0.01 --size 1 --post-only --dry-run
pascal order buy SYMBOL --outcome yes --price 0.01 --size 1 --post-only --client-order-id ID
pascal order status --client-order-id ID --symbol SYMBOL     # open
pascal order cancel --client-order-id ID
pascal order status --client-order-id ID --symbol SYMBOL     # closed or not_found
```

Use the client order ID from the preview for the real order, and cancel only that
order. A post-only order never takes liquidity, but it can still fill while it rests.
