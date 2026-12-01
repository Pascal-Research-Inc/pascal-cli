# Public API fixtures

`reads.json` contains the complete JSON response examples from the
[public API reference](https://docs.pascal.trade/llms/api.txt), retrieved on
2026-10-23. The keys correspond to these sections:

| Key | Documentation section |
| --- | --- |
| `markets` | [List Markets](https://docs.pascal.trade/llms/api.txt#list-markets) |
| `books` | [Order Books](https://docs.pascal.trade/llms/api.txt#order-books) |
| `trades` | [Trades](https://docs.pascal.trade/llms/api.txt#trades) |
| `candles` | [Trade Candles](https://docs.pascal.trade/llms/api.txt#trade-candles) |
| `account` | [Account State Snapshot](https://docs.pascal.trade/llms/api.txt#account-state-snapshot) |
| `fills` | [Fill History](https://docs.pascal.trade/llms/api.txt#fill-history) |
| `transfers` | [Transfer History](https://docs.pascal.trade/llms/api.txt#transfer-history) |
| `trading_keys` | [Trading Keys](https://docs.pascal.trade/llms/api.txt#trading-keys) |

`markets.json` adapts the market example into two differently ranked markets. Its
symbols, descriptions, prices, volumes, and timestamps are test values. One market
includes the documented `display_attributes.reference` example. Optional fields are
omitted to exercise missing values, and some integer strings exceed
JavaScript's exact integer range to verify lossless JSON output.

Tests add unknown fields, explicit nulls, and opaque cursors at runtime to check
compatibility. To refresh a response example, copy the JSON block from its public
documentation section. Update the local response types and run `just ci`.

`signing.json` contains the public Place Order, Cancel Order, and Mass Cancel
request examples and test vectors from
[Request Signing](https://docs.pascal.trade/llms/request-signing.txt), retrieved on
2026-10-23. The private seeds in those published vectors are test values only.
Tests compare both permit bytes and signatures against them.

`writes.json` contains the first success envelope from each public Place And
Replace Orders, Cancel Orders, and Mass Cancel Orders response example. Tests
submit only one item per request, matching that fixture size. Tests send writes
only to local mock servers.

`websocket.json` contains every server message example from the public Market Data
WebSocket section, retrieved on 2026-10-23. Tests also use the documented REST
account example as a WebSocket snapshot, and the all-trades example for the
filtered-trades channel, whose documented payload is identical. Additional test
messages exercise partial updates, reconnects, heartbeats, and additive fields.
WebSocket protocol tests connect only to local servers.

`history.json` contains the success examples from these public API sections,
retrieved on 2026-10-26:

| Key | Documentation section |
| --- | --- |
| `position_history` | [Closed Position History](https://docs.pascal.trade/llms/api.txt#closed-position-history) |
| `resolutions` | [Position Resolution History](https://docs.pascal.trade/llms/api.txt#position-resolution-history) |
| `pnl` | [PnL History](https://docs.pascal.trade/llms/api.txt#pnl-history) |
| `pnl_movers` | [Market PnL Movers](https://docs.pascal.trade/llms/api.txt#market-pnl-movers) |
| `resolved` | [Resolved Markets](https://docs.pascal.trade/llms/api.txt#resolved-markets) |
| `mark_price_candles` | [Mark Price Candles](https://docs.pascal.trade/llms/api.txt#mark-price-candles) |
| `mark_price_candles_batch` | [Batch Mark Price Candles](https://docs.pascal.trade/llms/api.txt#batch-mark-price-candles) |
| `trades_batch` | [Batch Trades](https://docs.pascal.trade/llms/api.txt#batch-trades) |

Tests add opaque cursors, additive fields, and large integer strings at runtime.
