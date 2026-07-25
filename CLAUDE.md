# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

RC reduction tool for SPICE subcircuit (`.subckt`) models. Parses parasitic RC networks from IC layout extraction (PEX), reduces them using TICER or merge algorithms, and outputs simplified `.subckt` files.

## Development Environment

- Rust 1.96+
- Build/test tool: Cargo

## Commands

- **Run:** `cargo run -- <input.subckt> -o <output.subckt> [options]`
- **Test:** `cargo test`
- **Build:** `cargo build --release`

## Architecture

- `src/main.rs` — CLI entry point, binary name `spice_subckt_rc_reduce`
- `src/value.rs` — SPICE engineering notation parser/formatter
- `src/parser.rs` — `.subckt` file parsing and writing
- `src/graph.rs` — RC network graph representation
- `src/ticer.rs` — TICER reduction algorithm
- `src/merge.rs` — Simple node-merging reduction

## Domain Context

SPICE subcircuit models (`.subckt`) define circuit components with resistor-capacitor (RC) networks. RC reduction simplifies these networks while preserving electrical behavior, reducing simulation time.

### Element formats

Resistors and capacitors may use either simple or model/param format:
- `R1 n1 n2 100`
- `R6 n1 n2 res_mod R=1125.3 TC1=0.0001 TC2=0.0000006`

Temperature coefficients (TC1, TC2, etc.) are weighted-averaged when merging resistors.

### Node protection

Nodes are protected from elimination if they are:
1. Subcircuit ports (from `.SUBCKT` line)
2. Ground/power ports (configurable via `--power-ports` and `--ground-ports`)
3. Connected to any non-R/C element (M, X, Q, D, etc.)

In real PEX netlists, MOSFETs are typically X instances (subcircuit wrappers from foundry models), not raw M elements. The parser handles X instances by discarding params and the subcircuit name, treating the remaining tokens as net nodes.

Power/ground port auto-detection ignores capacitors, shorts all resistors, then
marks any subcircuit port connected to a transistor body as a supply port. Raw
`M` elements use drain/gate/source/body order. Four-port `X` instances are
assumed to be FETs with drain/gate/source/body order.

TICER uses `--pg-tau` for internal nodes on resistor-shorted power/ground
networks, and `--tau` elsewhere.

## Workflow

- Keep `README.md` in sync with any changes to configuration, CLI options, usage, or behavior.
