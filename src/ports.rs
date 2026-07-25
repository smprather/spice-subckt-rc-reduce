use crate::parser::{Element, Subcircuit};
use std::collections::{BTreeMap, BTreeSet};

pub fn detect_body_connected_ports(subckt: &Subcircuit) -> BTreeSet<String> {
    let mut uf = build_resistor_short_union(subckt);

    let body_roots: BTreeSet<String> = subckt
        .elements
        .iter()
        .filter_map(fet_body_node)
        .map(|node| uf.find(&node))
        .collect();

    subckt
        .ports
        .iter()
        .filter(|port| body_roots.contains(&uf.find(port)))
        .cloned()
        .collect()
}

pub fn detect_resistor_shorted_nodes(
    subckt: &Subcircuit,
    ports: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut uf = build_resistor_short_union(subckt);
    let port_roots: BTreeSet<String> = ports.iter().map(|port| uf.find(port)).collect();

    uf.nodes()
        .into_iter()
        .filter(|node| port_roots.contains(&uf.find(node)))
        .collect()
}

fn build_resistor_short_union(subckt: &Subcircuit) -> UnionFind {
    let mut uf = UnionFind::default();

    for port in &subckt.ports {
        uf.add(port);
    }

    for elem in &subckt.elements {
        for node in &elem.nodes {
            uf.add(node);
        }
        if elem.element_type == "R" && elem.nodes.len() >= 2 && elem.value.is_some() {
            uf.union(&elem.nodes[0], &elem.nodes[1]);
        }
    }

    uf
}

fn fet_body_node(elem: &Element) -> Option<String> {
    match elem.element_type.as_str() {
        "M" if elem.nodes.len() >= 4 => Some(elem.nodes[3].clone()),
        "X" => x_fet_body_node(&elem.raw_line),
        _ => None,
    }
}

fn x_fet_body_node(raw_line: &str) -> Option<String> {
    let tokens: Vec<&str> = raw_line.split_whitespace().collect();
    let rest = tokens.get(1..)?;
    let param_start = rest
        .iter()
        .position(|token| token.contains('='))
        .unwrap_or(rest.len());
    let non_param = &rest[..param_start];
    let params = &rest[param_start..];

    match non_param.len() {
        4 if params.is_empty() || has_fet_params(params) => Some(non_param[3].to_string()),
        5 => Some(non_param[3].to_string()),
        _ => None,
    }
}

fn has_fet_params(tokens: &[&str]) -> bool {
    tokens.iter().any(|token| {
        let key = token
            .split_once('=')
            .map(|(key, _)| key)
            .unwrap_or(token)
            .to_ascii_uppercase();
        matches!(
            key.as_str(),
            "W" | "L" | "AD" | "AS" | "PD" | "PS" | "NRD" | "NRS" | "NF"
        )
    })
}

#[derive(Default)]
struct UnionFind {
    parent: BTreeMap<String, String>,
}

impl UnionFind {
    fn add(&mut self, value: &str) {
        self.parent
            .entry(value.to_string())
            .or_insert_with(|| value.to_string());
    }

    fn find(&mut self, value: &str) -> String {
        self.add(value);
        let parent = self.parent[value].clone();
        if parent == value {
            return parent;
        }

        let root = self.find(&parent);
        self.parent.insert(value.to_string(), root.clone());
        root
    }

    fn union(&mut self, left: &str, right: &str) {
        let left_root = self.find(left);
        let right_root = self.find(right);
        if left_root != right_root {
            self.parent.insert(right_root, left_root);
        }
    }

    fn nodes(&self) -> Vec<String> {
        self.parent.keys().cloned().collect()
    }
}
