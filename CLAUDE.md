# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

RC reduction tool for SPICE subcircuit (`.subckt`) models. Parses parasitic RC networks from IC layout extraction (PEX), reduces them using TICER or merge algorithms, and outputs simplified `.subckt` files.

## Development Environment

- Rust 1.96+
- Build/test tool: Cargo

## Commands

- **Run:** `cargo run -- <input.subckt> -o <output.subckt> [options]`
- **Batch:** `cargo run -- <inputs...> --output-dir <dir> [options]`
- **Test:** `cargo test`
- **Lint:** `cargo clippy --all-targets` and `cargo fmt --check` — both must be
  clean; the tree is kept warning-free.
- **Build:** `cargo build --release`

No external crates. Keep it that way unless there is a strong reason —
parallelism is built on `std::thread`, not rayon.

## Architecture

- `src/main.rs` — CLI, batch driver, parallel subcircuit scheduling
- `src/value.rs` — SPICE engineering notation parser/formatter
- `src/parser.rs` — `.subckt` file parsing and writing
- `src/graph.rs` — RC network graph representation
- `src/ticer.rs` — TICER reduction algorithm
- `src/merge.rs` — Simple node-merging reduction
- `src/ports.rs` — Supply/ground detection via resistor shorts

## Domain Context

SPICE subcircuit models (`.subckt`) define circuit components with resistor-capacitor (RC) networks. RC reduction simplifies these networks while preserving electrical behavior, reducing simulation time.

### Element formats

Resistors and capacitors may use either simple or model/param format:
- `R1 n1 n2 100`
- `R6 n1 n2 res_mod R=1125.3 TC1=0.0001 TC2=0.0000006`

Temperature coefficients (TC1, TC2, etc.) are weighted-averaged onto every
resistor either algorithm creates — resistance-weighted for series
combinations, conductance-weighted for parallel ones.

Values may carry trailing unit text (`1.5pF`, `1kohm`, `10nH`); everything after
the SPICE scale suffix is ignored. A bare `F` is femto, not farads.

`format_value` never emits the milli suffix: `M` is milli in SPICE but reads as
mega to most engineers and to some simulators, and case-insensitivity means `m`
cannot disambiguate it. `FORMAT_TABLE` therefore carries a separate match
threshold and divisor so the unsuffixed band spans `0.001`–`999.9` and prints
plain decimals. Do not "simplify" that back into one column, and do not re-add
a milli row. Parsing still accepts `M`/`m` on input.

### Node protection

Nodes are protected from elimination if they are:
1. Subcircuit ports (from `.SUBCKT` line)
2. Ground nets — `DEFAULT_GROUND_NAMES` in `graph.rs` (`0`, `GND`, `VSS` and
   case variants) is always applied, plus anything from `--power-ports` /
   `--ground-ports`
3. Connected to any non-R/C element (M, X, Q, D, T, S, W, etc.)

Do not narrow rule 2 to only the resolved P/G ports: a netlist with no
detectable supplies would then treat net `0` as an ordinary internal node and
eliminate it.

In real PEX netlists, MOSFETs are typically X instances (subcircuit wrappers from foundry models), not raw M elements. The parser handles X instances by discarding params and the subcircuit name, treating the remaining tokens as net nodes.

`element_node_count` in `parser.rs` holds the per-type node counts. Unknown
types fall back to protecting every leading non-`key=value` token.
Over-protecting only costs reduction; under-protecting leaves dangling node
references in the output.

Power/ground port auto-detection ignores capacitors, shorts all resistors, then
marks any subcircuit port connected to a transistor body as a supply port. Raw
`M` elements use drain/gate/source/body order. An `X` instance is read as a FET
only when it has four nodes *plus* a subcircuit name (five non-param tokens) —
`X1 d g s b nch_mac W=1U` is a FET, `XU1 a b c INV W=1U` is not.

TICER uses `--pg-tau` for internal nodes on resistor-shorted power/ground
networks, and `--tau` elsewhere. Note that `--pg-tau` is effectively inert on
standard cells: rail nodes have R_eff around 0.15 Ω and sub-fF capacitance, so
tau lands near 4.5e-17 and they are already eliminated by `--tau`. Sweeping it
over six orders of magnitude on a realistic NAND2 changes nothing. It matters
for high-resistance well/substrate networks. Do not "tune" it in response to a
cell that is not reducing — check node protection and `--max-fill` first.

### Capacitance redistribution

When TICER eliminates a node, its capacitance is split by conductance across
the resistive neighbours. Charge held against ground stays against ground;
charge coupled to another signal net stays coupled to that net, so the far node
keeps its total capacitance. Shares that would land on ground itself, or that
would put both plates on one net, are dropped rather than emitted as self
loops. New ground capacitors tie to `RcGraph::ground_reference()`, never a
hardcoded `0`.

### Batch handling

`run` loops over `args.inputs` sequentially and calls `run_one` per file, so
peak memory is bounded by the largest file rather than the batch. A failing
file is counted and skipped, never aborting the batch; the process still exits
non-zero. `output_path` refuses to write over an input, which `--output-dir`
aimed at the source tree would otherwise do.

Exactly one of `-o` / `--output-dir` is required, and `-o` rejects more than one
input rather than silently writing every result to the same path.

### Parallelism

`reduce_all` in `main.rs` reduces subcircuits on a worker pool (`std::thread`,
no external crate) fed by a shared `AtomicUsize` cursor — subcircuit sizes vary
by orders of magnitude, so fixed chunking load-balances badly. `reduce_one`
takes `&Subcircuit` and returns owned elements, which is what lets workers share
the input immutably. Results are sorted back into input order, so `--jobs` never
changes the output. There is a test asserting exactly that; keep it passing.

Peak memory scales with worker count because each in-flight subcircuit holds a
whole graph. `--jobs` is the knob.

TICER's own loop is **not** parallelisable as written: it is a tau-ordered
greedy elimination whose every step mutates its neighbours' edges. Connected-
component decomposition does not rescue it either — coupling capacitors fuse
the whole netlist into one component. Making the kernel parallel needs
distance-2 independent-set batching, which changes elimination order and
therefore results.

### Output fidelity

Comments and blank lines inside a `.SUBCKT` are parsed as text-only elements
(`Element::is_text_only`) so they survive rewriting. `to_subcircuit` keeps
surviving elements in their original file position and appends newly created
ones, so reduced netlists diff cleanly against their source.

Non-fatal parse problems go into `SpiceFile::warnings`, which `main` prints to
stderr. An R or C whose value cannot be read becomes a passthrough — that
silently blocks reduction, so it must always warn.

### Performance characteristics

`elements_between` scans the lower-degree endpoint. This is not a micro-
optimisation: ground carries an edge to nearly every node, and scanning it once
per neighbour made `merge` O(N^2) — 12 s at 8k nodes, and it did not finish at
100k. Keep the smaller-side scan.

Hot read paths use the borrowed iterators (`iter_elements_at`,
`iter_of_type_at`), not the cloning `elements_at` / `resistors_at` family. An
`RcElement` owns four `String`s plus a param map; `compute_tau` runs once per
node and again per neighbour of every elimination, so cloning there dominated
the profile.

The remaining ceiling is `String`-keyed `BTreeMap`s — about a third of kernel
time is `memcmp` on keys, and allocator contention caps parallel scaling near
4x. Interning node and element names to `u32` indices is the next real win and
would lift both single-thread speed and the parallel ceiling.

`ResistorShorts` exists so the resistor-short union is built once per
subcircuit. It used to be built twice, once per ports query.

## Workflow

- Keep `README.md` in sync with any changes to configuration, CLI options,
  usage, or behavior.
- Help text lives in `usage()` in `main.rs`. It uses a leading `\` and literal
  newlines — never line continuations, because a trailing `\` inside a Rust
  string literal eats the following line's indentation and silently flattens
  the help output.
- Claims about performance or behaviour in the docs are measured, not
  estimated. If you change one, re-measure it.
