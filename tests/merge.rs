use rcreduce::graph::{RcElement, RcGraph, from_subcircuit};
use rcreduce::merge::reduce_merge;
use rcreduce::parser::parse_file;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn graph(ports: &[&str]) -> RcGraph {
    RcGraph::new(ports.iter().map(|port| (*port).to_string()).collect(), None)
}

fn testdata(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("testdata")
        .join(name)
}

fn approx(left: f64, right: f64) {
    assert!(
        (left - right).abs() <= right.abs().max(1.0) * 1e-9,
        "{left} != {right}"
    );
}

fn approx_rel(left: f64, right: f64, rel: f64) {
    assert!(
        (left - right).abs() <= right.abs() * rel,
        "{left} != {right}"
    );
}

#[test]
fn merges_parallel_resistors_and_capacitors() {
    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::new("R1", "R", 100.0, "a", "b"));
    g.add_element(RcElement::new("R2", "R", 100.0, "a", "b"));
    reduce_merge(&mut g, 0.0);
    let resistors: Vec<_> = g
        .elements
        .values()
        .filter(|elem| elem.etype == "R")
        .collect();
    assert_eq!(resistors.len(), 1);
    approx(resistors[0].value, 50.0);

    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::new("C1", "C", 1e-12, "a", "b"));
    g.add_element(RcElement::new("C2", "C", 2e-12, "a", "b"));
    reduce_merge(&mut g, 0.0);
    let caps: Vec<_> = g
        .elements
        .values()
        .filter(|elem| elem.etype == "C")
        .collect();
    assert_eq!(caps.len(), 1);
    approx(caps[0].value, 3e-12);
}

#[test]
fn merges_series_resistors_and_capacitors() {
    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::new("R1", "R", 100.0, "a", "n1"));
    g.add_element(RcElement::new("R2", "R", 200.0, "n1", "b"));
    reduce_merge(&mut g, 0.0);
    let resistors: Vec<_> = g
        .elements
        .values()
        .filter(|elem| elem.etype == "R")
        .collect();
    assert_eq!(resistors.len(), 1);
    approx(resistors[0].value, 300.0);
    assert!(!g.nodes.contains("n1"));

    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::new("C1", "C", 2e-12, "a", "n1"));
    g.add_element(RcElement::new("C2", "C", 2e-12, "n1", "b"));
    reduce_merge(&mut g, 0.0);
    let caps: Vec<_> = g
        .elements
        .values()
        .filter(|elem| elem.etype == "C")
        .collect();
    assert_eq!(caps.len(), 1);
    approx(caps[0].value, 1e-12);
}

#[test]
fn skips_disallowed_series_merges() {
    let mut g = graph(&["a", "b", "c"]);
    g.add_element(RcElement::new("R1", "R", 100.0, "a", "b"));
    g.add_element(RcElement::new("R2", "R", 200.0, "b", "c"));
    reduce_merge(&mut g, 0.0);
    assert_eq!(
        g.elements.values().filter(|elem| elem.etype == "R").count(),
        2
    );

    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::new("R1", "R", 100.0, "a", "n1"));
    g.add_element(RcElement::new("C1", "C", 1e-12, "n1", "b"));
    reduce_merge(&mut g, 0.0);
    assert_eq!(g.elements.len(), 2);
}

#[test]
fn merges_small_resistors() {
    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::new("R1", "R", 0.01, "a", "n1"));
    g.add_element(RcElement::new("R2", "R", 100.0, "n1", "b"));
    reduce_merge(&mut g, 0.1);
    assert!(!g.nodes.contains("n1"));
    let resistors: Vec<_> = g
        .elements
        .values()
        .filter(|elem| elem.etype == "R")
        .collect();
    assert_eq!(resistors.len(), 1);
    approx_rel(resistors[0].value, 100.0, 1e-2);

    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::new("R1", "R", 0.01, "a", "b"));
    reduce_merge(&mut g, 0.1);
    assert_eq!(g.elements.len(), 1);
}

#[test]
fn chain_reduces_to_one_resistor() {
    let mut g = graph(&["a", "e"]);
    g.add_element(RcElement::new("R1", "R", 10.0, "a", "b"));
    g.add_element(RcElement::new("R2", "R", 20.0, "b", "c"));
    g.add_element(RcElement::new("R3", "R", 30.0, "c", "d"));
    g.add_element(RcElement::new("R4", "R", 40.0, "d", "e"));
    reduce_merge(&mut g, 0.0);
    let resistors: Vec<_> = g
        .elements
        .values()
        .filter(|elem| elem.etype == "R")
        .collect();
    assert_eq!(resistors.len(), 1);
    approx(resistors[0].value, 100.0);
}

#[test]
fn rc_pi_parallel_merge() {
    let sf = parse_file(testdata("rc_pi.subckt")).unwrap();
    let mut g = from_subcircuit(&sf.subcircuits[0], None);
    reduce_merge(&mut g, 0.0);
    let resistors: Vec<_> = g
        .elements
        .values()
        .filter(|elem| elem.etype == "R")
        .collect();
    assert_eq!(resistors.len(), 1);
    approx(resistors[0].value, 500.0);
    assert_eq!(
        g.elements.values().filter(|elem| elem.etype == "C").count(),
        2
    );
}

#[test]
fn resistor_params_are_weighted() {
    let mut params1 = BTreeMap::new();
    params1.insert("TC1".to_string(), "0.001".to_string());
    params1.insert("TC2".to_string(), "0.0001".to_string());
    let mut params2 = BTreeMap::new();
    params2.insert("TC1".to_string(), "0.003".to_string());
    params2.insert("TC2".to_string(), "0.0001".to_string());

    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::with_model_params(
        "R1", "R", 100.0, "a", "b", "mod", params1,
    ));
    g.add_element(RcElement::with_model_params(
        "R2", "R", 100.0, "a", "b", "mod", params2,
    ));
    reduce_merge(&mut g, 0.0);
    let resistor = g.elements.values().find(|elem| elem.etype == "R").unwrap();
    assert_eq!(resistor.model, "mod");
    approx(resistor.params["TC1"].parse().unwrap(), 0.002);
    approx(resistor.params["TC2"].parse().unwrap(), 0.0001);

    let mut params1 = BTreeMap::new();
    params1.insert("TC2".to_string(), "0.0000006".to_string());
    let mut params2 = BTreeMap::new();
    params2.insert("TC2".to_string(), "0.0000006".to_string());
    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::with_model_params(
        "R1", "R", 100.0, "a", "b", "mod", params1,
    ));
    g.add_element(RcElement::with_model_params(
        "R2", "R", 100.0, "a", "b", "mod", params2,
    ));
    reduce_merge(&mut g, 0.0);
    let resistor = g.elements.values().find(|elem| elem.etype == "R").unwrap();
    assert_eq!(resistor.params["TC2"], "6e-07");

    let mut params1 = BTreeMap::new();
    params1.insert("TC1".to_string(), "0.001".to_string());
    let mut params2 = BTreeMap::new();
    params2.insert("TC1".to_string(), "0.003".to_string());
    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::with_model_params(
        "R1", "R", 100.0, "a", "n1", "mod", params1,
    ));
    g.add_element(RcElement::with_model_params(
        "R2", "R", 300.0, "n1", "b", "mod", params2,
    ));
    reduce_merge(&mut g, 0.0);
    let resistor = g.elements.values().find(|elem| elem.etype == "R").unwrap();
    approx(resistor.value, 400.0);
    approx(resistor.params["TC1"].parse().unwrap(), 0.0025);

    let mut params = BTreeMap::new();
    params.insert("TC1".to_string(), "0.001".to_string());
    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::with_model_params(
        "R1",
        "R",
        100.0,
        "a",
        "b",
        "mod_a",
        params.clone(),
    ));
    g.add_element(RcElement::with_model_params(
        "R2", "R", 100.0, "a", "b", "mod_b", params,
    ));
    reduce_merge(&mut g, 0.0);
    let resistor = g.elements.values().find(|elem| elem.etype == "R").unwrap();
    assert_eq!(resistor.model, "");
}

#[test]
fn merge_leaves_non_positive_resistances_alone() {
    // Series merge adds values straight through, so a negative input would
    // otherwise propagate into the merged element.
    let mut g = graph(&["A", "B"]);
    g.add_element(RcElement::new("Rneg", "R", -50.0, "A", "n1"));
    g.add_element(RcElement::new("Rpos", "R", 100.0, "n1", "B"));
    reduce_merge(&mut g, 0.0);
    assert!(g.nodes.contains("n1"));
    for elem in g.elements.values() {
        assert!(elem.value.is_finite());
    }

    // Parallel merge must not silently drop the non-positive branch either.
    let mut g = graph(&["A", "B"]);
    g.add_element(RcElement::new("Rz", "R", 0.0, "A", "B"));
    g.add_element(RcElement::new("Rp", "R", 10.0, "A", "B"));
    reduce_merge(&mut g, 0.0);
    assert_eq!(g.elements.len(), 2, "parallel merge should not fire");
}
