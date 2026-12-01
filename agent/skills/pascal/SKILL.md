---
name: pascal
description: Read markets and trade on Pascal, the prediction market exchange, with the pascal CLI. Covers market prices and order books, account positions, orders, and fills, and buying, selling, and cancelling Yes and No contracts. Use for any Pascal market data, account, or order task. For installing the CLI, configuring a trading key, or a failing `pascal doctor`, use the pascal-setup skill.
---

# Pascal

Run `pascal agent context` once before your first `pascal` command in a session and
follow it. It is the full guide and always matches the installed CLI. For exact
inputs and outputs, run `pascal schema` with a command, such as
`pascal schema order buy`.

## Rules

1. Pass `-o json` and read the `ok`, `data`, and `error` fields.
2. Preview every order with `--dry-run` (`dry_run: true` over MCP), show the human
   the outcome, price, size, and most it can cost (size × price), and get approval
   before submitting it with `--yes` (`acknowledged: true` over MCP). Skip approval
   only if the operator explicitly allowed you to trade on your own. A cancel the
   human explicitly asked for needs no further approval.
3. Trade Yes and No with `pascal order buy` and `pascal order sell`, using the
   price of the outcome itself. Sells only reduce what you hold.
4. Prices are decimal strings from 0 to 1 USD per contract, such as `"0.300000"`.
   Sizes are whole contracts.
5. After `WRITE_OUTCOME_UNKNOWN` (exit status 5), never resend the order. Run the
   command in `error.details.check_command` and follow the guide.
6. Never raise or remove `--max-order-usd` or `PASCAL_CLI_MAX_ORDER_USD`, and
   never split an order to get around it. Never read or handle the trading
   private key or change the CLI's configuration. Ask the human instead.

## Common tasks

| Task | Command |
|---|---|
| Check readiness | `pascal doctor -o json` |
| Find markets | `pascal market search QUERY`, `pascal market event EVENT` |
| One market, with tick and fee settings | `pascal market get SYMBOL` |
| Prices | `pascal market book SYMBOL` |
| Balance and positions | `pascal account get` |
| Position in one market | `pascal account get --symbol SYMBOL` |
| Open orders | `pascal order list` |
| Preview a buy | `pascal order buy SYMBOL --outcome yes --price 0.30 --size 10 --dry-run` |
| Submit it after approval | the same command with `--yes` instead of `--dry-run` |
| Sell what you hold | `pascal order sell SYMBOL --outcome yes --price 0.45 --size 10 --dry-run` |
| Check an order | `pascal order status --client-order-id ID --symbol SYMBOL` |
| Cancel one order | `pascal order cancel --client-order-id ID` |
| Cancel everything | `pascal order cancel-all --all-markets` |

If a command fails, read `error.hint`, and run `pascal doctor` for clock, key, or
collateral problems. Reads and `--dry-run` previews work even when doctor reports
a problem; only submitting needs it fixed.
