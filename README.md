# Pascal CLI

Trade on [Pascal](https://pascal.trade) directly from your terminal, or let your agent do it.

## Install

Install the latest release on macOS/Linux:

```sh
curl -fsSL https://github.com/Pascal-Research-Inc/pascal-cli/releases/latest/download/install.sh | sh
```

To have a coding agent install and set it up, paste this into Claude Code or Codex:

```text
Set up the Pascal CLI from https://github.com/Pascal-Research-Inc/pascal-cli.
Follow its README to install it, then run `pascal agent context` and follow
that guide, starting with `pascal doctor`. Don't ask for my trading private
key: tell me the command to run in my own terminal.
```

Verify installation with:

```sh
pascal version
```

## Set up trading

Trading uses a session key. It can place and cancel orders but cannot deposit or
withdraw, and you can revoke it at any time with your wallet.

1. In the Pascal web app, go to **Profile (upper right) > Session Keys > Create Key**.
   It shows your account's public key and the new private key.
2. Save them. The private key is read from a hidden prompt, never from the command
   line, and stored in `~/.config/pascal/config.json`, readable only by you:

   ```sh
   pascal auth configure --owner YOUR_ACCOUNT_PUBLIC_KEY
   ```

   Or set `PASCAL_OWNER_PUBLIC_KEY` and `PASCAL_TRADING_PRIVATE_KEY` instead.
3. Check that everything is ready:

   ```sh
   pascal doctor
   ```

   It checks the API, your clock, region restrictions, the key, collateral, and the
   order limit, and says how to fix anything that fails.

## Quick start

```sh
# Find a market and read its prices; no setup needed
pascal market list                # the most active markets
pascal market search "bitcoin"    # or search by name
pascal market book SYMBOL         # order book for a symbol from the list

# Check you're ready to trade, then see your balance and positions
pascal doctor
pascal account get

# Preview an order, then send it; the terminal asks you to confirm
pascal order buy SYMBOL --outcome yes --price 0.25 --size 10 --dry-run
pascal order buy SYMBOL --outcome yes --price 0.25 --size 10

# See your open orders, then cancel them all
pascal order list
pascal order cancel-all --all-markets
```

Add `--help` to any command for its options, or to `pascal` itself for the full
list, including account history and live streams.

## Trading from the CLI

- Every order is a limit order. To place a market order, price it at the best ask
  for your outcome in `pascal market book`, and add `--tif ioc` so nothing is left
  resting.
- `buy` and `sell` allow you to trade the underlying outcome directly, as you would
  in the app. For example, buying a No contract at 30c can be expressed as
  `buy --outcome no --price 0.30 --size 1`. A `sell` order can only ever reduce a
  position on the specified outcome.
- `place` trades the market's underlying contract at the Yes price. The same No order
  is `place --side ask --price 0.70 --size 1`. Unlike `sell`, an ask can open a No
  position unless you add `--reduce-only`.
- `batch` sends up to 50 orders, or up to 50 cancels, in one request from a JSON
  file. Each item is written like its command, such as
  `{"buy": {"symbol": "SYMBOL", "outcome": "yes", "price": "0.30", "size": "10"}}`.
  `pascal schema order batch` shows the full format.
- `cancel-all` supports both a specified `SYMBOL` for market-specific cancels
  and an `--all-markets` flag that cancels open orders everywhere. This includes
  orders placed with the account's other trading keys; all open orders will be
  cancelled.

## Guardrails

- `--dry-run` previews any order without signing or sending it. Use this to check
  order execution before actually placing anything.
- In a terminal, every order asks for confirmation. Scripts pass `--yes`.
- `--max-order-usd X`, or `PASCAL_CLI_MAX_ORDER_USD`, rejects any order that could
  lock more than X USD. Sells and cancels are never blocked. The CLI enforces it,
  not the exchange, so fund the account with only what you are willing to risk.
- Requests are never retried. If an order's outcome is unknown, for example after
  a timeout, the command fails with `WRITE_OUTCOME_UNKNOWN`, exits 5, and gives the
  `pascal order status` command that checks it. Check before sending it again.

## AI agents

The CLI is built intentionally for use with agents like Claude Code and Codex. They
can run it directly, using its built-in guide:

```sh
pascal agent context
```

Or they can trade through MCP:

1. Set up trading as above, and check that `pascal doctor` passes.
2. Register the server. `--enable-trading` adds the order tools; without it, the
   tools are read-only. `--max-order-usd` sets a per-order limit the agent cannot
   change.

   ```sh
   claude mcp add --scope user pascal -- pascal mcp --enable-trading --max-order-usd 50
   codex mcp add pascal -- pascal mcp --enable-trading --max-order-usd 50
   ```

3. Start a new session and ask the agent to trade. It runs `pascal mcp` on your
   machine with your configured key. Order tools preview with `"dry_run": true` and
   submit only with `"acknowledged": true`.

Other MCP clients take `{"mcpServers":{"pascal":{"command":"pascal","args":["mcp"]}}}`,
with the same flags in `args`.
