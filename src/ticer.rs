use crate::graph::{RcElement, RcGraph, merge_params};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

pub fn compute_tau(graph: &RcGraph, node: &str) -> f64 {
    let resistors = graph.resistors_at(node);
    let caps = graph.capacitors_at(node);

    let c_node: f64 = caps.iter().map(|cap| cap.value).sum();
    if resistors.is_empty() || c_node <= 0.0 {
        return f64::INFINITY;
    }

    let g_sum: f64 = resistors
        .iter()
        .filter(|resistor| resistor.value > 0.0)
        .map(|resistor| 1.0 / resistor.value)
        .sum();
    if g_sum <= 0.0 {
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

fn eliminate_node(graph: &mut RcGraph, node: &str, max_fill: usize) -> bool {
    let resistors = graph.resistors_at(node);
    let caps = graph.capacitors_at(node);

    let mut neighbor_data: BTreeMap<String, f64> = BTreeMap::new();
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
        *neighbor_data.entry(other.clone()).or_insert(0.0) += conductance;
    }

    let neighbors: Vec<String> = neighbor_data.keys().cloned().collect();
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

    let g_sum: f64 = neighbor_data.values().sum();
    if g_sum <= 0.0 {
        return false;
    }

    let c_node: f64 = caps.iter().map(|cap| cap.value).sum();
    if c_node > 0.0 {
        for (neighbor, conductance) in &neighbor_data {
            let c_share = c_node * (conductance / g_sum);
            if c_share > 0.0 {
                add_cap_to_ground(graph, neighbor, c_share);
            }
        }
    }

    for resistor in &resistors {
        graph.remove_element(&resistor.name);
    }
    for cap in &caps {
        graph.remove_element(&cap.name);
    }

    if degree == 1 {
    } else if degree == 2 {
        let n1 = &neighbors[0];
        let n2 = &neighbors[1];
        let r_new = 1.0 / neighbor_data[n1] + 1.0 / neighbor_data[n2];
        if r_new > 0.0 {
            let name = graph.new_name("R");
            graph.add_element(RcElement::new(&name, "R", r_new, n1, n2));
        }
    } else {
        for i in 0..neighbors.len() {
            for j in i + 1..neighbors.len() {
                let ni = &neighbors[i];
                let nj = &neighbors[j];
                let gi = neighbor_data[ni];
                let gj = neighbor_data[nj];
                if gi <= 0.0 || gj <= 0.0 {
                    continue;
                }
                let r_new = g_sum / (gi * gj);
                if r_new > 0.0 {
                    let name = graph.new_name("R");
                    graph.add_element(RcElement::new(&name, "R", r_new, ni, nj));
                }
            }
        }
    }

    combine_parallel_resistors_at_neighbors(graph, &neighbors);
    graph.nodes.remove(node);
    graph.adjacency.remove(node);
    true
}

fn add_cap_to_ground(graph: &mut RcGraph, node: &str, cap_value: f64) {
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
        if graph.ground_nodes.contains(other) {
            if let Some(elem) = graph.elements.get_mut(&name) {
                elem.value += cap_value;
            }
            return;
        }
    }

    let name = graph.new_name("C");
    graph.add_element(RcElement::new(&name, "C", cap_value, node, "0"));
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
