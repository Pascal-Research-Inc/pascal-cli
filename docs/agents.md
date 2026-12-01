# AI agents

`pascal` is built to be driven by agents. There are three ways in: skills for
coding agents that run commands, an MCP server for any MCP client, and an agent
guide that both point to.

## The agent guide

```sh
pascal agent context
```

It prints the rules agents follow: calling the CLI, units, Yes and No orders, the
safe trading loop (doctor, find the market, preview, confirm with the human,
submit, check), recovery, and streaming. It is built into the binary, so it always
matches the installed version. MCP serves it as the `pascal://context` resource.

## Skills for Claude Code and Codex

```sh
pascal agent install --target claude                 # ~/.claude/skills
pascal agent install --target codex                  # ~/.agents/skills
pascal agent install --target codex --scope project  # .agents/skills in this folder
```

This installs two skills, which the agent loads on its own when a request matches:

- `pascal`: reading markets and accounts, and trading.
- `pascal-setup`: installing, configuring a trading key, and checking readiness.

Run it again after upgrading the CLI. It updates copies it installed, keeps files
you have edited unless you pass `--force`, and reports what it did for each skill.

## MCP

```json
{"mcpServers":{"pascal":{"command":"pascal","args":["mcp"]}}}
```

By default the server offers read-only tools named like `pascal_market_get`: market
and account reads, history, `pascal_order_list`, `pascal_order_status`, and
`pascal_doctor`. Inputs and results are the same as the CLI's JSON.

### Trading

Order tools appear only when you start the server with `--enable-trading`. They
use the configured trading key:

```sh
pascal mcp --enable-trading --max-order-usd 50
```

This adds `pascal_order_buy`, `pascal_order_sell`, `pascal_order_place`,
`pascal_order_batch`, `pascal_order_cancel`, and `pascal_order_cancel_all`.

- `"dry_run": true` previews an order, the same as `--dry-run`, and needs nothing
  else.
- Submitting needs `"acknowledged": true`, the MCP equivalent of `--yes`.
- `--max-order-usd` applies to every order call and batch item, and tool calls
  cannot change it.
- Orders use the configured account; an explicit `owner` must match it.

The server does not ask the human to confirm each order itself. The safeguards are
your opt-in, the order limit, `acknowledged`, and your MCP client's own approval
prompts for tool calls.

### What the server provides

- **Instructions** naming the trading account, any order limit, and the recovery
  rule for unknown outcomes.
- **Tool descriptions** from each command's full `--help`, which explains details
  agents tend to get wrong, such as No prices.
- **Resources:** `pascal://context` (the guide), `pascal://skills/pascal` and
  `pascal://skills/pascal-setup`, and `pascal://schema` (every input and output
  schema; tool definitions leave output schemas out to stay small).
- **A size cap:** a result over 100 KB, about 25,000 tokens, fails with
  `RESULT_TOO_LARGE`, and its `hint` names the inputs that narrow it, such as
  `limit` or `symbol`.
- **An audit log:** every tool call writes one JSON line to the server's stderr,
  which MCP clients usually keep in a log:

  ```json
  {"mcp_audit":{"time_ms":1796140621102,"tool":"pascal_order_buy","arguments":{"symbol":"SYMBOL","outcome":"no","price":"0.30","size":"10","dry_run":true},"outcome":"ok","duration_ms":3}}
  ```

  `outcome` is `ok` or the error code. Tool arguments never contain secrets.

Failures return the CLI's error envelope as structured content with `isError` set.
The server uses stdin and stdout only for MCP messages, and closing stdin stops it.
