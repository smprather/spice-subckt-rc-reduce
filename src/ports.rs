use crate::parser::{Element, Subcircuit};
use std::collections::{BTreeMap, BTreeSet};

/// Nodes grouped by the nets that resistors short together. Building this walks
/// every element, so callers that need both queries should build it once and
/// reuse it rather than paying for two passes.
pub struct ResistorShorts {
    uf: UnionFind,
}

impl ResistorShorts {
    pub fn new(subckt: &Subcircuit) -> Self {
        Self {
            uf: build_resistor_short_union(subckt),
        }
    }

    pub fn body_connected_ports(&mut self, subckt: &Subcircuit) -> BTreeSet<String> {
        let body_roots: BTreeSet<String> = subckt
            .elements
            .iter()
            .filter_map(fet_body_node)
            .map(|node| self.uf.find(&node))
            .collect();

        subckt
            .ports
            .iter()
            .filter(|port| body_roots.contains(&self.uf.find(port)))
            .cloned()
            .collect()
    }

    /// The one candidate port that `node` is resistor-shorted to, if any.
    pub fn port_shorted_to(&mut self, node: &str, candidates: &BTreeSet<String>) -> Option<String> {
        let root = self.uf.find(node);
        candidates
            .iter()
            .find(|port| self.uf.find(port) == root)
            .cloned()
    }
}

pub fn detect_body_connected_ports(subckt: &Subcircuit) -> BTreeSet<String> {
    ResistorShorts::new(subckt).body_connected_ports(subckt)
}

/// Ties every FET body terminal directly to the supply port its node is
/// resistor-shorted to, discarding the tap-to-body well/substrate resistance.
///
/// This is an approximation, not an exact transform: it assumes bodies are tied
/// to the rails by construction, which holds for digital standard cells but not
/// for analog circuits that rely on body effect or substrate coupling.
///
/// The body node is usually the single largest protected population in an
/// extracted cell — it is held only by the device connection, so re-pointing
/// the terminal releases it for elimination.
pub fn short_fet_bodies_to_ports(
    subckt: &Subcircuit,
    shorts: &mut ResistorShorts,
    supply_ports: &BTreeSet<String>,
) -> Subcircuit {
    let mut out = subckt.clone();
    for elem in out.elements.iter_mut() {
        let Some(body) = fet_body_node(elem) else {
            continue;
        };
        if supply_ports.contains(&body) {
            continue;
        }
        let Some(rail) = shorts.port_shorted_to(&body, supply_ports) else {
            continue;
        };
        retarget_body(elem, &rail);
    }
    out
}

/// Rewrites the body terminal in both the parsed nodes and the raw line, since
/// non-R/C elements are written back out verbatim from `raw_line`.
fn retarget_body(elem: &mut Element, rail: &str) {
    const BODY: usize = 3;
    if elem.nodes.len() <= BODY {
        return;
    }
    elem.nodes[BODY] = rail.to_string();

    let mut tokens: Vec<&str> = elem.raw_line.split_whitespace().collect();
    if tokens.len() <= BODY + 1 {
        return;
    }
    tokens[BODY + 1] = rail;
    elem.raw_line = tokens.join(" ");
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

/// Body node of an `X` instance that looks like a FET wrapper: four nodes plus
/// the subcircuit name, in drain/gate/source/body order. Anything else is a
/// plain subcircuit instance with no body node to report.
fn x_fet_body_node(raw_line: &str) -> Option<String> {
    let tokens: Vec<&str> = raw_line.split_whitespace().collect();
    let rest = tokens.get(1..)?;
    let param_start = rest
        .iter()
        .position(|token| token.contains('='))
        .unwrap_or(rest.len());
    let non_param = &rest[..param_start];

    (non_param.len() == 5).then(|| non_param[3].to_string())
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

    /// Iterative so a long resistor-shorted chain cannot overflow the stack,
    /// with the walked path compressed onto the root.
    fn find(&mut self, value: &str) -> String {
        self.add(value);

        let mut root = value.to_string();
        loop {
            let parent = &self.parent[&root];
            if *parent == root {
                break;
            }
            root = parent.clone();
        }

        let mut current = value.to_string();
        while current != root {
            let parent = self.parent.insert(current, root.clone());
            current = parent.expect("node was added before walking");
        }

        root
    }

    fn union(&mut self, left: &str, right: &str) {
        let left_root = self.find(left);
        let right_root = self.find(right);
        if left_root != right_root {
            self.parent.insert(right_root, left_root);
        }
    }
}
