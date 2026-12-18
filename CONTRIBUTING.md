# Contributing to Pascal CLI

Use [GitHub Issues](https://github.com/Pascal-Research-Inc/pascal-cli/issues)
for bugs and feature requests. Include your OS, `pascal version`, and a minimal
example with sensitive values removed. Report [security issues](SECURITY.md)
privately.

## Pull requests

Only repository collaborators can open pull requests. Start a branch from
`main`, sign your commits, and describe how you tested the change.

With [rustup](https://rustup.rs/), [just](https://just.systems/), and Python 3
installed, run `just ci` for the same checks as CI. Use the mock exchange and
synthetic credentials in `tests/` for trading changes. The CLI connects to the
live exchange by default.
