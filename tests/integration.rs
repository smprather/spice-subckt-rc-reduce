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
    let status = Command::new(env!("CARGO_BIN_EXE_spice-subckt-rc-reduce"))
        .arg(testdata("rc_pi.subckt"))
        .arg(format!("--output={}", out.display()))
        .arg("--algorithm=merge")
        .arg("--tau=5e-12")
        .arg("--power-ports=VDD,AVDD")
        .arg("--ground-ports=VSS,AVSS")
        .status()
        .unwrap();
    assert!(status.success());
    assert!(out.exists());

    // A value starting with '-' is consumed as the option's value, not
    // mistaken for another option. Negative thresholds are then rejected on
    // their own merits, which is what the error text confirms.
    let out = temp_file("cli-negative.subckt");
    let result = Command::new(env!("CARGO_BIN_EXE_spice-subckt-rc-reduce"))
        .arg(testdata("rc_pi.subckt"))
        .arg("-o")
        .arg(&out)
        .arg("--tau")
        .arg("-1e-12")
        .output()
        .unwrap();
    assert!(!result.status.success());
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert!(stderr.contains("--tau must not be negative"), "{stderr}");
}

#[test]
fn cli_rejects_non_numeric_thresholds() {
    let out = temp_file("cli-nan.subckt");
    let result = Command::new(env!("CARGO_BIN_EXE_spice-subckt-rc-reduce"))
        .arg(testdata("rc_pi.subckt"))
        .arg("-o")
        .arg(&out)
        .arg("--tau")
        .arg("nan")
        .output()
        .unwrap();
    assert!(!result.status.success());
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert!(stderr.contains("--tau must be a number"), "{stderr}");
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
         Xmp OUT IN VDD vdd_int pmos W=1U L=100N\n\
         Xmn OUT IN VSS vss_int nmos W=1U L=100N\n\
         Cvdd IN VDD 1P\n\
         .ENDS cell\n",
    )
    .unwrap();

    let output_text = Command::new(env!("CARGO_BIN_EXE_spice-subckt-rc-reduce"))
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

/// Runs the binary over `netlist` and returns the reduced text.
fn reduce_text(name: &str, netlist: &str, extra: &[&str]) -> String {
    let input = temp_file(&format!("{name}-in.subckt"));
    let output = temp_file(&format!("{name}-out.subckt"));
    fs::write(&input, netlist).unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_spice-subckt-rc-reduce"))
        .arg(&input)
        .arg("-o")
        .arg(&output)
        .args(extra)
        .status()
        .unwrap();
    assert!(status.success());
    fs::read_to_string(output).unwrap()
}

#[test]
fn cli_protects_ground_without_detectable_supply_ports() {
    // No transistors means no auto-detected supplies, but net 0 must still be
    // treated as ground rather than as an ordinary eliminable node.
    let text = reduce_text(
        "ground",
        ".SUBCKT amp in out\n\
         R1 in n1 100\n\
         C1 n1 0 1f\n\
         R2 n1 out 100\n\
         Rsub 0 sub 1\n\
         Csub sub 0 1f\n\
         .ENDS amp\n",
        &[],
    );

    for line in text.lines().filter(|l| l.starts_with(['R', 'C'])) {
        let nodes: Vec<&str> = line.split_whitespace().skip(1).take(2).collect();
        assert_ne!(nodes[0], nodes[1], "self loop in output: {line}");
    }
}

#[test]
fn cli_keeps_nodes_used_by_a_transmission_line() {
    let text = reduce_text(
        "tline",
        ".SUBCKT amp in out\n\
         R1 in n1 100\n\
         C1 n1 0 1f\n\
         R2 n1 out 100\n\
         T1 n1 0 nt 0 Z0=50 TD=1n\n\
         .ENDS amp\n",
        &[],
    );

    assert!(text.contains("T1 n1 0 nt 0"));
    let referenced_elsewhere = text
        .lines()
        .filter(|l| l.starts_with(['R', 'C']))
        .any(|l| l.split_whitespace().skip(1).take(2).any(|n| n == "n1"));
    assert!(referenced_elsewhere, "n1 was eliminated:\n{text}");
}

#[test]
fn cli_preserves_comments_and_original_element_order() {
    let text = reduce_text(
        "order",
        ".SUBCKT amp in out\n\
         * mid node commentary\n\
         R1 in n1 100\n\
         C1 n1 0 1p\n\
         R2 n1 out 100\n\
         .ENDS amp\n",
        &[],
    );

    assert!(text.contains("* mid node commentary"));
    let r1 = text.find("R1 ").expect("R1 kept");
    let c1 = text.find("C1 ").expect("C1 kept");
    let r2 = text.find("R2 ").expect("R2 kept");
    assert!(r1 < c1 && c1 < r2, "element order churned:\n{text}");
}

#[test]
fn cli_reports_an_unreadable_rc_value() {
    let input = temp_file("badvalue-in.subckt");
    let output = temp_file("badvalue-out.subckt");
    fs::write(
        &input,
        ".SUBCKT amp in out\nR1 in n1 {expr}\nR2 n1 out 100\n.ENDS amp\n",
    )
    .unwrap();

    let result = Command::new(env!("CARGO_BIN_EXE_spice-subckt-rc-reduce"))
        .arg(&input)
        .arg("-o")
        .arg(&output)
        .output()
        .unwrap();
    assert!(result.status.success());
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert!(stderr.contains("R1"), "{stderr}");
}

#[test]
fn parallel_reduction_matches_sequential_byte_for_byte() {
    // Subcircuits share no state, so worker count must not change the result.
    let mut netlist = String::new();
    for cell in 0..8 {
        netlist.push_str(&format!(".SUBCKT cell{cell} in out\n"));
        let mut prev = "in".to_string();
        for seg in 0..40 {
            netlist.push_str(&format!("R{seg} {prev} n{seg} {}\n", 10 + seg));
            netlist.push_str(&format!("C{seg} n{seg} 0 1f\n"));
            prev = format!("n{seg}");
        }
        netlist.push_str(&format!("Rend {prev} out 10\n.ENDS cell{cell}\n"));
    }

    let input = temp_file("jobs-in.subckt");
    fs::write(&input, &netlist).unwrap();

    let mut outputs = Vec::new();
    for jobs in ["1", "2", "8"] {
        let output = temp_file(&format!("jobs-{jobs}.subckt"));
        let result = Command::new(env!("CARGO_BIN_EXE_spice-subckt-rc-reduce"))
            .arg(&input)
            .arg("-o")
            .arg(&output)
            .arg("--jobs")
            .arg(jobs)
            .arg("--tau")
            .arg("1e-9")
            .output()
            .unwrap();
        assert!(result.status.success());
        outputs.push(fs::read_to_string(&output).unwrap());
    }

    assert_eq!(outputs[0], outputs[1]);
    assert_eq!(outputs[0], outputs[2]);
    assert!(outputs[0].matches(".SUBCKT").count() == 8);
}

#[test]
fn cli_rejects_a_zero_job_count() {
    let result = Command::new(env!("CARGO_BIN_EXE_spice-subckt-rc-reduce"))
        .arg(testdata("rc_pi.subckt"))
        .arg("-o")
        .arg(temp_file("jobs-zero.subckt"))
        .arg("--jobs=0")
        .output()
        .unwrap();
    assert!(!result.status.success());
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert!(
        stderr.contains("--jobs must be a positive integer"),
        "{stderr}"
    );
}

fn cell_netlist(prefix: &str, cells: usize) -> String {
    let mut text = String::new();
    for cell in 0..cells {
        text.push_str(&format!(".SUBCKT {prefix}_{cell} A Y VDD VSS\n"));
        let mut prev = "A".to_string();
        for seg in 0..10 {
            text.push_str(&format!("R{seg} {prev} n{seg} {}\n", 5 + seg));
            text.push_str(&format!("C{seg} n{seg} VSS 0.4f\n"));
            prev = format!("n{seg}");
        }
        text.push_str(&format!("Rend {prev} Y 5\n"));
        text.push_str("XM1 Y A VDD VDD pch_mac W=1U L=30N\n");
        text.push_str(&format!(".ENDS {prefix}_{cell}\n"));
    }
    text
}

#[test]
fn reduces_many_files_in_one_invocation() {
    let dir = temp_file("batch-in");
    let out = temp_file("batch-out");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&dir).unwrap();

    for file in 0..4 {
        fs::write(
            dir.join(format!("lib{file}.subckt")),
            cell_netlist(&format!("c{file}"), 5),
        )
        .unwrap();
    }

    let inputs: Vec<_> = (0..4).map(|f| dir.join(format!("lib{f}.subckt"))).collect();
    let result = Command::new(env!("CARGO_BIN_EXE_spice-subckt-rc-reduce"))
        .args(&inputs)
        .arg("--output-dir")
        .arg(&out)
        .arg("--tau")
        .arg("1e-11")
        .output()
        .unwrap();
    assert!(result.status.success());

    for file in 0..4 {
        let text = fs::read_to_string(out.join(format!("lib{file}.subckt"))).unwrap();
        assert_eq!(text.matches(".SUBCKT").count(), 5);
        assert!(text.contains("XM1"));
    }
}

#[test]
fn a_bad_file_does_not_abandon_the_rest_of_the_batch() {
    let dir = temp_file("batch-mixed-in");
    let out = temp_file("batch-mixed-out");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("good.subckt"), cell_netlist("g", 2)).unwrap();
    fs::write(dir.join("bad.subckt"), "not a netlist\n").unwrap();

    let result = Command::new(env!("CARGO_BIN_EXE_spice-subckt-rc-reduce"))
        .arg(dir.join("bad.subckt"))
        .arg(dir.join("good.subckt"))
        .arg("--output-dir")
        .arg(&out)
        .output()
        .unwrap();

    assert!(!result.status.success(), "batch with a bad file must fail");
    assert!(out.join("good.subckt").exists(), "good file still written");
}

#[test]
fn refuses_to_overwrite_inputs_and_mixed_output_flags() {
    let dir = temp_file("batch-guard-in");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let input = dir.join("cell.subckt");
    fs::write(&input, cell_netlist("g", 1)).unwrap();

    let overwrite = Command::new(env!("CARGO_BIN_EXE_spice-subckt-rc-reduce"))
        .arg(&input)
        .arg("--output-dir")
        .arg(&dir)
        .output()
        .unwrap();
    assert!(!overwrite.status.success());
    assert!(
        String::from_utf8_lossy(&overwrite.stderr).contains("would overwrite the input"),
        "{}",
        String::from_utf8_lossy(&overwrite.stderr)
    );

    let both = Command::new(env!("CARGO_BIN_EXE_spice-subckt-rc-reduce"))
        .arg(&input)
        .arg("-o")
        .arg(temp_file("guard.subckt"))
        .arg("--output-dir")
        .arg(temp_file("guard-dir"))
        .output()
        .unwrap();
    assert!(!both.status.success());

    let many_with_single_output = Command::new(env!("CARGO_BIN_EXE_spice-subckt-rc-reduce"))
        .arg(&input)
        .arg(&input)
        .arg("-o")
        .arg(temp_file("guard2.subckt"))
        .output()
        .unwrap();
    assert!(!many_with_single_output.status.success());
    assert!(
        String::from_utf8_lossy(&many_with_single_output.stderr).contains("--output-dir"),
        "error should point at --output-dir"
    );
}

#[test]
fn short_body_to_rail_frees_body_nodes_without_changing_port_loading() {
    let netlist = ".SUBCKT cell A Y VPWR VGND VPB VNB\n\
         Rp VPB VPB.t1 900\n\
         Rp2 VPB.t1 VPB.t2 900\n\
         Rn VNB VNB.t1 700\n\
         Ra A A.t1 40\n\
         Cy Y VNB.t1 2f\n\
         Cb VPB.t2 VNB 1f\n\
         XMP Y A.t1 VPWR VPB.t2 pfet W=1U L=15N\n\
         XMN Y A.t1 VGND VNB.t1 nfet W=0.6U L=15N\n\
         .ENDS cell\n";

    let plain = reduce_text("bodyplain", netlist, &["--tau", "1e-9"]);
    let shorted = reduce_text(
        "bodyshort",
        netlist,
        &["--tau", "1e-9", "--short-body-to-rail"],
    );

    // Bodies now name the ports directly.
    assert!(shorted.contains("VPWR VPB pfet"), "{shorted}");
    assert!(shorted.contains("VGND VNB nfet"), "{shorted}");
    // And the well tap nodes they were pinning are gone.
    assert!(!shorted.contains("VPB.t2"), "{shorted}");

    let count = |t: &str, p: &str| t.lines().filter(|l| l.starts_with(p)).count();
    assert!(
        count(&shorted, "R") + count(&shorted, "C") <= count(&plain, "R") + count(&plain, "C"),
        "body shorting should not add elements\nplain:\n{plain}\nshorted:\n{shorted}"
    );
    // Both FETs survive intact.
    assert_eq!(count(&shorted, "X"), 2);
}

#[test]
fn no_negative_passive_ever_reaches_the_output() {
    let input = temp_file("neg-in.subckt");
    let output = temp_file("neg-out.subckt");
    fs::write(
        &input,
        ".SUBCKT cell A B\n\
         R1 A n1 -250\n\
         R2 n1 n2 100\n\
         C1 n1 0 -3f\n\
         C2 n2 0 1f\n\
         R3 n2 B 50\n\
         Cc A B -0.5f\n\
         .ENDS cell\n",
    )
    .unwrap();

    let result = Command::new(env!("CARGO_BIN_EXE_spice-subckt-rc-reduce"))
        .arg(&input)
        .arg("-o")
        .arg(&output)
        .arg("--tau")
        .arg("1e-9")
        .output()
        .unwrap();
    assert!(result.status.success());

    let stderr = String::from_utf8(result.stderr).unwrap();
    assert!(stderr.contains("NEGATIVE VALUES REWRITTEN"), "{stderr}");
    assert!(stderr.contains("R1"), "{stderr}");

    for line in fs::read_to_string(&output).unwrap().lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() >= 4 && matches!(&fields[0][..1], "R" | "C") {
            assert!(
                !fields[3].starts_with('-'),
                "negative passive reached the output: {line}"
            );
        }
    }
}
