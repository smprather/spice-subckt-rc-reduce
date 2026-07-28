use rcreduce::graph::{default_ground_set, from_subcircuit, to_subcircuit};
use rcreduce::merge::reduce_merge;
use rcreduce::parser::{Element, Subcircuit, parse_file, write_file};
use rcreduce::ports::{ResistorShorts, short_fet_bodies_to_ports};
use rcreduce::ticer::reduce_ticer;
use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

#[derive(Debug)]
struct Args {
    inputs: Vec<String>,
    output: Option<String>,
    output_dir: Option<String>,
    algorithm: String,
    tau: f64,
    max_fill: usize,
    r_threshold: f64,
    subckt: Option<String>,
    power_ports: PortList,
    ground_ports: PortList,
    jobs: Option<usize>,
    short_body_to_rail: bool,
    verbose: bool,
}

#[derive(Clone, Debug)]
enum PortList {
    Auto,
    Explicit(BTreeSet<String>),
}

impl PortList {
    fn resolve(&self, auto_ports: &BTreeSet<String>) -> BTreeSet<String> {
        match self {
            Self::Auto => auto_ports.clone(),
            Self::Explicit(ports) => ports.clone(),
        }
    }
}

fn main() {
    match parse_args(env::args().skip(1).collect()) {
        Ok(args) => {
            if let Err(err) = run(args) {
                eprintln!("{err}");
                process::exit(1);
            }
        }
        Err(err) => {
            eprintln!("{err}");
            eprintln!("{}", usage());
            process::exit(2);
        }
    }
}

fn run(args: Args) -> Result<(), String> {
    if let Some(dir) = &args.output_dir {
        fs::create_dir_all(dir).map_err(|err| format!("{dir}: {err}"))?;
    }

    // Files are processed one at a time so peak memory stays bounded by the
    // largest file; the parallelism is over the subcircuits inside each one,
    // which is where the work actually is.
    // One bad file must not abandon the rest of the batch.
    let mut failed = 0usize;
    for input in &args.inputs {
        let result = output_path(input, &args).and_then(|output| run_one(input, &output, &args));
        if let Err(err) = result {
            eprintln!("{input}: {err}");
            failed += 1;
        }
    }

    match failed {
        0 => Ok(()),
        1 => Err("1 file failed".to_string()),
        n => Err(format!("{n} files failed")),
    }
}

/// Where a given input's reduced netlist goes. Refuses to write over the input
/// itself, which `--output-dir` pointed at the source tree would otherwise do.
fn output_path(input: &str, args: &Args) -> Result<PathBuf, String> {
    let Some(dir) = &args.output_dir else {
        return Ok(PathBuf::from(
            args.output.as_ref().expect("validated in parse_args"),
        ));
    };

    let name = Path::new(input)
        .file_name()
        .ok_or_else(|| "not a file path".to_string())?;
    let output = Path::new(dir).join(name);
    if output == Path::new(input) {
        return Err("--output-dir would overwrite the input file".to_string());
    }
    Ok(output)
}

fn run_one(input: &str, output: &Path, args: &Args) -> Result<(), String> {
    let mut spice_file = parse_file(input)?;
    for warning in &spice_file.warnings {
        eprintln!("warning: {input}: {warning}");
    }
    report_negatives(input, &spice_file.negatives);
    if spice_file.subcircuits.is_empty() {
        return Err("No subcircuits found in input file.".to_string());
    }

    let reductions = reduce_all(&spice_file.subcircuits, args)?;

    if args.verbose && args.inputs.len() > 1 {
        println!("File: {input}");
    }
    for reduction in reductions {
        if args.verbose {
            let subckt = &spice_file.subcircuits[reduction.index];
            println!("Subcircuit: {}", subckt.name);
            if !reduction.auto_ports.is_empty() {
                println!("  Auto P/G: {}", join_ports(&reduction.auto_ports));
            }
            println!(
                "  Nodes:    {} -> {}",
                reduction.nodes_before, reduction.nodes_after
            );
            println!(
                "  Elements: {} -> {}",
                reduction.elements_before, reduction.elements_after
            );
        }
        spice_file.subcircuits[reduction.index].elements = reduction.elements;
    }

    write_file(&spice_file, output)?;

    if args.verbose {
        println!("Output written to {}", output.display());
    }

    Ok(())
}

/// Negative passives are rewritten on the way in, and that is never allowed to
/// pass quietly: it changes the netlist, and the input that produced it is
/// almost certainly an extraction artifact worth chasing down.
fn report_negatives(input: &str, negatives: &[rcreduce::parser::NegativeValue]) {
    if negatives.is_empty() {
        return;
    }

    const SHOWN: usize = 10;
    let resistors = negatives.iter().filter(|n| n.element_type == "R").count();
    let capacitors = negatives.len() - resistors;

    eprintln!("!!! NEGATIVE VALUES REWRITTEN in {input}");
    if resistors > 0 {
        eprintln!("!!!   {resistors} negative resistor(s) replaced with their magnitude");
    }
    if capacitors > 0 {
        eprintln!("!!!   {capacitors} negative capacitor(s) clamped to zero");
    }
    for negative in negatives.iter().take(SHOWN) {
        eprintln!("!!!     {}", negative.describe());
    }
    if let Some(rest) = negatives.len().checked_sub(SHOWN).filter(|rest| *rest > 0) {
        eprintln!("!!!     ... and {rest} more");
    }
    eprintln!("!!! These are extraction artifacts. Check the source netlist.");
}

/// The reduced form of one subcircuit, plus the statistics `-v` reports.
/// Carrying the new elements out separately lets every subcircuit be reduced
/// from a shared reference, which is what makes the work parallelisable.
struct Reduction {
    index: usize,
    elements: Vec<Element>,
    auto_ports: BTreeSet<String>,
    nodes_before: usize,
    nodes_after: usize,
    elements_before: usize,
    elements_after: usize,
}

/// Reduces every selected subcircuit, in parallel when there is more than one.
/// Subcircuits share no state, so results are identical to a sequential run;
/// they are returned in input order to keep output deterministic.
fn reduce_all(subcircuits: &[Subcircuit], args: &Args) -> Result<Vec<Reduction>, String> {
    let targets: Vec<usize> = subcircuits
        .iter()
        .enumerate()
        .filter(|(_, subckt)| {
            args.subckt
                .as_ref()
                .is_none_or(|target| target == &subckt.name)
        })
        .map(|(index, _)| index)
        .collect();

    // Each in-flight subcircuit holds its own graph, so peak memory scales with
    // the worker count. `--jobs` is the knob for that trade.
    let workers = args
        .jobs
        .unwrap_or_else(|| {
            thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
        })
        .min(targets.len());

    if workers <= 1 {
        return targets
            .into_iter()
            .map(|index| reduce_one(subcircuits, index, args))
            .collect();
    }

    // A shared cursor rather than fixed chunks: subcircuit sizes vary by orders
    // of magnitude in real netlists, so threads must pull work as they finish.
    let cursor = AtomicUsize::new(0);
    let targets = &targets;
    let mut collected: Vec<Result<Reduction, String>> = thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let next = cursor.fetch_add(1, Ordering::Relaxed);
                        let Some(&index) = targets.get(next) else {
                            return done;
                        };
                        done.push(reduce_one(subcircuits, index, args));
                    }
                })
            })
            .collect();

        handles
            .into_iter()
            .flat_map(|handle| handle.join().expect("reduction thread panicked"))
            .collect()
    });

    collected.sort_by_key(|result| match result {
        Ok(reduction) => reduction.index,
        Err(_) => usize::MAX,
    });
    collected.into_iter().collect()
}

fn reduce_one(subcircuits: &[Subcircuit], index: usize, args: &Args) -> Result<Reduction, String> {
    let subckt = &subcircuits[index];

    // The resistor-short union is reused for supply detection and for deciding
    // which rail each body belongs to; building it walks every element.
    let mut shorts = ResistorShorts::new(subckt);
    let auto_ports = shorts.body_connected_ports(subckt);
    // Conventional ground names are always protected. Without them a netlist
    // with no detectable supply ports would treat net 0 as an ordinary
    // internal node and happily eliminate it.
    let mut ground_names = default_ground_set();
    ground_names.extend(args.power_ports.resolve(&auto_ports));
    ground_names.extend(args.ground_ports.resolve(&auto_ports));

    // Bodies are tied to the rails only against the subcircuit's own ports, so
    // the rewrite cannot invent a connection to a net the cell does not have.
    let shorted;
    let subckt = if args.short_body_to_rail {
        let supply_ports: BTreeSet<String> = subckt
            .ports
            .iter()
            .filter(|port| ground_names.contains(*port))
            .cloned()
            .collect();
        shorted = short_fet_bodies_to_ports(subckt, &mut shorts, &supply_ports);
        &shorted
    } else {
        subckt
    };

    let mut graph = from_subcircuit(subckt, Some(ground_names));
    let nodes_before = graph.nodes.len();
    let elements_before = graph.elements.len();

    match args.algorithm.as_str() {
        "ticer" => reduce_ticer(&mut graph, args.tau, args.max_fill),
        "merge" => reduce_merge(&mut graph, args.r_threshold),
        _ => return Err(format!("invalid algorithm: {}", args.algorithm)),
    }

    let nodes_after = graph.nodes.len();
    let elements_after = graph.elements.len();

    Ok(Reduction {
        index,
        elements: to_subcircuit(&graph, subckt).elements,
        auto_ports,
        nodes_before,
        nodes_after,
        elements_before,
        elements_after,
    })
}

fn parse_args(args: Vec<String>) -> Result<Args, String> {
    let mut inputs: Vec<String> = Vec::new();
    let mut output = None;
    let mut output_dir = None;
    let mut algorithm = "ticer".to_string();
    let mut tau = 1e-14;
    let mut max_fill = 6usize;
    let mut r_threshold = 0.0;
    let mut subckt = None;
    let mut power_ports = PortList::Auto;
    let mut ground_ports = PortList::Auto;
    let mut jobs = None;
    let mut short_body_to_rail = false;
    let mut verbose = false;

    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if let Some((option, value)) = arg.split_once('=') {
            match option {
                "--output" => output = Some(value.to_string()),
                "--output-dir" => output_dir = Some(value.to_string()),
                "--algorithm" => {
                    algorithm = value.to_string();
                    if !matches!(algorithm.as_str(), "ticer" | "merge") {
                        return Err(format!("invalid algorithm: {algorithm}"));
                    }
                }
                "--tau" => {
                    tau = value
                        .parse()
                        .map_err(|_| "--tau must be a number".to_string())?;
                }
                "--max-fill" => {
                    max_fill = value
                        .parse()
                        .map_err(|_| "--max-fill must be an integer".to_string())?;
                }
                "--r-threshold" => {
                    r_threshold = value
                        .parse()
                        .map_err(|_| "--r-threshold must be a number".to_string())?;
                }
                "--subckt" => subckt = Some(value.to_string()),
                "-j" | "--jobs" => jobs = Some(parse_jobs(value)?),
                "--power-ports" => power_ports = parse_port_list(value)?,
                "--ground-ports" => ground_ports = parse_port_list(value)?,
                _ => return Err(format!("unknown option: {option}")),
            }
            i += 1;
            continue;
        }

        match arg.as_str() {
            "-h" | "--help" => {
                println!("{}", usage());
                process::exit(0);
            }
            "-o" | "--output" => {
                i += 1;
                output = Some(take_value(&args, i, "--output")?);
            }
            "--output-dir" => {
                i += 1;
                output_dir = Some(take_value(&args, i, "--output-dir")?);
            }
            "-a" | "--algorithm" => {
                i += 1;
                algorithm = take_value(&args, i, "--algorithm")?;
                if !matches!(algorithm.as_str(), "ticer" | "merge") {
                    return Err(format!("invalid algorithm: {algorithm}"));
                }
            }
            "--tau" => {
                i += 1;
                tau = take_value(&args, i, "--tau")?
                    .parse()
                    .map_err(|_| "--tau must be a number".to_string())?;
            }
            "--max-fill" => {
                i += 1;
                max_fill = take_value(&args, i, "--max-fill")?
                    .parse()
                    .map_err(|_| "--max-fill must be an integer".to_string())?;
            }
            "--r-threshold" => {
                i += 1;
                r_threshold = take_value(&args, i, "--r-threshold")?
                    .parse()
                    .map_err(|_| "--r-threshold must be a number".to_string())?;
            }
            "--subckt" => {
                i += 1;
                subckt = Some(take_value(&args, i, "--subckt")?);
            }
            "-j" | "--jobs" => {
                i += 1;
                jobs = Some(parse_jobs(&take_value(&args, i, "--jobs")?)?);
            }
            "--power-ports" => {
                i += 1;
                power_ports = parse_port_list(&take_value(&args, i, "--power-ports")?)?;
            }
            "--ground-ports" => {
                i += 1;
                ground_ports = parse_port_list(&take_value(&args, i, "--ground-ports")?)?;
            }
            "--short-body-to-rail" => short_body_to_rail = true,
            "-v" | "--verbose" => verbose = true,
            value if value.starts_with('-') => return Err(format!("unknown option: {value}")),
            value => inputs.push(value.to_string()),
        }
        i += 1;
    }

    check_threshold("--tau", tau)?;
    check_threshold("--r-threshold", r_threshold)?;

    if inputs.is_empty() {
        return Err("missing input file".to_string());
    }
    match (&output, &output_dir) {
        (None, None) => return Err("missing required --output or --output-dir".to_string()),
        (Some(_), Some(_)) => {
            return Err("--output and --output-dir are mutually exclusive".to_string());
        }
        (Some(_), None) if inputs.len() > 1 => {
            return Err(format!(
                "--output takes a single file but {} inputs were given; use --output-dir",
                inputs.len()
            ));
        }
        _ => {}
    }

    Ok(Args {
        inputs,
        output,
        output_dir,
        algorithm,
        tau,
        max_fill,
        r_threshold,
        subckt,
        power_ports,
        ground_ports,
        jobs,
        short_body_to_rail,
        verbose,
    })
}

/// A NaN threshold silently disables every comparison it takes part in, and a
/// negative one can never match, so both are rejected rather than quietly
/// turning reduction off.
fn check_threshold(option: &str, value: f64) -> Result<(), String> {
    if value.is_nan() {
        return Err(format!("{option} must be a number"));
    }
    if value < 0.0 {
        return Err(format!("{option} must not be negative"));
    }
    Ok(())
}

fn take_value(args: &[String], index: usize, option: &str) -> Result<String, String> {
    args.get(index)
        .cloned()
        .ok_or_else(|| format!("{option} requires a value"))
}

/// Note the leading `\` and the absence of line continuations: a `\` at the end
/// of a line inside a Rust string literal eats the newline *and* the next
/// line's indentation, which silently flattens help text.
fn usage() -> String {
    "\
Usage: spice_subckt_rc_reduce <input.subckt>... (-o <file> | --output-dir <dir>) [options]

Reduces parasitic RC networks in SPICE .subckt models while preserving
behaviour at ports, device terminals and supply nets.

Options:
  -o, --output <FILE>       Output file (single input only)
      --output-dir <DIR>    Output directory, one file per input
  -a, --algorithm <NAME>    ticer or merge (default: ticer)
      --tau <VALUE>         TICER elimination threshold in seconds (default: 1e-14)
      --max-fill <N>        TICER max fill-in edges per elimination (default: 6)
      --r-threshold <R>     Merge: collapse resistors below this (default: 0, off)
      --power-ports <LIST>  auto or comma-separated port names (default: auto)
      --ground-ports <LIST> auto or comma-separated port names (default: auto)
      --subckt <NAME>       Reduce only the named subcircuit
      --short-body-to-rail  Tie FET bodies to their supply port (digital cells)
  -j, --jobs <N>            Subcircuits reduced in parallel (default: CPUs)
  -v, --verbose             Print reduction statistics
  -h, --help                Show this message"
        .to_string()
}

/// Worker threads for subcircuit reduction. Each worker holds a whole graph, so
/// this bounds peak memory as well as parallelism.
fn parse_jobs(value: &str) -> Result<usize, String> {
    match value.parse::<usize>() {
        Ok(jobs) if jobs >= 1 => Ok(jobs),
        _ => Err("--jobs must be a positive integer".to_string()),
    }
}

fn parse_port_list(value: &str) -> Result<PortList, String> {
    if value.eq_ignore_ascii_case("auto") {
        return Ok(PortList::Auto);
    }

    let ports: BTreeSet<String> = value
        .split(',')
        .map(str::trim)
        .filter(|port| !port.is_empty())
        .map(str::to_string)
        .collect();

    if ports.is_empty() {
        Err("port list must be 'auto' or comma-separated names".to_string())
    } else {
        Ok(PortList::Explicit(ports))
    }
}

fn join_ports(ports: &BTreeSet<String>) -> String {
    ports.iter().cloned().collect::<Vec<_>>().join(",")
}
