use rcreduce::graph::{RcElement, RcGraph};
use rcreduce::ticer::{compute_tau, reduce_ticer, reduce_ticer_with_pg_tau};
use std::collections::BTreeSet;

fn graph(ports: &[&str]) -> RcGraph {
    RcGraph::new(ports.iter().map(|port| (*port).to_string()).collect(), None)
}

fn approx(left: f64, right: f64) {
    assert!(
        (left - right).abs() <= right.abs().max(1.0) * 1e-9,
        "{left} != {right}"
    );
}

#[test]
fn computes_tau() {
    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::new("R1", "R", 100.0, "a", "n1"));
    g.add_element(RcElement::new("C1", "C", 1e-12, "n1", "0"));
    approx(compute_tau(&g, "n1"), 1e-10);

    let mut g = graph(&["a", "b", "c"]);
    g.add_element(RcElement::new("R1", "R", 100.0, "a", "n1"));
    g.add_element(RcElement::new("R2", "R", 100.0, "b", "n1"));
    g.add_element(RcElement::new("C1", "C", 2e-12, "n1", "0"));
    approx(compute_tau(&g, "n1"), 1e-10);

    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::new("R1", "R", 100.0, "a", "n1"));
    assert_eq!(compute_tau(&g, "n1"), f64::INFINITY);

    let mut g = graph(&["a"]);
    g.add_element(RcElement::new("C1", "C", 1e-12, "n1", "0"));
    g.ensure_node("n1");
    assert_eq!(compute_tau(&g, "n1"), f64::INFINITY);
}

#[test]
fn eliminates_degree_one_and_two_nodes() {
    let mut g = graph(&["a"]);
    g.add_element(RcElement::new("R1", "R", 100.0, "a", "n1"));
    g.add_element(RcElement::new("C1", "C", 1e-12, "n1", "0"));
    reduce_ticer(&mut g, 1e-6, 6);
    assert!(!g.nodes.contains("n1"));

    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::new("R1", "R", 100.0, "a", "n1"));
    g.add_element(RcElement::new("R2", "R", 200.0, "n1", "b"));
    g.add_element(RcElement::new("C1", "C", 1e-15, "n1", "0"));
    reduce_ticer(&mut g, 1e-6, 6);
    assert!(!g.nodes.contains("n1"));
    let resistors: Vec<_> = g
        .elements
        .values()
        .filter(|elem| elem.etype == "R")
        .collect();
    assert_eq!(resistors.len(), 1);
    approx(resistors[0].value, 300.0);
}

#[test]
fn eliminates_degree_three_y_to_delta() {
    let mut g = graph(&["p1", "p2", "p3"]);
    g.add_element(RcElement::new("R1", "R", 100.0, "p1", "center"));
    g.add_element(RcElement::new("R2", "R", 100.0, "p2", "center"));
    g.add_element(RcElement::new("R3", "R", 100.0, "p3", "center"));
    g.add_element(RcElement::new("C1", "C", 1e-15, "center", "0"));
    reduce_ticer(&mut g, 1.0, 6);
    assert!(!g.nodes.contains("center"));
    let resistors: Vec<_> = g
        .elements
        .values()
        .filter(|elem| elem.etype == "R")
        .collect();
    assert_eq!(resistors.len(), 3);
    for resistor in resistors {
        approx(resistor.value, 300.0);
    }
}

#[test]
fn threshold_and_ports_block_elimination() {
    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::new("R1", "R", 1e6, "a", "n1"));
    g.add_element(RcElement::new("C1", "C", 1e-6, "n1", "0"));
    reduce_ticer(&mut g, 0.5, 6);
    assert!(g.nodes.contains("n1"));

    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::new("R1", "R", 100.0, "a", "b"));
    g.add_element(RcElement::new("C1", "C", 1e-15, "a", "0"));
    reduce_ticer(&mut g, 1.0, 6);
    assert!(g.nodes.contains("a"));
    assert!(g.nodes.contains("b"));
}

#[test]
fn redistributes_capacitance() {
    let mut g = graph(&["a", "b"]);
    g.add_element(RcElement::new("R1", "R", 100.0, "a", "n1"));
    g.add_element(RcElement::new("R2", "R", 100.0, "n1", "b"));
    g.add_element(RcElement::new("C1", "C", 2e-12, "n1", "0"));
    reduce_ticer(&mut g, 1.0, 6);
    let total_cap: f64 = g
        .elements
        .values()
        .filter(|elem| elem.etype == "C")
        .map(|elem| elem.value)
        .sum();
    approx(total_cap, 2e-12);
}

#[test]
fn pg_tau_applies_to_power_ground_nodes() {
    let mut g = graph(&["VDD"]);
    g.ground_nodes.insert("VDD".to_string());
    g.add_element(RcElement::new("R1", "R", 1000.0, "VDD", "n_pg"));
    g.add_element(RcElement::new("C1", "C", 3e-15, "n_pg", "VDD"));
    reduce_ticer(&mut g, 1e-12, 6);
    assert!(g.nodes.contains("n_pg"));

    let mut g = graph(&["VDD"]);
    g.ground_nodes.insert("VDD".to_string());
    g.add_element(RcElement::new("R1", "R", 1000.0, "VDD", "n_pg"));
    g.add_element(RcElement::new("C1", "C", 3e-15, "n_pg", "VDD"));
    reduce_ticer_with_pg_tau(
        &mut g,
        1e-12,
        5e-12,
        &BTreeSet::from(["n_pg".to_string()]),
        6,
    );
    assert!(!g.nodes.contains("n_pg"));
}
