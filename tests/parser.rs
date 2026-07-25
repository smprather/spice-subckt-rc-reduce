use rcreduce::parser::{extract_rc_info, parse_file, write_file};
use std::fs;
use std::path::PathBuf;

fn testdata(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("testdata")
        .join(name)
}

fn temp_file(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("rcreduce-{}-{name}", std::process::id()))
}

fn approx(left: f64, right: f64) {
    assert!((left - right).abs() <= right.abs().max(1.0) * 1e-9);
}

#[test]
fn parses_subckt_files() {
    let sf = parse_file(testdata("simple_rc_chain.subckt")).unwrap();
    assert_eq!(sf.subcircuits.len(), 1);
    let subckt = &sf.subcircuits[0];
    assert_eq!(subckt.name, "simple_rc_chain");
    assert_eq!(subckt.ports, ["port1", "port2"]);
    assert_eq!(subckt.elements.len(), 5);
    assert_eq!(
        subckt
            .elements
            .iter()
            .map(|elem| elem.element_type.as_str())
            .collect::<Vec<_>>(),
        ["R", "C", "R", "C", "R"]
    );
    assert_eq!(subckt.elements[0].name, "R1");
    approx(subckt.elements[0].value.unwrap(), 100.0);
    assert_eq!(subckt.elements[0].nodes, ["port1", "n1"]);

    let sf = parse_file(testdata("rc_pi.subckt")).unwrap();
    assert_eq!(sf.subcircuits[0].name, "rc_pi");
    assert_eq!(sf.subcircuits[0].ports, ["in", "out"]);
    assert_eq!(sf.subcircuits[0].elements.len(), 5);

    let sf = parse_file(testdata("rc_star.subckt")).unwrap();
    assert_eq!(sf.subcircuits[0].ports, ["p1", "p2", "p3"]);
    assert_eq!(sf.subcircuits[0].elements.len(), 4);

    let sf = parse_file(testdata("large_mesh.subckt")).unwrap();
    assert_eq!(sf.subcircuits[0].name, "large_mesh");
    assert_eq!(sf.subcircuits[0].ports.len(), 4);
    assert!(sf.subcircuits[0].elements.len() > 100);
}

#[test]
fn parses_passthrough_elements() {
    let sf = parse_file(testdata("passthrough.subckt")).unwrap();
    let subckt = &sf.subcircuits[0];
    assert_eq!(subckt.elements.len(), 7);
    assert_eq!(subckt.elements[0].element_type, "M");
    assert!(subckt.elements[0].value.is_none());
}

#[test]
fn parses_four_port_x_instance_as_fet_nodes() {
    let path = temp_file("x-fet.subckt");
    fs::write(
        &path,
        ".SUBCKT cell d g s b\n\
         X1 d g s b W=1U L=100N\n\
         .ENDS cell\n",
    )
    .unwrap();

    let sf = parse_file(path).unwrap();
    assert_eq!(sf.subcircuits[0].elements[0].nodes, ["d", "g", "s", "b"]);
}

#[test]
fn keeps_three_port_x_instance_model_out_of_nodes() {
    let path = temp_file("x-subckt.subckt");
    fs::write(
        &path,
        ".SUBCKT cell a b c\n\
         XU1 a b c INV M=1\n\
         .ENDS cell\n",
    )
    .unwrap();

    let sf = parse_file(path).unwrap();
    assert_eq!(sf.subcircuits[0].elements[0].nodes, ["a", "b", "c"]);
}

#[test]
fn extracts_model_param_format() {
    let tokens = [
        "R6",
        "n1",
        "n2",
        "res_mod",
        "R=1125.3",
        "TC1=0.0001",
        "TC2=0.0000006",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect::<Vec<_>>();
    let info = extract_rc_info("R", &tokens).unwrap();
    approx(info.value, 1125.3);
    assert_eq!(info.model, "res_mod");
    assert_eq!(info.params["TC1"], "0.0001");
    assert_eq!(info.params["TC2"], "0.0000006");

    let tokens = ["C1", "n1", "n2", "cap_mod", "C=2.5P"]
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    let info = extract_rc_info("C", &tokens).unwrap();
    approx(info.value, 2.5e-12);
    assert_eq!(info.model, "cap_mod");

    let tokens = ["R1", "n1", "n2", "100"]
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    let info = extract_rc_info("R", &tokens).unwrap();
    approx(info.value, 100.0);
    assert_eq!(info.model, "");

    let tokens = ["R1", "n1", "n2", "100", "TC1=0.001"]
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    let info = extract_rc_info("R", &tokens).unwrap();
    approx(info.value, 100.0);
    assert_eq!(info.params["TC1"], "0.001");

    let tokens = ["R1", "n1", "n2", "res_mod", "TC1=0.0001"]
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    assert!(extract_rc_info("R", &tokens).is_none());
}

#[test]
fn parses_and_writes_model_param_file() {
    let path = temp_file("model_rc.subckt");
    fs::write(
        &path,
        ".SUBCKT test_model a b\n\
         R1 a n1 res_mod R=500 TC1=0.001\n\
         C1 n1 0 cap_mod C=10P\n\
         R2 n1 b 200\n\
         .ENDS test_model\n",
    )
    .unwrap();

    let sf = parse_file(&path).unwrap();
    let subckt = &sf.subcircuits[0];
    assert_eq!(subckt.elements.len(), 3);
    approx(subckt.elements[0].value.unwrap(), 500.0);
    assert_eq!(subckt.elements[0].model, "res_mod");
    assert_eq!(subckt.elements[0].params["TC1"], "0.001");
    approx(subckt.elements[1].value.unwrap(), 10e-12);
    assert_eq!(subckt.elements[1].model, "cap_mod");
    assert_eq!(subckt.elements[2].model, "");
}

#[test]
fn writes_roundtrip() {
    let sf = parse_file(testdata("simple_rc_chain.subckt")).unwrap();
    let out = temp_file("roundtrip.subckt");
    write_file(&sf, &out).unwrap();

    let sf2 = parse_file(out).unwrap();
    assert_eq!(sf2.subcircuits.len(), 1);
    assert_eq!(sf2.subcircuits[0].name, "simple_rc_chain");
    assert_eq!(sf2.subcircuits[0].ports, ["port1", "port2"]);
    assert_eq!(sf2.subcircuits[0].elements.len(), 5);
}

#[test]
fn passthrough_roundtrip() {
    let sf = parse_file(testdata("passthrough.subckt")).unwrap();
    let out = temp_file("passthrough.subckt");
    write_file(&sf, &out).unwrap();

    let sf2 = parse_file(out).unwrap();
    let subckt = &sf2.subcircuits[0];
    assert_eq!(subckt.ports, ["VDD", "VSS", "IN", "OUT"]);
    assert_eq!(subckt.elements[0].element_type, "M");
    assert!(subckt.elements[0].raw_line.contains("PMOS"));
}
