use rcreduce::graph::{from_subcircuit, to_subcircuit};
use rcreduce::merge::reduce_merge;
use rcreduce::parser::{parse_file, write_file};
use rcreduce::ports::{detect_body_connected_ports, detect_resistor_shorted_nodes};
use rcreduce::ticer::reduce_ticer_with_pg_tau;
use std::collections::BTreeSet;
use std::env;
use std::process;

#[derive(Debug)]
struct Args {
    input: String,
    output: String,
    algorithm: String,
    tau: f64,
    pg_tau: f64,
    max_fill: usize,
    r_threshold: f64,
    subckt: Option<String>,
    power_ports: PortList,
    ground_ports: PortList,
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
    let mut spice_file = parse_file(&args.input)?;
    if spice_file.subcircuits.is_empty() {
        return Err("No subcircuits found in input file.".to_string());
    }

    for subckt in spice_file.subcircuits.iter_mut() {
        if args
            .subckt
            .as_ref()
            .is_some_and(|target| target != &subckt.name)
        {
            continue;
        }

        let auto_ports = detect_body_connected_ports(subckt);
        let mut ground_names = BTreeSet::new();
        ground_names.extend(args.power_ports.resolve(&auto_ports));
        ground_names.extend(args.ground_ports.resolve(&auto_ports));
        let pg_nodes = detect_resistor_shorted_nodes(subckt, &ground_names);

        let mut graph = from_subcircuit(subckt, Some(ground_names));
        let n_nodes_before = graph.nodes.len();
        let n_elems_before = graph.elements.len();

        match args.algorithm.as_str() {
            "ticer" => reduce_ticer_with_pg_tau(
                &mut graph,
                args.tau,
                args.pg_tau,
                &pg_nodes,
                args.max_fill,
            ),
            "merge" => reduce_merge(&mut graph, args.r_threshold),
            _ => return Err(format!("invalid algorithm: {}", args.algorithm)),
        }

        let n_nodes_after = graph.nodes.len();
        let n_elems_after = graph.elements.len();

        if args.verbose {
            println!("Subcircuit: {}", subckt.name);
            if !auto_ports.is_empty() {
                println!("  Auto P/G: {}", join_ports(&auto_ports));
            }
            println!("  Nodes:    {n_nodes_before} -> {n_nodes_after}");
            println!("  Elements: {n_elems_before} -> {n_elems_after}");
        }

        let reduced = to_subcircuit(&graph, subckt);
        subckt.elements = reduced.elements;
    }

    write_file(&spice_file, &args.output)?;

    if args.verbose {
        println!("Output written to {}", args.output);
    }

    Ok(())
}

fn parse_args(args: Vec<String>) -> Result<Args, String> {
    let mut input = None;
    let mut output = None;
    let mut algorithm = "ticer".to_string();
    let mut tau = 1e-12;
    let mut pg_tau = 5e-12;
    let mut max_fill = 6usize;
    let mut r_threshold = 0.0;
    let mut subckt = None;
    let mut power_ports = PortList::Auto;
    let mut ground_ports = PortList::Auto;
    let mut verbose = false;

    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if let Some((option, value)) = arg.split_once('=') {
            match option {
                "--output" => output = Some(value.to_string()),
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
                "--pg-tau" => {
                    pg_tau = value
                        .parse()
                        .map_err(|_| "--pg-tau must be a number".to_string())?;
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
            "--pg-tau" => {
                i += 1;
                pg_tau = take_value(&args, i, "--pg-tau")?
                    .parse()
                    .map_err(|_| "--pg-tau must be a number".to_string())?;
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
            "--power-ports" => {
                i += 1;
                power_ports = parse_port_list(&take_value(&args, i, "--power-ports")?)?;
            }
            "--ground-ports" => {
                i += 1;
                ground_ports = parse_port_list(&take_value(&args, i, "--ground-ports")?)?;
            }
            "-v" | "--verbose" => verbose = true,
            value if value.starts_with('-') => return Err(format!("unknown option: {value}")),
            value => {
                if input.is_some() {
                    return Err(format!("unexpected argument: {value}"));
                }
                input = Some(value.to_string());
            }
        }
        i += 1;
    }

    Ok(Args {
        input: input.ok_or_else(|| "missing input file".to_string())?,
        output: output.ok_or_else(|| "missing required --output".to_string())?,
        algorithm,
        tau,
        pg_tau,
        max_fill,
        r_threshold,
        subckt,
        power_ports,
        ground_ports,
        verbose,
    })
}

fn take_value(args: &[String], index: usize, option: &str) -> Result<String, String> {
    args.get(index)
        .cloned()
        .ok_or_else(|| format!("{option} requires a value"))
}

fn usage() -> String {
    "Usage: spice_subckt_rc_reduce <input.subckt> -o <output.subckt> [options]\n\
         Options:\n\
           -o, --output <FILE>       Output file (required)\n\
           -a, --algorithm <NAME>    ticer or merge (default: ticer)\n\
               --tau <VALUE>         TICER threshold (default: 1e-12)\n\
               --pg-tau <VALUE>      TICER threshold for power/ground nets (default: 5e-12)\n\
               --max-fill <N>        TICER max fill-in edges (default: 6)\n\
               --r-threshold <R>     Merge small resistor threshold (default: 0)\n\
               --power-ports <LIST>  auto or comma-separated port names (default: auto)\n\
               --ground-ports <LIST> auto or comma-separated port names (default: auto)\n\
               --subckt <NAME>       Target one subcircuit\n\
           -v, --verbose             Print reduction statistics"
        .to_string()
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
