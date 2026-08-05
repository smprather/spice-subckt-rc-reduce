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

The binary lands at `target/release/spice-subckt-rc-reduce`.

## Quick start

One file:

```
spice-subckt-rc-reduce cell.subckt -o cell_reduced.subckt -v
```

A whole library in one invocation, one output per input:

```
spice-subckt-rc-reduce cells/*.subckt --output-dir reduced/
```

## Options

| Option | Description | Default |
|---|---|---|
| `-o, --output <FILE>` | Output file. Single input only. | — |
| `--output-dir <DIR>` | Output directory, one file per input. Created if absent. | — |
| `-a, --algorithm <NAME>` | `ticer` or `merge` | `ticer` |
| `--tau <VALUE>` | TICER elimination threshold, seconds | `1e-14` |
| `--max-fill <N>` | TICER max fill-in edges per elimination | `6` |
| `--r-threshold <R>` | Merge: collapse resistors below this value | `0` (off) |
| `--power-ports <LIST>` | `auto` or comma-separated port names | `auto` |
| `--ground-ports <LIST>` | `auto` or comma-separated port names | `auto` |
| `--subckt <NAME>` | Reduce only the named subcircuit | all |
| `--short-body-to-rail` | Tie FET bodies to their supply port (digital cells) | off |
| `-j, --jobs <N>` | Subcircuits reduced in parallel | CPU count |
| `-v, --verbose` | Print reduction statistics | off |

Exactly one of `-o` / `--output-dir` is required. Options accept both
`--tau 1e-9` and `--tau=1e-9` forms.

### Examples

```
# Aggressive reduction for functional simulation
spice-subckt-rc-reduce block.subckt -o block_reduced.subckt --tau 1e-9 -v

# Merge-only: R and C values preserved exactly
spice-subckt-rc-reduce block.subckt -o block_reduced.subckt -a merge

# Also short out sub-milliohm resistors
spice-subckt-rc-reduce block.subckt -o block_reduced.subckt -a merge --r-threshold 1e-3

# Standard-cell flow: release body nodes for elimination
spice-subckt-rc-reduce cell.pex_rc.spice -o cell_r.spice --short-body-to-rail

# Name the supplies explicitly instead of auto-detecting
spice-subckt-rc-reduce block.subckt -o out.subckt --power-ports VDD,VDDIO --ground-ports VSS

# Batch a cell library, bounded to 8 workers
spice-subckt-rc-reduce lib/*.subckt --output-dir reduced/ --jobs 8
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

`--tau` is the main knob. Set it well below the fastest transition you need to
resolve; parasitics faster than that contribute nothing the simulation can see.
The `1e-14` default is about 0.1–0.3% of a transition at 5nm-class nodes, and
three orders below a 130nm-class transition — conservative either way.

The default was chosen against measurements, not scaled by intuition. On the
sky130 HD standard-cell library (437 extracted cells, 67,829 nodes total):

| `--tau` | nodes after | elements after |
|---|---|---|
| `1e-12` | 45,616 | 106,925 |
| **`1e-14`** | **46,555** | **106,463** |
| `1e-15` | 50,958 | 105,880 |

`1e-15` leaves 5,342 more nodes standing — an 11% regression — because the
median free-node τ in these cells is 2.4e-16 and the distribution runs out to
1.2e-14. `1e-14` sits just past the knee: it costs 2% against `1e-12` while
being 100× safer for faster technologies.

### When a cell will not reduce further

It is almost never τ. On a real extracted cell, every unprotected node already
sits below the threshold — the limits are node protection and `--max-fill`.
For `lpflow_isobufsrckapwr_16` (484 nodes), 240 are protected outright: 232
device terminals plus 8 ports. That is the floor, and raising `--tau` from
`1e-14` to `1e-11` eliminates not one additional node.

`--max-fill` is what binds after that, and it trades node count against element
count, because a star-to-mesh on a degree-N node creates N(N-1)/2 edges:

| `--max-fill` | nodes | elements |
|---|---|---|
| 6 (default) | 324 | 751 |
| 20 | 296 | 790 |
| 100 | 262 | 1213 |
| 1000 | 240 (floor) | 2274 |

Reaching the floor nearly triples the element count. For a direct solver the
matrix loses 26% of its dimension but gets roughly three times denser — usually
a bad trade. The default of 6 is a reasonable operating point; 20 is a modest
stretch.

## Body shorting for standard cells

`--short-body-to-rail` re-points every FET body terminal at the supply port its
node is resistor-shorted to, discarding the tap-to-body well/substrate
resistance.

Body nodes are typically the largest protected population in an extracted cell
— held solely by the device connection — so releasing them is the highest-value
lever available. Across the sky130 HD library it beats the previous default on
both axes at once:

| | nodes | elements |
|---|---|---|
| `--tau 1e-12` (old default) | 45,616 | 106,925 |
| `--tau 1e-14 --short-body-to-rail` | **45,029** | **103,409** |

This is an approximation, not an exact transform: it assumes bodies are tied to
the rails by construction. That holds for digital standard cells. Do not use it
on circuits that depend on body effect or substrate coupling — bandgaps, ADCs
and DACs, SerDes, anything with deliberately biased wells. Hence opt-in.

Bodies are only ever tied to ports the subcircuit actually declares, so the
rewrite cannot invent a connection to a net the cell does not have. A body with
no supply port of its own is left alone.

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

## Negative passives

The tool never emits a negative resistance or capacitance, and never creates
one. Reduction is Gaussian elimination on a positive-conductance network, whose
Schur complement stays positive — a Y-to-Δ or star-to-mesh step computes
`R_ij = g_sum / (g_i * g_j)`, which cannot change sign. Verified across 118,684
resistors in the reduced sky130 library, and by a randomised stress test over
conductances spanning eleven decades.

Negative values **in the input** are rewritten, loudly:

| input | action | why |
|---|---|---|
| negative R | replaced by its magnitude | the sign is the artifact; the magnitude is the series resistance the extractor computed. Shorting instead would merge the two nodes, which can silently join two device terminals. |
| negative C | commented out | these come from over-subtraction when an extractor decomposes coupling, so the physical value is at or near zero. Taking the magnitude would add charge that was never there, and a zero-valued capacitor is just clutter. |

A removed capacitor stays in the file as a comment, so the artifact is still
visible at the line where it occurred and the original value is recoverable:

```
* negative capacitance removed: C31 VPB VGND -0.02123f
```

Every rewrite is also reported on stderr under a `!!! NEGATIVE VALUES
REWRITTEN` banner naming each element and its original value. They are extraction bugs
worth chasing, not something to let pass quietly. Three cells in the sky130 HD
library trip it, all with negative capacitors.

A node whose resistance is zero or negative is also never eliminated *through*
— doing so yields an infinite replacement — so such a network passes through
structurally unchanged.

## What is conserved

**Switched charge at every port is preserved.** That is the quantity that sets
dynamic power (`P = alpha*C*V^2*f`), so cell characterisation power results are
not affected by reduction.

Measured on the sky130 HD library by ramping each port to VDD in turn with the
others held at 0 and integrating the driver current, original versus reduced:

| | measurements | worst error |
|---|---|---|
| `--tau 1e-14` | 191 ports / 25 cells | **2.7e-04** |
| `--tau 1e-14 --short-body-to-rail` | 191 ports / 25 cells | **2.7e-04** |

That residual is transient-integration tolerance, not a modelling difference.
Body shorting adds none of its own.

Re-run it on your own cells with:

```
validation/charge-conservation.py --binary target/release/spice-subckt-rc-reduce \
    cells/*.pex_rc.spice
```

### Why total lumped capacitance is the wrong metric

Summing capacitor values before and after can show a drop — up to 5% on one
sky130 cell. That is not lost charge. Reduction merges nodes, and capacitance
between two nodes that end up equipotential stores no charge and draws no
switching current. TICER weights each redistributed share by conductance, so
the part of a node's capacitance that "belongs to" a neighbour it is already
tied to correctly contributes nothing.

Forcing the lumped total to be conserved would make power results *worse*, not
better: it would re-add capacitance that is never actually switched, biasing
dynamic power high.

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
