//! loops: an open loops ledger for coding agents. The `loops` command
//! line and `loops mcp`, an MCP server over stdio, keep the same ledger:
//! a file of the agent session's own, mirrored to the Herdr terminal's
//! `herdr.loops` label inside Herdr. `loops herdr install` puts the
//! Herdr mod that shows it, built into the binary, into Herdr, and
//! `loops setup` adds loops to the agents found and installs that mod.

pub mod herdr;
pub mod ledger;
pub mod mcp;
pub mod setup;
pub mod store;
