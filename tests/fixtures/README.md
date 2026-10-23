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

`markets.json` adapts the market example into two differently ranked markets. Its
symbols, descriptions, prices, volumes, and timestamps are test values. Optional
fields are omitted to exercise missing values, and some integer strings exceed
JavaScript's exact integer range to verify lossless JSON output.

Tests add unknown fields, explicit nulls, and opaque cursors at runtime to check
compatibility. To refresh a response example, copy the JSON block from its public
documentation section. Update the local response types and run `just ci`.
