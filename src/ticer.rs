use crate::graph::{RcElement, RcGraph, merge_params};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

/// Called once per node up front and again for every neighbour of each
/// eliminated node, so it reads borrowed elements rather than cloning them.
pub fn compute_tau(graph: &RcGraph, node: &str) -> f64 {
    let mut c_node = 0.0;
    let mut g_sum = 0.0;
    let mut has_resistor = false;

    for elem in graph.iter_elements_at(node) {
        match elem.etype.as_str() {
            "C" => c_node += elem.value,
            "R" => {
                has_resistor = true;
                if elem.value > 0.0 {
                    g_sum += 1.0 / elem.value;
                }
            }
            _ => {}
        }
    }

    if !has_resistor || c_node <= 0.0 || g_sum <= 0.0 {
        return f64::INFINITY;
    }

    (1.0 / g_sum) * c_node
}

pub fn reduce_ticer(graph: &mut RcGraph, tau_threshold: f64, max_fill: usize) {
    reduce_ticer_with_pg_tau(
        graph,
        tau_threshold,
        tau_threshold,
        &BTreeSet::new(),
        max_fill,
    );
}

pub fn reduce_ticer_with_pg_tau(
    graph: &mut RcGraph,
    tau_threshold: f64,
    pg_tau_threshold: f64,
    pg_nodes: &BTreeSet<String>,
    max_fill: usize,
) {
    let mut heap = BinaryHeap::new();
    let mut counter = 0usize;
    let mut node_version: BTreeMap<String, usize> = BTreeMap::new();
    let max_threshold = tau_threshold.max(pg_tau_threshold);

    for node in graph.nodes.iter() {
        if !graph.is_internal(node) {
            continue;
        }
        let tau = compute_tau(graph, node);
        node_version.insert(node.clone(), counter);
        heap.push(HeapEntry {
            tau,
            counter,
            node: node.clone(),
        });
        counter += 1;
    }

    while let Some(entry) = heap.pop() {
        if !graph.nodes.contains(&entry.node) {
            continue;
        }
        if node_version.get(&entry.node) != Some(&entry.counter) {
            continue;
        }
        if !graph.is_internal(&entry.node) {
            continue;
        }
        if entry.tau >= max_threshold {
            break;
        }
        let node_threshold = if pg_nodes.contains(&entry.node) {
            pg_tau_threshold
        } else {
            tau_threshold
        };
        if entry.tau >= node_threshold {
            continue;
        }

        let affected = graph.neighbors(&entry.node);
        if !eliminate_node(graph, &entry.node, max_fill) {
            continue;
        }

        for neighbor in affected {
            if !graph.nodes.contains(&neighbor) || !graph.is_internal(&neighbor) {
                continue;
            }
            let tau = compute_tau(graph, &neighbor);
            node_version.insert(neighbor.clone(), counter);
            heap.push(HeapEntry {
                tau,
                counter,
                node: neighbor,
            });
            counter += 1;
        }
    }
}

/// One resistive branch out of the node being eliminated: the total conductance
/// toward a neighbor plus the resistors that make it up, so model names and
/// temperature coefficients can be carried into the replacement elements.
#[derive(Default)]
struct Branch {
    conductance: f64,
    resistors: Vec<RcElement>,
}

fn eliminate_node(graph: &mut RcGraph, node: &str, max_fill: usize) -> bool {
    let resistors = graph.resistors_at(node);
    let caps = graph.capacitors_at(node);

    let mut branches: BTreeMap<String, Branch> = BTreeMap::new();
    for resistor in &resistors {
        let other = if resistor.node_a == node {
            &resistor.node_b
        } else {
            &resistor.node_a
        };
        if other == node {
            continue;
        }
        let conductance = if resistor.value > 0.0 {
            1.0 / resistor.value
        } else {
            0.0
        };
        let branch = branches.entry(other.clone()).or_default();
        branch.conductance += conductance;
        branch.resistors.push(resistor.clone());
    }

    let neighbors: Vec<String> = branches.keys().cloned().collect();
    let degree = neighbors.len();

    if degree == 0 {
        for cap in caps {
            graph.remove_element(&cap.name);
        }
        for resistor in resistors {
            graph.remove_element(&resistor.name);
        }
        graph.nodes.remove(node);
        graph.adjacency.remove(node);
        return true;
    }

    if degree >= 4 {
        let new_edges = degree * (degree - 1) / 2;
        if new_edges > max_fill {
            return false;
        }
    }

    let g_sum: f64 = branches.values().map(|branch| branch.conductance).sum();
    if g_sum <= 0.0 {
        return false;
    }

    // Capacitance splits into charge held against ground and charge coupled to
    // other signal nets. Both are redistributed to the resistive neighbors in
    // proportion to conductance; coupling stays coupled to the same far node so
    // that node keeps its total capacitance.
    let mut grounded_c = 0.0;
    let mut coupled_c: BTreeMap<String, f64> = BTreeMap::new();
    for cap in &caps {
        let other = if cap.node_a == node {
            &cap.node_b
        } else {
            &cap.node_a
        };
        if other == node {
            continue;
        }
        if graph.is_ground(other) {
            grounded_c += cap.value;
        } else {
            *coupled_c.entry(other.clone()).or_insert(0.0) += cap.value;
        }
    }

    for resistor in &resistors {
        graph.remove_element(&resistor.name);
    }
    for cap in &caps {
        graph.remove_element(&cap.name);
    }

    for (neighbor, branch) in &branches {
        let share = branch.conductance / g_sum;
        if share <= 0.0 {
            continue;
        }
        if grounded_c > 0.0 {
            add_cap_to_ground(graph, neighbor, grounded_c * share);
        }
        for (far, value) in &coupled_c {
            let coupled_share = value * share;
            if coupled_share <= 0.0 {
                continue;
            }
            if graph.is_ground(far) {
                add_cap_to_ground(graph, neighbor, coupled_share);
            } else {
                add_cap_between(graph, neighbor, far, coupled_share);
            }
        }
    }

    if degree == 2 {
        let n1 = &neighbors[0];
        let n2 = &neighbors[1];
        let r_new = 1.0 / branches[n1].conductance + 1.0 / branches[n2].conductance;
        if r_new > 0.0 {
            let (model, params) = merge_branch_params(&[&branches[n1], &branches[n2]]);
            let name = graph.new_name("R");
            graph.add_element(RcElement::with_model_params(
                &name, "R", r_new, n1, n2, &model, params,
            ));
        }
    } else if degree >= 3 {
        for i in 0..neighbors.len() {
            for j in i + 1..neighbors.len() {
                let ni = &neighbors[i];
                let nj = &neighbors[j];
                let gi = branches[ni].conductance;
                let gj = branches[nj].conductance;
                if gi <= 0.0 || gj <= 0.0 {
                    continue;
                }
                let r_new = g_sum / (gi * gj);
                if r_new > 0.0 {
                    let (model, params) = merge_branch_params(&[&branches[ni], &branches[nj]]);
                    let name = graph.new_name("R");
                    graph.add_element(RcElement::with_model_params(
                        &name, "R", r_new, ni, nj, &model, params,
                    ));
                }
            }
        }
    }

    combine_parallel_resistors_at_neighbors(graph, &neighbors);
    graph.nodes.remove(node);
    graph.adjacency.remove(node);
    true
}

/// Model name and resistance-weighted params for the resistors that the new
/// element replaces. Series resistances add, so weighting by resistance is what
/// keeps temperature coefficients consistent.
fn merge_branch_params(branches: &[&Branch]) -> (String, BTreeMap<String, String>) {
    let resistors: Vec<RcElement> = branches
        .iter()
        .flat_map(|branch| branch.resistors.iter().cloned())
        .collect();
    let weights: Vec<f64> = resistors.iter().map(|resistor| resistor.value).collect();
    merge_params(&resistors, &weights)
}

fn add_cap_to_ground(graph: &mut RcGraph, node: &str, cap_value: f64) {
    // Charge assigned to ground itself has nowhere to go.
    if graph.is_ground(node) {
        return;
    }

    let incident: Vec<String> = graph
        .adjacency
        .get(node)
        .map(|adj| adj.iter().cloned().collect())
        .unwrap_or_default();

    for name in incident {
        let Some(elem) = graph.elements.get(&name) else {
            continue;
        };
        if elem.etype != "C" {
            continue;
        }
        let other = if elem.node_a == node {
            &elem.node_b
        } else {
            &elem.node_a
        };
        if graph.is_ground(other) {
            if let Some(elem) = graph.elements.get_mut(&name) {
                elem.value += cap_value;
            }
            return;
        }
    }

    let ground = graph.ground_reference().unwrap_or("0").to_string();
    let name = graph.new_name("C");
    graph.add_element(RcElement::new(&name, "C", cap_value, node, &ground));
}

/// Adds coupling capacitance between two signal nets, folding it into an
/// existing capacitor when one is already there.
fn add_cap_between(graph: &mut RcGraph, node_a: &str, node_b: &str, cap_value: f64) {
    // Both plates on one net: the capacitor is shorted out.
    if node_a == node_b {
        return;
    }

    let existing = graph
        .elements_between(node_a, node_b)
        .into_iter()
        .find(|elem| elem.etype == "C");
    if let Some(existing) = existing
        && let Some(elem) = graph.elements.get_mut(&existing.name)
    {
        elem.value += cap_value;
        return;
    }

    let name = graph.new_name("C");
    graph.add_element(RcElement::new(&name, "C", cap_value, node_a, node_b));
}

fn combine_parallel_resistors_at_neighbors(graph: &mut RcGraph, neighbors: &[String]) {
    for i in 0..neighbors.len() {
        for j in i + 1..neighbors.len() {
            let ni = &neighbors[i];
            let nj = &neighbors[j];
            let resistors: Vec<RcElement> = graph
                .elements_between(ni, nj)
                .into_iter()
                .filter(|elem| elem.etype == "R")
                .collect();
            if resistors.len() < 2 {
                continue;
            }
            let g_total: f64 = resistors
                .iter()
                .filter(|resistor| resistor.value > 0.0)
                .map(|resistor| 1.0 / resistor.value)
                .sum();
            if g_total <= 0.0 {
                continue;
            }
            let weights: Vec<f64> = resistors
                .iter()
                .map(|resistor| 1.0 / resistor.value)
                .collect();
            let (model, params) = merge_params(&resistors, &weights);
            for resistor in &resistors {
                graph.remove_element(&resistor.name);
            }
            let name = graph.new_name("R");
            graph.add_element(RcElement {
                name,
                etype: "R".to_string(),
                value: 1.0 / g_total,
                node_a: ni.clone(),
                node_b: nj.clone(),
                model,
                params,
            });
        }
    }
}

#[derive(Clone, Debug)]
struct HeapEntry {
    tau: f64,
    counter: usize,
    node: String,
}

impl Eq for HeapEntry {}

impl PartialEq for HeapEntry {
    fn eq(&self, other: &Self) -> bool {
        self.tau == other.tau && self.counter == other.counter && self.node == other.node
    }
}

impl Ord for HeapEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .tau
            .partial_cmp(&self.tau)
            .unwrap_or(Ordering::Equal)
            .then_with(|| other.counter.cmp(&self.counter))
    }
}

impl PartialOrd for HeapEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
