# norsty_cli

The `norsty` binary: test strategies on history, trade one on a paper account, run the agents, and serve the desktop app and Claude Code over JSON-RPC and MCP.

```sh
norsty data demo /tmp/norsty-demo
NORSTY_DATA=/tmp/norsty-demo norsty strategy test momentum --group 50
```

A part of [Norsty](https://norsty.org), a desktop terminal for quant development in Rust. An early version: the
API changes without notice. How it works inside is in the [docs](https://norsty.org/docs/crates/).

MIT OR Apache-2.0.
