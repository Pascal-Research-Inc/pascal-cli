# Pascal CLI

Trade on [Pascal](https://pascal.trade), the prediction market exchange, from your
terminal or your AI agent. `pascal` reads markets and accounts, and places and
cancels orders with a trading key. It prints JSON for scripts, includes an MCP
server, and has a built-in guide for AI agents.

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

Or have your AI agent install and set it up. Paste this into Claude Code, Codex, or
another coding agent:

```text
Set up the Pascal CLI from https://github.com/Pascal-Research-Inc/pascal-cli.
Follow its README to install it, then run `pascal agent context` and follow
that guide, starting with `pascal doctor`. Don't ask for my trading private
key: tell me the command to run in my own terminal.
```

Market data needs no setup. Try `pascal market list`.

## Set up trading

Pascal uses separate keys for trading and custody. Trading session keys can place and cancel orders, but they cannot deposit and withdraw, and you can revoke them at any time using your wallet key.

1. In the Pascal web app, create a trading key under **Profile (upper right) > Session Keys > Create Key**. It shows your account's public key and the new key's private key.
2. Give them to the CLI. The private key is read from a no-echo prompt and saved to `~/.config/pascal/config.json` (mode 600), or `$XDG_CONFIG_HOME/pascal/config.json` if that env var is set:

   ```sh
   pascal auth configure --owner YOUR_ACCOUNT_PUBLIC_KEY
   ```

   Or set `PASCAL_OWNER_PUBLIC_KEY` and `PASCAL_TRADING_PRIVATE_KEY` instead.
3. Check API reachability, clock offset, region restrictions, the trading key, free collateral, open orders, and the per-order limit (if set), and print a fix for each problem:

   ```sh
   pascal doctor
   ```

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

Coding agents such as Claude Code and Codex run the CLI directly. Its guide covers
what they need: units, Yes and No orders, the safe trading loop, and recovery.

```sh
pascal agent context
```

An agent uses `pascal` only when it knows the CLI is there. To have it do so in
every session, add a line like this to your CLAUDE.md or AGENTS.md: "For Pascal
markets and trading, use the `pascal` CLI and read `pascal agent context` first."

Or connect any MCP client. With no extra flags, this server exposes reads only
(markets, accounts, history, and order status):

```json
{"mcpServers":{"pascal":{"command":"pascal","args":["mcp"]}}}
```

Add `--enable-trading` to expose order tools as well. Optionally, set
`--max-order-usd` to reject an order that could lock more collateral than that
many USD. The value is fixed when the server starts, so the agent cannot raise
or remove it:

```json
{"mcpServers":{"pascal":{"command":"pascal","args":["mcp","--enable-trading","--max-order-usd","50"]}}}
```

More in [docs/agents.md](docs/agents.md).

## Trading with the Pascal MCP

1. Set up a trading key with `pascal auth configure`, then run `pascal doctor`.
2. Register the local server with trading on. `--max-order-usd` is optional.

   Claude Code:

   ```sh
   claude mcp add --scope user pascal -- pascal mcp --enable-trading --max-order-usd 50
   ```

   Codex:

   ```sh
   codex mcp add pascal -- pascal mcp --enable-trading --max-order-usd 50
   ```

3. Ask Claude or Codex to trade. It starts `pascal mcp` on your machine and places and cancels orders through that server.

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
- [AI agents](docs/agents.md): the agent guide, and MCP tools and resources
- [Development](docs/development.md): building, testing, and releasing
