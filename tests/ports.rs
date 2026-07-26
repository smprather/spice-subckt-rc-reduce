use rcreduce::parser::parse_file;
use rcreduce::ports::{detect_body_connected_ports, detect_resistor_shorted_nodes};
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

fn temp_file(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("rcreduce-ports-{}-{name}", std::process::id()))
}

#[test]
fn detects_ports_connected_to_fet_bodies_through_resistors() {
    let path = temp_file("body.subckt");
    fs::write(
        &path,
        ".SUBCKT cell VDD VSS IN OUT BULK\n\
         Rvdd VDD vdd_int 1\n\
         Rvss VSS vss_int 1\n\
         Cbulk BULK vdd_int 1P\n\
         Xmp OUT IN VDD vdd_int pmos W=1U L=100N\n\
         Xmn OUT IN VSS vss_int nmos W=1U L=100N\n\
         .ENDS cell\n",
    )
    .unwrap();

    let sf = parse_file(path).unwrap();
    let detected = detect_body_connected_ports(&sf.subcircuits[0]);
    assert!(detected.contains("VDD"));
    assert!(detected.contains("VSS"));
    assert!(!detected.contains("BULK"));
    assert!(!detected.contains("IN"));
    assert!(!detected.contains("OUT"));
}

#[test]
fn detects_raw_m_body_ports() {
    let path = temp_file("m-body.subckt");
    fs::write(
        &path,
        ".SUBCKT cell VDD IN OUT\n\
         Rbody VDD b1 1\n\
         M1 OUT IN VDD b1 PMOS W=1U L=100N\n\
         .ENDS cell\n",
    )
    .unwrap();

    let sf = parse_file(path).unwrap();
    let detected = detect_body_connected_ports(&sf.subcircuits[0]);
    assert_eq!(detected, ["VDD".to_string()].into_iter().collect());
}

#[test]
fn ignores_three_port_x_instance_with_model_and_params() {
    let path = temp_file("three-port-x.subckt");
    fs::write(
        &path,
        ".SUBCKT cell A B C\n\
         RA A a1 1\n\
         XU1 a1 B C INV M=1\n\
         .ENDS cell\n",
    )
    .unwrap();

    let sf = parse_file(path).unwrap();
    let detected = detect_body_connected_ports(&sf.subcircuits[0]);
    assert!(detected.is_empty());
}

#[test]
fn detects_nodes_resistor_shorted_to_selected_ports() {
    let path = temp_file("shorted-nodes.subckt");
    fs::write(
        &path,
        ".SUBCKT cell VDD IN OUT\n\
         Rvdd VDD vdd_1 1\n\
         Rvdd2 vdd_1 vdd_2 1\n\
         Cvdd vdd_2 IN 1P\n\
         Rout OUT out_1 1\n\
         .ENDS cell\n",
    )
    .unwrap();

    let sf = parse_file(path).unwrap();
    let selected = BTreeSet::from(["VDD".to_string()]);
    let nodes = detect_resistor_shorted_nodes(&sf.subcircuits[0], &selected);
    assert!(nodes.contains("VDD"));
    assert!(nodes.contains("vdd_1"));
    assert!(nodes.contains("vdd_2"));
    assert!(!nodes.contains("IN"));
    assert!(!nodes.contains("OUT"));
    assert!(!nodes.contains("out_1"));
}
