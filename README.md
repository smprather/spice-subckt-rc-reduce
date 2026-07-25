# spice-subckt-rc-reduce

RC reduction tool for SPICE subcircuit (`.subckt`) models. Simplifies parasitic RC networks while preserving electrical behavior at port nodes, reducing simulation time.

## Installation

Requires Rust 1.96+ and Cargo.

```
cargo build --release
```

## Usage

```
cargo run -- input.subckt -o output.subckt [options]
```

### Options

| Option | Description | Default |
|---|---|---|
| `-o, --output` | Output file (required) | — |
| `-a, --algorithm` | `ticer` or `merge` | `ticer` |
| `--tau` | TICER: time constant threshold | `1e-12` |
| `--pg-tau` | TICER: power/ground net time constant threshold | `5e-12` |
| `--max-fill` | TICER: max fill-in edges per elimination | `6` |
| `--r-threshold` | Merge: small resistor merge threshold | `0` (disabled) |
| `--power-ports` | `auto` or comma-separated subcircuit power ports | `auto` |
| `--ground-ports` | `auto` or comma-separated subcircuit ground ports | `auto` |
| `--subckt` | Target a specific subcircuit by name | all |
| `-v, --verbose` | Print reduction statistics | off |

### Examples

TICER reduction with 1ns threshold:

```
cargo run -- input.subckt -o reduced.subckt -a ticer --tau 1e-9 -v
```

Merge-based reduction with small resistor elimination:

```
cargo run -- input.subckt -o reduced.subckt -a merge --r-threshold 0.1 -v
```

Override auto-detected power/ground ports:

```
cargo run -- input.subckt -o reduced.subckt --power-ports VDD,AVDD --ground-ports VSS,AVSS
```

## Node Protection

Nodes are never eliminated if they are:
- **Subcircuit ports** (from the `.SUBCKT` line)
- **Ground/power ports** (configurable via `--power-ports` and `--ground-ports`)
- **Connected to non-R/C elements** (X instances, MOSFETs, diodes, etc.)

This ensures that nets referenced by device instances (e.g. X subcircuit wrappers from foundry models) are preserved in the reduced output.

By default, `--power-ports auto` and `--ground-ports auto` detect supply ports
heuristically. The detector ignores capacitors, treats all resistors as shorts,
then marks any subcircuit port in the same shorted component as a transistor body
node. Raw `M` elements use drain/gate/source/body order. Four-port `X`
instances are treated as FETs with drain/gate/source/body order.

TICER uses `--pg-tau` for internal nodes on resistor-shorted power/ground
networks, and `--tau` elsewhere.

## Algorithms

**TICER** — Eliminates internal nodes ordered by time constant (τ = R_eff × C_node). Nodes with τ below the threshold are removed via series combination (degree 2), Y-to-Δ transform (degree 3), or star-to-mesh (degree ≥ 4). Capacitance is redistributed to neighbors proportional to conductance.

**Merge** — Iteratively applies five rules to fixed-point: parallel R merge, parallel C merge, series R merge, series C merge, and small R node collapse.

Both algorithms preserve model names and weighted-average temperature coefficients (TC1, TC2, etc.) when merging resistors.

## Development

```
cargo test
```
