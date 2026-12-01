# Pascal CLI

Trade on [Pascal](https://pascal.trade), the prediction market exchange, from your
terminal or your AI agent. `pascal` reads markets and accounts, and places and
cancels orders with a trading key. It prints JSON for scripts, includes an MCP
server, and installs skills for Claude Code and Codex.

## Install

On macOS or Linux, x86_64 or ARM64:

```sh
curl -fsSL https://github.com/Pascal-Research-Inc/pascal-cli/releases/latest/download/install.sh | sh
export PATH="$HOME/.local/bin:$PATH"
```

The installer verifies the release's SHA-256 checksum. Set `PASCAL_INSTALL_DIR` to
install elsewhere, or pin a release with `| sh -s -- v0.3.0`. To build from source
with Rust 1.97 or later instead:

```sh
cargo install --locked --git https://github.com/Pascal-Research-Inc/pascal-cli.git
```

Market data needs no setup. Try `pascal market list`.

## Set up trading

1. In the Pascal web app, create a trading key under **Trading Keys > Create Key**.
   It shows your account's public key and the new key's private key.
2. Give them to the CLI. The private key is read from a hidden prompt, never from
   the command line:

   ```sh
   pascal auth configure --owner YOUR_ACCOUNT_PUBLIC_KEY
   ```

   Or set `PASCAL_OWNER_PUBLIC_KEY` and `PASCAL_TRADING_PRIVATE_KEY` instead.
3. Check everything an order depends on, with a fix for each problem:

   ```sh
   pascal doctor
   ```

A trading key can only place and cancel orders; deposits and withdrawals stay in
the web app. To cap each order, set `PASCAL_CLI_MAX_ORDER_USD`, such as `50`.

## Examples

```sh
pascal market search "person of the year"       # find markets
pascal market event TIME_POTY_2026               # every outcome in one event
pascal market book SYMBOL                        # order book with Yes and No prices
pascal account get                               # collateral, positions, open orders

pascal order buy SYMBOL --outcome no --price 0.30 --size 10 --dry-run   # preview
pascal order buy SYMBOL --outcome no --price 0.30 --size 10             # confirm and send
pascal order status --client-order-id ID --symbol SYMBOL                # check it
pascal order cancel-all --all-markets                                   # cancel everything

pascal watch book SYMBOL                         # stream the book live
```

Prices are USD per contract, from 0 to 1, for the outcome you trade. Buying No at
0.30 costs 0.30 per contract and pays 1 if the market resolves No. In a terminal,
every order asks for confirmation; scripts pass `--yes`.

## For AI agents

Install the skills so Claude Code or Codex finds and uses the CLI on its own:

```sh
pascal agent install --target claude   # or codex; add --scope project for one repository
```

Or connect any MCP client. Read-only:

```json
{"mcpServers":{"pascal":{"command":"pascal","args":["mcp"]}}}
```

Trading tools need your opt-in, ideally with a per-order limit the agent cannot
change:

```json
{"mcpServers":{"pascal":{"command":"pascal","args":["mcp","--enable-trading","--max-order-usd","50"]}}}
```

`pascal agent context` prints the guide agents follow: units, Yes and No orders, the
safe trading loop, and recovery. More in [docs/agents.md](docs/agents.md).

## Safety

- `--dry-run` previews any order without signing or sending it.
- Orders need confirmation: the terminal prompt, `--yes` in scripts, or
  `"acknowledged": true` over MCP.
- `--max-order-usd` caps the collateral one order can lock. Sells and cancels are
  never blocked. The CLI enforces it, not the exchange; the exchange's limit is
  your collateral, so fund the account with only what it may risk.
- Writes are never retried. When an order's outcome is unknown, the command exits
  5 and names the `pascal order status` command that checks it.

## Scripting

When piped, or with `-o json`, every command prints one JSON response:

```json
{"ok":true,"data":{},"meta":{"schema_version":2}}
{"ok":false,"error":{"category":"not_found","code":"SYMBOL_NOT_FOUND","message":"Market not found: EXAMPLE.ALICE","retryable":false}}
```

| Exit | Meaning |
|---|---|
| 0 | Success |
| 1 | Failure, or some items of a batch, cancel-all, or doctor check failed |
| 2 | Invalid arguments |
| 5 | A write may have applied; check it before anything else |

`pascal schema` describes every command's inputs and JSON outputs, offline.

## More

- [Commands](docs/commands.md): markets, accounts, history, streaming, and output
- [Trading](docs/trading.md): credentials, orders, batches, limits, and recovery
- [AI agents](docs/agents.md): skills, MCP tools and resources, and the agent guide
- [Development](docs/development.md): building, testing, and releasing
