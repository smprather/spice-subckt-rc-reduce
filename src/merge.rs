use crate::graph::{RcElement, RcGraph, merge_params};
use std::collections::BTreeSet;

pub fn reduce_merge(graph: &mut RcGraph, r_threshold: f64) {
    loop {
        let mut changed = false;
        changed |= merge_parallel_resistors(graph);
        changed |= merge_parallel_capacitors(graph);
        changed |= merge_series_resistors(graph);
        changed |= merge_series_capacitors(graph);
        changed |= merge_small_resistors(graph, r_threshold);
        if !changed {
            break;
        }
    }
}

fn merge_parallel_resistors(graph: &mut RcGraph) -> bool {
    let mut changed = false;
    let mut visited: BTreeSet<(String, String)> = BTreeSet::new();
    let nodes: Vec<String> = graph.nodes.iter().cloned().collect();

    for node in nodes {
        let neighbors: Vec<String> = graph.neighbors(&node).into_iter().collect();
        for neighbor in neighbors {
            let pair = ordered_pair(&node, &neighbor);
            if !visited.insert(pair.clone()) {
                continue;
            }

            let resistors: Vec<RcElement> = graph
                .elements_between(&node, &neighbor)
                .into_iter()
                .filter(|elem| elem.etype == "R")
                .collect();
            if resistors.len() < 2 || resistors.iter().any(|elem| elem.value <= 0.0) {
                continue;
            }

            let conductance: f64 = resistors.iter().map(|resistor| 1.0 / resistor.value).sum();
            if conductance <= 0.0 || !conductance.is_finite() {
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
            let new_name = graph.new_name("R");
            graph.add_element(RcElement {
                name: new_name,
                etype: "R".to_string(),
                value: 1.0 / conductance,
                node_a: pair.0,
                node_b: pair.1,
                model,
                params,
            });
            changed = true;
        }
    }

    changed
}

fn merge_parallel_capacitors(graph: &mut RcGraph) -> bool {
    let mut changed = false;
    let mut visited: BTreeSet<(String, String)> = BTreeSet::new();
    let nodes: Vec<String> = graph.nodes.iter().cloned().collect();

    for node in nodes {
        let neighbors: Vec<String> = graph.neighbors(&node).into_iter().collect();
        for neighbor in neighbors {
            let pair = ordered_pair(&node, &neighbor);
            if !visited.insert(pair.clone()) {
                continue;
            }

            let caps: Vec<RcElement> = graph
                .elements_between(&node, &neighbor)
                .into_iter()
                .filter(|elem| elem.etype == "C")
                .collect();
            if caps.len() < 2 {
                continue;
            }

            let new_value: f64 = caps.iter().map(|cap| cap.value).sum();
            let weights: Vec<f64> = caps.iter().map(|cap| cap.value).collect();
            let (model, params) = merge_params(&caps, &weights);
            for cap in &caps {
                graph.remove_element(&cap.name);
            }
            let new_name = graph.new_name("C");
            graph.add_element(RcElement {
                name: new_name,
                etype: "C".to_string(),
                value: new_value,
                node_a: pair.0,
                node_b: pair.1,
                model,
                params,
            });
            changed = true;
        }
    }

    changed
}

fn merge_series_resistors(graph: &mut RcGraph) -> bool {
    let mut changed = false;
    let nodes: Vec<String> = graph.nodes.iter().cloned().collect();

    for node in nodes {
        if !graph.nodes.contains(&node) || !graph.is_internal(&node) {
            continue;
        }
        let elems = graph.elements_at(&node);
        if elems.len() != 2 || !elems.iter().all(|elem| elem.etype == "R") {
            continue;
        }

        let r1 = &elems[0];
        let r2 = &elems[1];
        let other1 = other_node(r1, &node);
        let other2 = other_node(r2, &node);
        // Series adds values straight through, so a non-positive input would
        // propagate into the merged element.
        if other1 == other2 || r1.value <= 0.0 || r2.value <= 0.0 {
            continue;
        }

        let (model, params) = merge_params(&elems, &[r1.value, r2.value]);
        graph.remove_element(&r1.name);
        graph.remove_element(&r2.name);
        graph.nodes.remove(&node);
        graph.adjacency.remove(&node);

        let new_name = graph.new_name("R");
        graph.add_element(RcElement {
            name: new_name,
            etype: "R".to_string(),
            value: r1.value + r2.value,
            node_a: other1,
            node_b: other2,
            model,
            params,
        });
        changed = true;
    }

    changed
}

fn merge_series_capacitors(graph: &mut RcGraph) -> bool {
    let mut changed = false;
    let nodes: Vec<String> = graph.nodes.iter().cloned().collect();

    for node in nodes {
        if !graph.nodes.contains(&node) || !graph.is_internal(&node) {
            continue;
        }
        let elems = graph.elements_at(&node);
        if elems.len() != 2 || !elems.iter().all(|elem| elem.etype == "C") {
            continue;
        }

        let c1 = &elems[0];
        let c2 = &elems[1];
        let other1 = other_node(c1, &node);
        let other2 = other_node(c2, &node);
        if other1 == other2 || c1.value <= 0.0 || c2.value <= 0.0 {
            continue;
        }

        let (model, params) = merge_params(&elems, &[c1.value, c2.value]);
        graph.remove_element(&c1.name);
        graph.remove_element(&c2.name);
        graph.nodes.remove(&node);
        graph.adjacency.remove(&node);

        let new_name = graph.new_name("C");
        graph.add_element(RcElement {
            name: new_name,
            etype: "C".to_string(),
            value: 1.0 / (1.0 / c1.value + 1.0 / c2.value),
            node_a: other1,
            node_b: other2,
            model,
            params,
        });
        changed = true;
    }

    changed
}

fn merge_small_resistors(graph: &mut RcGraph, r_threshold: f64) -> bool {
    if r_threshold <= 0.0 {
        return false;
    }

    let mut changed = false;
    let names: Vec<String> = graph.elements.keys().cloned().collect();
    for name in names {
        let Some(elem) = graph.elements.get(&name).cloned() else {
            continue;
        };
        if elem.etype != "R" || elem.value >= r_threshold {
            continue;
        }

        let a_protected = !graph.is_internal(&elem.node_a);
        let b_protected = !graph.is_internal(&elem.node_b);
        if a_protected && b_protected {
            continue;
        }

        let (keep, remove) = if b_protected {
            (elem.node_b.clone(), elem.node_a.clone())
        } else {
            (elem.node_a.clone(), elem.node_b.clone())
        };

        let incident: Vec<String> = graph
            .adjacency
            .get(&remove)
            .map(|adj| adj.iter().cloned().collect())
            .unwrap_or_default();
        for element_name in incident {
            if !graph.elements.contains_key(&element_name) {
                continue;
            }

            if let Some(element) = graph.elements.get_mut(&element_name) {
                if element.node_a == remove {
                    element.node_a = keep.clone();
                }
                if element.node_b == remove {
                    element.node_b = keep.clone();
                }
            }

            let self_loop = graph
                .elements
                .get(&element_name)
                .map(|element| element.node_a == element.node_b)
                .unwrap_or(false);
            if self_loop {
                graph.remove_element(&element_name);
            } else {
                if let Some(adj) = graph.adjacency.get_mut(&remove) {
                    adj.remove(&element_name);
                }
                graph
                    .adjacency
                    .entry(keep.clone())
                    .or_default()
                    .insert(element_name);
            }
        }

        graph.nodes.remove(&remove);
        graph.adjacency.remove(&remove);
        changed = true;
    }

    changed
}

fn ordered_pair(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

fn other_node(elem: &RcElement, node: &str) -> String {
    if elem.node_a == node {
        elem.node_b.clone()
    } else {
        elem.node_a.clone()
    }
}
