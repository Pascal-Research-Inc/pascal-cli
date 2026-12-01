# Development

The Rust toolchain is pinned in `rust-toolchain.toml`. Run the CLI from a checkout:

```sh
cargo run -- market list --limit 5
cargo install --locked --path .
```

Run every check with [just](https://github.com/casey/just):

```sh
just ci
```

That runs `cargo fmt --check`, `sh -n install.sh`, `cargo clippy -- -D warnings`,
`cargo test`, and the installer tests. Tests use public documentation examples and
local mocks; they never need production access or real keys.

## Layout

| Path | Contents |
|---|---|
| `src/cli.rs` | Command syntax |
| `src/params.rs`, `src/params/` | Validated inputs, shared by the CLI and JSON callers |
| `src/commands/` | Handlers that return typed results without printing |
| `src/commands/schema.rs` | The command catalog behind `pascal schema` and MCP |
| `src/models.rs`, `src/models/` | Response models from the public API reference |
| `src/api.rs` | HTTP transport and response decoding |
| `src/signing.rs` | Order signing |
| `src/output.rs`, `src/output/` | Tables and JSON output |
| `src/mcp.rs` | The MCP server |
| `src/watch/` | WebSocket streams |
| `agent/` | The agent guide and skills built into the binary |

## Changes

- **A new command** gets a parameter type, a handler, and an entry in
  `src/commands/schema.rs`. Tests fail if a command is missing from the catalog or
  an input lacks a description.
- **API changes:** update the response models from the
  [public API reference](https://docs.pascal.trade/llms/api.txt), refresh the
  examples in `tests/fixtures/`, and run `just ci`. New API fields need no change;
  they pass through to JSON output.
- **Agent docs:** `agent/context.md` and `agent/skills/` are tested so every
  command, flag, tool, and code they name exists.

## Releases

Push a tag matching the version in `Cargo.toml`:

```sh
git tag v0.3.0
git push origin v0.3.0
```

The [release workflow](../.github/workflows/release.yml) tests, builds macOS and
Linux for x86_64 and ARM64, and publishes the archives, `SHA256SUMS`, and
`install.sh` together. Tags with a prerelease suffix publish prereleases. Run the
workflow manually on a branch to check builds without publishing.
