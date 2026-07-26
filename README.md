# spice-subckt-rc-reduce

Reduces parasitic RC networks in SPICE subcircuit (`.subckt`) models produced by
IC layout extraction (PEX), so they simulate faster while preserving electrical
behaviour where it matters.

Post-layout netlists are dominated by interconnect parasitics: a cell that
contains four transistors can carry hundreds of extracted resistors and
capacitors. Most of those internal nodes have time constants far below anything
the simulation resolves. This tool removes them and folds their effect into the
nodes that remain.

- **Safe by construction** — ports, supply nets and every node touched by a
  device are never eliminated.
- **Faithful output** — comments survive, element order is preserved, model
  names and temperature coefficients are carried onto merged devices.
- **Batch-capable** — many files per invocation, subcircuits reduced in
  parallel, byte-identical results regardless of thread count.
- **No dependencies** — pure `std`, single static binary.

## Installation

Requires Rust 1.96+ and Cargo.

```
cargo build --release
```

The binary lands at `target/release/spice_subckt_rc_reduce`.

## Quick start

One file:

```
spice_subckt_rc_reduce cell.subckt -o cell_reduced.subckt -v
```

A whole library in one invocation, one output per input:

```
spice_subckt_rc_reduce cells/*.subckt --output-dir reduced/
```

## Options

| Option | Description | Default |
|---|---|---|
| `-o, --output <FILE>` | Output file. Single input only. | — |
| `--output-dir <DIR>` | Output directory, one file per input. Created if absent. | — |
| `-a, --algorithm <NAME>` | `ticer` or `merge` | `ticer` |
| `--tau <VALUE>` | TICER elimination threshold, seconds | `1e-12` |
| `--pg-tau <VALUE>` | TICER threshold on power/ground nets | `5e-12` |
| `--max-fill <N>` | TICER max fill-in edges per elimination | `6` |
| `--r-threshold <R>` | Merge: collapse resistors below this value | `0` (off) |
| `--power-ports <LIST>` | `auto` or comma-separated port names | `auto` |
| `--ground-ports <LIST>` | `auto` or comma-separated port names | `auto` |
| `--subckt <NAME>` | Reduce only the named subcircuit | all |
| `-j, --jobs <N>` | Subcircuits reduced in parallel | CPU count |
| `-v, --verbose` | Print reduction statistics | off |

Exactly one of `-o` / `--output-dir` is required. Options accept both
`--tau 1e-9` and `--tau=1e-9` forms.

### Examples

```
# Aggressive reduction for functional simulation
spice_subckt_rc_reduce block.subckt -o block_reduced.subckt --tau 1e-9 -v

# Merge-only: R and C values preserved exactly
spice_subckt_rc_reduce block.subckt -o block_reduced.subckt -a merge

# Also short out sub-milliohm resistors
spice_subckt_rc_reduce block.subckt -o block_reduced.subckt -a merge --r-threshold 1e-3

# Name the supplies explicitly instead of auto-detecting
spice_subckt_rc_reduce block.subckt -o out.subckt --power-ports VDD,VDDIO --ground-ports VSS

# Batch a cell library, bounded to 8 workers
spice_subckt_rc_reduce lib/*.subckt --output-dir reduced/ --jobs 8
```

## How reduction works

### Node protection

A node is never eliminated if it is any of:

1. **A subcircuit port**, from the `.SUBCKT` line.
2. **A supply or ground net.** The conventional names `0`, `GND`, `VSS` and
   their case variants are always protected, plus anything named by
   `--power-ports` / `--ground-ports` or found by auto-detection.
3. **Attached to a non-R/C element** — `X` instances, `M`, `Q`, `D`, `J`, `T`,
   `S`, `W`, sources, and so on.

Rule 3 is what keeps device terminals intact. For element types whose node
count the parser does not know, every leading token that is not a `key=value`
parameter is treated as a node. Over-protecting only costs some reduction;
under-protecting would leave a device pointing at a net that no longer exists.

### Supply auto-detection

With `--power-ports auto` / `--ground-ports auto` (the default), the tool
ignores capacitors, treats every resistor as a short, then marks any subcircuit
port that lands in the same shorted group as a transistor body terminal.

Raw `M` elements use drain/gate/source/body order. An `X` instance is read as a
FET only when it has four nodes **plus** a subcircuit name — `X1 d g s b nch_mac
W=1U` is a FET, `XU1 a b c INV W=1U` is an ordinary subcircuit instance.

`-v` reports what was detected. If the heuristic misses, name the supplies
explicitly.

### TICER (default)

Eliminates internal nodes in increasing order of time constant,
τ = R_eff × C_node, where R_eff is the parallel combination of the resistors at
the node. Nodes below the threshold are removed by:

| degree | transform |
|---|---|
| 1 | dangling node dropped |
| 2 | series combination |
| 3 | Y-to-Δ |
| ≥ 4 | star-to-mesh, subject to `--max-fill` |

`--max-fill` caps the new edges a single elimination may create, which is what
stops a highly connected node from exploding the element count.

Capacitance at the eliminated node is redistributed to its resistive neighbours
in proportion to conductance. Charge held against ground stays against ground;
charge coupled to another signal net **stays coupled to that same net**, so the
far node keeps its total capacitance and crosstalk paths are not silently
converted into grounded load.

### Merge

Applies five rules to a fixed point: parallel R, parallel C, series R, series C,
and (with `--r-threshold`) collapsing small resistors by shorting their nodes
together.

Except for `--r-threshold`, merge preserves R and C values exactly — series and
parallel combinations are algebraic identities, and a series merge only fires
when the shared node has nothing else attached. It is the conservative choice
when you want a smaller netlist with unchanged behaviour. (Blended temperature
coefficients on a merged device are still an average, as they must be.)

Both algorithms carry model names through, and weight temperature coefficients
(`TC1`, `TC2`, …) onto the resistors they create: by resistance for series
combinations, by conductance for parallel ones.

## Choosing thresholds

`--tau` is the only knob that usually matters. Set it below the fastest
transition you care about resolving; parasitics faster than that contribute
nothing your simulation can see. Start at the default `1e-12`, raise it toward
`1e-10`–`1e-9` for functional simulation where absolute accuracy matters less.

**`--pg-tau` is inert for standard cells, and that is expected.** Rail nodes in
an extracted cell have very low resistance and small capacitance — a typical
0.3 Ω rail segment with 0.3 fF of well capacitance gives τ ≈ 4.5e-17, five
orders of magnitude below the default `--tau`. Those nodes are already
eliminated before `--pg-tau` has anything to say. Sweeping `--pg-tau` from
`1e-12` to `1e-6` on a realistic NAND2 changes the result not at all. The knob
earns its keep on high-resistance well and substrate networks (kΩ × pF puts τ
near `1e-9`), not on metal rails.

If a netlist reduces less than expected, the constraint is almost always node
protection or `--max-fill`, not τ. Run with `-v` and compare the node count
against the number of ports plus device terminals — for a well-reduced cell
those are the same number.

### A worked example

A NAND2 with extracted rails and signal nets, at defaults:

```
Nodes:    40 -> 13
Elements: 65 -> 17
```

All 13 survivors are 5 ports plus 8 transistor terminals. Zero unprotected
nodes remain — the cell is at its floor, and no threshold change can reduce it
further without breaking device connectivity.

## Input handling

Resistors and capacitors may use the simple or the model/parameter form:

```
R1 n1 n2 100
R6 n1 n2 res_mod R=1125.3 TC1=0.0001 TC2=0.0000006
C1 n1 0 1.5pF
```

- `+` continuation lines are folded into the line they extend.
- Values may carry unit text: `1.5pF`, `1kohm`, `10nH` all parse. Everything
  after the SPICE scale suffix is ignored. As in SPICE, a bare `F` means femto.
- `MEG` is megohms; `M` on input is milli.

## Output guarantees

- **Comments and blank lines inside a `.SUBCKT` are preserved.**
- **Element order is preserved.** Surviving elements stay where they were;
  newly created ones are appended. A reduced netlist diffs cleanly against its
  source.
- **The milli suffix is never written.** `M` means milli in SPICE but reads as
  mega to most engineers and to some simulators, and since the language is
  case-insensitive, `m` cannot disambiguate it. Values from `0.001` to `999.9`
  are written as plain decimals — `0.6`, never `600M`. `M` is still accepted on
  input.
- **No degenerate elements.** Capacitance that would land on ground itself, or
  put both plates on one net, is dropped rather than emitted as a self-loop.
- **Output re-reads identically.** Reduced files round-trip through the tool
  without value drift.

## Diagnostics and exit status

Non-fatal problems go to stderr as `warning:` lines rather than passing
silently — an R or C whose value cannot be read (it becomes a passthrough,
which quietly blocks reduction), or a `.SUBCKT` with no `.ENDS` (recovered, not
discarded).

In a batch, a file that fails is reported and skipped; the remaining files are
still processed. Exit status is `0` on success, `1` if any file failed, `2` for
a command-line error. `--output-dir` refuses to overwrite an input file.

## Performance

A 100k-node, 204k-element netlist reduces in about 2.7 s on a single core —
roughly 40k nodes/s. Subcircuits are reduced in parallel; because they share no
state, output is byte-identical to a single-threaded run whatever `--jobs` is
set to. A library of 40 subcircuits of that same total size drops from 1.5 s to
0.5 s across 24 cores.

Files in a batch are processed in sequence, so peak memory is bounded by the
largest single file rather than the batch. Each in-flight subcircuit holds its
own graph, so memory scales with worker count — lower `--jobs` to trade
throughput back for memory.

A netlist that is one enormous subcircuit does not benefit from threads: TICER
is a τ-ordered greedy elimination in which every step mutates its neighbours,
so the kernel is inherently sequential.

## Development

```
cargo test          # 69 tests
cargo clippy --all-targets
cargo fmt --check
```

Source layout:

| file | role |
|---|---|
| `src/main.rs` | CLI, batch driver, parallel subcircuit scheduling |
| `src/parser.rs` | `.subckt` reading and writing |
| `src/value.rs` | SPICE engineering-notation parse and format |
| `src/graph.rs` | RC network graph |
| `src/ticer.rs` | TICER elimination |
| `src/merge.rs` | Merge-rule reduction |
| `src/ports.rs` | Supply/ground detection via resistor shorts |

## License

MIT. See [LICENSE](LICENSE).
