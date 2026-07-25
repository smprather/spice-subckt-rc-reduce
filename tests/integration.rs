use rcreduce::graph::{from_subcircuit, to_subcircuit};
use rcreduce::merge::reduce_merge;
use rcreduce::parser::{parse_file, write_file};
use rcreduce::ticer::reduce_ticer;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn testdata(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("testdata")
        .join(name)
}

fn temp_file(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "rcreduce-integration-{}-{name}",
        std::process::id()
    ))
}

#[test]
fn cli_accepts_argparse_compatible_forms() {
    let out = temp_file("cli-equals.subckt");
    let status = Command::new(env!("CARGO_BIN_EXE_spice_subckt_rc_reduce"))
        .arg(testdata("rc_pi.subckt"))
        .arg(format!("--output={}", out.display()))
        .arg("--algorithm=merge")
        .arg("--pg-tau=5e-12")
        .arg("--power-ports=VDD,AVDD")
        .arg("--ground-ports=VSS,AVSS")
        .status()
        .unwrap();
    assert!(status.success());
    assert!(out.exists());

    let out = temp_file("cli-negative.subckt");
    let status = Command::new(env!("CARGO_BIN_EXE_spice_subckt_rc_reduce"))
        .arg(testdata("rc_pi.subckt"))
        .arg("-o")
        .arg(&out)
        .arg("--tau")
        .arg("-1e-12")
        .status()
        .unwrap();
    assert!(status.success());
    assert!(out.exists());
}

#[test]
fn cli_defaults_power_and_ground_ports_to_auto() {
    let input = temp_file("cli-auto-input.subckt");
    let output = temp_file("cli-auto-output.subckt");
    fs::write(
        &input,
        ".SUBCKT cell VDD VSS IN OUT\n\
         Rvdd VDD vdd_int 1\n\
         Rvss VSS vss_int 1\n\
         Xmp OUT IN VDD vdd_int W=1U L=100N\n\
         Xmn OUT IN VSS vss_int W=1U L=100N\n\
         Cvdd IN VDD 1P\n\
         .ENDS cell\n",
    )
    .unwrap();

    let output_text = Command::new(env!("CARGO_BIN_EXE_spice_subckt_rc_reduce"))
        .arg(&input)
        .arg("-o")
        .arg(&output)
        .arg("-v")
        .output()
        .unwrap();
    assert!(output_text.status.success());
    let stdout = String::from_utf8(output_text.stdout).unwrap();
    assert!(stdout.contains("Auto P/G: VDD,VSS"));
    assert!(output.exists());
}

#[test]
fn merge_pipeline_writes_valid_spice() {
    for file in ["simple_rc_chain.subckt", "rc_pi.subckt"] {
        let mut sf = parse_file(testdata(file)).unwrap();
        let subckt = sf.subcircuits[0].clone();
        let original_ports: BTreeSet<_> = subckt.ports.iter().cloned().collect();
        let mut graph = from_subcircuit(&subckt, None);
        let n_before = graph.elements.len();
        reduce_merge(&mut graph, 0.0);
        if file == "rc_pi.subckt" {
            assert!(graph.elements.len() < n_before);
        }

        let result = to_subcircuit(&graph, &subckt);
        assert_eq!(
            result.ports.iter().cloned().collect::<BTreeSet<_>>(),
            original_ports
        );

        let out = temp_file(file);
        sf.subcircuits[0] = result;
        write_file(&sf, &out).unwrap();
        let sf2 = parse_file(out).unwrap();
        assert_eq!(sf2.subcircuits.len(), 1);
        assert_eq!(sf2.subcircuits[0].ports, subckt.ports);
    }
}

#[test]
fn merge_preserves_passthrough() {
    let mut sf = parse_file(testdata("passthrough.subckt")).unwrap();
    let subckt = sf.subcircuits[0].clone();
    let mut graph = from_subcircuit(&subckt, None);
    let n_passthrough = graph.passthrough_elements.len();
    reduce_merge(&mut graph, 0.0);

    let result = to_subcircuit(&graph, &subckt);
    let passthrough_lines: Vec<_> = result
        .elements
        .iter()
        .filter(|elem| elem.value.is_none())
        .map(|elem| elem.raw_line.as_str())
        .collect();
    assert_eq!(passthrough_lines.len(), n_passthrough);
    assert!(passthrough_lines.iter().any(|line| line.contains("M1")));

    let out = temp_file("passthrough-merge.subckt");
    sf.subcircuits[0] = result;
    write_file(&sf, &out).unwrap();
    let content = fs::read_to_string(out).unwrap();
    assert!(content.contains("M1"));
    assert!(content.contains("PMOS"));
}

#[test]
fn ticer_pipeline_writes_valid_spice() {
    let mut sf = parse_file(testdata("simple_rc_chain.subckt")).unwrap();
    let subckt = sf.subcircuits[0].clone();
    let original_ports: BTreeSet<_> = subckt.ports.iter().cloned().collect();
    let mut graph = from_subcircuit(&subckt, None);
    let n_before = graph.elements.len();
    reduce_ticer(&mut graph, 1e-6, 6);
    assert!(graph.elements.len() <= n_before);

    let result = to_subcircuit(&graph, &subckt);
    assert_eq!(
        result.ports.iter().cloned().collect::<BTreeSet<_>>(),
        original_ports
    );
    let out = temp_file("simple-ticer.subckt");
    sf.subcircuits[0] = result;
    write_file(&sf, &out).unwrap();
    let sf2 = parse_file(out).unwrap();
    assert_eq!(sf2.subcircuits[0].ports, subckt.ports);
}

#[test]
fn ticer_reduces_star_and_large_mesh() {
    let mut sf = parse_file(testdata("rc_star.subckt")).unwrap();
    let subckt = sf.subcircuits[0].clone();
    let mut graph = from_subcircuit(&subckt, None);
    reduce_ticer(&mut graph, 1.0, 6);
    assert!(!graph.nodes.contains("center"));
    assert!(graph.nodes.contains("p1"));
    assert!(graph.nodes.contains("p2"));
    assert!(graph.nodes.contains("p3"));

    let out = temp_file("star-ticer.subckt");
    sf.subcircuits[0] = to_subcircuit(&graph, &subckt);
    write_file(&sf, &out).unwrap();
    let sf2 = parse_file(out).unwrap();
    assert_eq!(sf2.subcircuits[0].ports, ["p1", "p2", "p3"]);

    let mut sf = parse_file(testdata("large_mesh.subckt")).unwrap();
    let subckt = sf.subcircuits[0].clone();
    let mut graph = from_subcircuit(&subckt, None);
    let n_before = graph.elements.len();
    reduce_ticer(&mut graph, 1e-6, 6);
    assert!(graph.elements.len() < n_before);

    let out = temp_file("large-ticer.subckt");
    sf.subcircuits[0] = to_subcircuit(&graph, &subckt);
    write_file(&sf, &out).unwrap();
    let sf2 = parse_file(out).unwrap();
    assert_eq!(sf2.subcircuits.len(), 1);
    assert_eq!(sf2.subcircuits[0].ports, subckt.ports);
}

#[test]
fn ticer_preserves_passthrough() {
    let mut sf = parse_file(testdata("passthrough.subckt")).unwrap();
    let subckt = sf.subcircuits[0].clone();
    let mut graph = from_subcircuit(&subckt, None);
    reduce_ticer(&mut graph, 1e-6, 6);

    let out = temp_file("passthrough-ticer.subckt");
    sf.subcircuits[0] = to_subcircuit(&graph, &subckt);
    write_file(&sf, &out).unwrap();
    let content = fs::read_to_string(out).unwrap();
    assert!(content.contains("M1"));
    assert!(content.contains("Xbuf"));
}

#[test]
fn ports_are_preserved() {
    for file in [
        "simple_rc_chain.subckt",
        "rc_pi.subckt",
        "rc_star.subckt",
        "passthrough.subckt",
        "large_mesh.subckt",
    ] {
        let sf = parse_file(testdata(file)).unwrap();
        let subckt = &sf.subcircuits[0];
        let original_ports: BTreeSet<_> = subckt.ports.iter().cloned().collect();
        let mut graph = from_subcircuit(subckt, None);
        reduce_ticer(&mut graph, 1e-6, 6);
        assert!(original_ports.is_subset(&graph.nodes));
    }

    for file in [
        "simple_rc_chain.subckt",
        "rc_pi.subckt",
        "rc_star.subckt",
        "passthrough.subckt",
    ] {
        let sf = parse_file(testdata(file)).unwrap();
        let subckt = &sf.subcircuits[0];
        let original_ports: BTreeSet<_> = subckt.ports.iter().cloned().collect();
        let mut graph = from_subcircuit(subckt, None);
        reduce_merge(&mut graph, 0.0);
        assert!(original_ports.is_subset(&graph.nodes));
    }
}
