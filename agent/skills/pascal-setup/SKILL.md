---
name: pascal-setup
description: Set up the pascal CLI to trade on Pascal, the prediction market exchange. Covers installing the CLI, configuring a trading key, checking readiness with `pascal doctor`, funding the account, and connecting an MCP client. Use when the human wants to start using Pascal or `pascal doctor` reports a problem. For reading markets or placing orders, use the pascal skill.
---

# Pascal setup

Work through these steps in order and stop at the first one that needs the human.

1. **Install.** If `pascal version -o json` fails, install the latest release on
   macOS or Linux:

   ```sh
   curl -fsSL https://github.com/Pascal-Research-Inc/pascal-cli/releases/latest/download/install.sh | sh
   ```

   It installs to `~/.local/bin`, which must be on the PATH.

2. **Check readiness.** Run `pascal doctor -o json`. If `data.ready` is true and
   every check is `ok`, setup is done. Otherwise each check that is not `ok` has a
   `remedy`; the steps below cover the common ones.

3. **Trading key.** The human creates it in the Pascal web app under
   **Trading Keys > Create Key**, which shows the account's public key and the new
   key's private key. Never ask for the private key or handle it yourself. The
   human configures it in their own terminal, where it is read from a hidden
   prompt:

   ```sh
   pascal auth configure --owner OWNER
   ```

   Alternatively the human sets `PASCAL_OWNER_PUBLIC_KEY` and
   `PASCAL_TRADING_PRIVATE_KEY` in the environment. Then run
   `pascal doctor -o json` again: the `trading_key` check confirms the key is
   registered and warns when it expires within 7 days. Keys are renewed in the
   web app.

4. **Clock.** A failed `api_clock` check means this machine's clock is off.
   Signed orders expire after 5 seconds, so the human must enable automatic time
   sync.

5. **Funds.** Without free collateral, orders that open positions are rejected.
   The human deposits USDC in the Pascal web app; you cannot deposit. Suggest
   funding the account with only what it may lose, since positions are fully
   collateralized and losses cannot exceed it.

6. **Guardrail.** Suggest the human set a per-order limit, such as
   `export PASCAL_CLI_MAX_ORDER_USD=50`. Never change it yourself.

7. **MCP, if the human wants it.** `pascal mcp` serves read-only tools; trading
   tools require the human to start it with `--enable-trading`, ideally with
   `--max-order-usd`. For a host that takes an `mcpServers` configuration:

   ```json
   {"mcpServers":{"pascal":{"command":"pascal","args":["mcp"]}}}
   ```

8. Run `pascal doctor -o json` again, then use the pascal skill to trade.
