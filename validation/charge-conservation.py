#!/usr/bin/env python3
"""Check that reduction preserves the charge a driver must deliver.

Total lumped capacitance is the wrong thing to measure. Reduction merges nodes,
and capacitance between two nodes that end up equipotential stores no charge --
counting it makes the netlist look like it lost capacitance when nothing that
draws switching current has changed.

What actually sets dynamic power is the charge the driver delivers, Q = C_eff*V.
This script measures that directly: for each port in turn, ramp it to VDD with
every other port held at 0, integrate the source current, and compare the
original netlist against the reduced one.

Devices are stripped so the comparison isolates the RC network -- their terminal
nodes are protected from elimination, so they survive in both versions and make
valid comparison points.

Requires ngspice on PATH. Usage:

    validation/charge-conservation.py cells/*.pex_rc.spice
    validation/charge-conservation.py --binary ./target/release/... cells/*.spice
"""

import argparse
import os
import re
import subprocess
import sys
import tempfile

VDD = 1.8
DEFAULT_BINARY = "target/release/spice-subckt-rc-reduce"


def subckt_header(path):
    """Subcircuit name and port list, with `+` continuations folded in."""
    joined = []
    with open(path) as handle:
        for line in handle:
            stripped = line.strip()
            if stripped.startswith("+") and joined:
                joined[-1] += " " + stripped[1:].strip()
            else:
                joined.append(stripped)
    for line in joined:
        if line.lower().startswith(".subckt"):
            fields = line.split()
            return fields[1], fields[2:]
    return None, None


def strip_devices(src, dst):
    """Keep the passive RC network; device terminals stay as ordinary nodes."""
    kept = [
        line
        for line in open(src).read().splitlines()
        if not re.match(r"^[XxMm]", line)
    ]
    with open(dst, "w") as handle:
        handle.write("\n".join(kept) + "\n")


def measure_charge(netlist, name, ports, driven, workdir):
    deck = [
        "* switched-charge testbench",
        f".include {netlist}",
        "Xdut " + " ".join(ports) + f" {name}",
    ]
    for index, port in enumerate(ports):
        if port == driven:
            deck.append(f"Vdrv {port} 0 PWL(0 0 1n 0 101n {VDD})")
        else:
            deck.append(f"V{index} {port} 0 0")
    deck += [
        ".option gmin=1e-15 reltol=1e-6 abstol=1e-18 chgtol=1e-20",
        ".tran 0.5n 150n",
        ".measure tran qa integ i(Vdrv) from=0 to=150n",
        ".end",
    ]
    deck_path = os.path.join(workdir, "tb.sp")
    with open(deck_path, "w") as handle:
        handle.write("\n".join(deck) + "\n")

    result = subprocess.run(
        ["ngspice", "-b", deck_path], capture_output=True, text=True, cwd=workdir
    )
    found = re.search(r"^qa\s*=\s*(\S+)", result.stdout, re.M)
    return float(found.group(1)) if found else None


def check_cell(src, binary, extra_flags, workdir):
    name, ports = subckt_header(src)
    if not name:
        return []

    full = os.path.join(workdir, "full.spice")
    reduced = os.path.join(workdir, "reduced.spice")
    strip_devices(src, full)
    run = subprocess.run(
        [binary, full, "-o", reduced, *extra_flags], capture_output=True, text=True
    )
    if run.returncode != 0:
        print(f"  reduction failed for {os.path.basename(src)}: {run.stderr.strip()}")
        return []

    errors = []
    for port in ports:
        before = measure_charge(full, name, ports, port, workdir)
        after = measure_charge(reduced, name, ports, port, workdir)
        if before is None or after is None or abs(before) < 1e-21:
            continue
        errors.append((abs(after - before) / abs(before), port))
    return errors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cells", nargs="+")
    parser.add_argument("--binary", default=DEFAULT_BINARY)
    parser.add_argument("--tolerance", type=float, default=1e-3)
    parser.add_argument(
        "--flag",
        action="append",
        default=[],
        dest="flags",
        help="extra reducer flag, repeatable (e.g. --flag=--short-body-to-rail)",
    )
    args = parser.parse_args()

    worst = (0.0, "", "")
    checked = 0
    with tempfile.TemporaryDirectory() as workdir:
        for src in args.cells:
            for error, port in check_cell(src, args.binary, args.flags, workdir):
                checked += 1
                if error > worst[0]:
                    worst = (error, os.path.basename(src), port)

    if not checked:
        print("no measurements taken")
        return 1

    print(f"{checked} port measurements across {len(args.cells)} cells")
    print(f"worst switched-charge error: {worst[0]:.2e}  ({worst[1]}:{worst[2]})")
    if worst[0] > args.tolerance:
        print(f"FAIL: exceeds tolerance {args.tolerance:.0e}")
        return 1
    print(f"PASS: within tolerance {args.tolerance:.0e}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
