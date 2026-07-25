use crate::value::{format_value, parse_value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub name: String,
    pub element_type: String,
    pub nodes: Vec<String>,
    pub value: Option<f64>,
    pub model: String,
    pub params: BTreeMap<String, String>,
    pub raw_line: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Subcircuit {
    pub name: String,
    pub ports: Vec<String>,
    pub elements: Vec<Element>,
    pub raw_params: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpiceFile {
    pub subcircuits: Vec<Subcircuit>,
    pub header_lines: Vec<String>,
    pub trailer_lines: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RcParseResult {
    pub value: f64,
    pub model: String,
    pub params: BTreeMap<String, String>,
}

pub fn join_continuation_lines(lines: &[String]) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    for line in lines {
        let stripped = line.trim();
        if stripped.starts_with('+') && !result.is_empty() {
            let prev = result.last_mut().expect("checked non-empty");
            prev.push(' ');
            prev.push_str(stripped[1..].trim());
        } else {
            result.push(line.clone());
        }
    }
    result
}

pub fn extract_rc_info(etype: &str, tokens: &[String]) -> Option<RcParseResult> {
    let rest = tokens.get(3..)?;
    if rest.is_empty() {
        return None;
    }

    if let Ok(value) = parse_value(&rest[0]) {
        let mut params = BTreeMap::new();
        for token in rest.iter().skip(1) {
            if let Some((key, val)) = token.split_once('=') {
                params.insert(key.to_string(), val.to_string());
            }
        }
        return Some(RcParseResult {
            value,
            model: String::new(),
            params,
        });
    }

    let model = rest[0].clone();
    let mut value = None;
    let mut params = BTreeMap::new();
    for token in rest.iter().skip(1) {
        let Some((key, val)) = token.split_once('=') else {
            continue;
        };
        if key.eq_ignore_ascii_case(etype) {
            if let Ok(parsed) = parse_value(val) {
                value = Some(parsed);
            }
        } else {
            params.insert(key.to_string(), val.to_string());
        }
    }

    value.map(|value| RcParseResult {
        value,
        model,
        params,
    })
}

pub fn parse_file(path: impl AsRef<Path>) -> Result<SpiceFile, String> {
    let raw = fs::read_to_string(path.as_ref())
        .map_err(|err| format!("{}: {err}", path.as_ref().display()))?;
    let raw_lines: Vec<String> = raw.lines().map(str::to_string).collect();
    let lines = join_continuation_lines(&raw_lines);

    let mut spice_file = SpiceFile::default();
    let mut current_subckt: Option<Subcircuit> = None;
    let mut in_subckt = false;

    for line in lines {
        let stripped = line.trim();

        if stripped.is_empty() || stripped.starts_with('*') {
            if !in_subckt {
                if spice_file.subcircuits.is_empty() {
                    spice_file.header_lines.push(line);
                } else {
                    spice_file.trailer_lines.push(line);
                }
            }
            continue;
        }

        let upper = stripped.to_ascii_uppercase();
        if upper.starts_with(".SUBCKT") {
            let tokens: Vec<String> = stripped.split_whitespace().map(str::to_string).collect();
            if tokens.len() < 2 {
                continue;
            }
            let mut ports = Vec::new();
            let mut raw_params = String::new();
            for (i, token) in tokens.iter().enumerate().skip(2) {
                if token.contains('=') {
                    raw_params = tokens[i..].join(" ");
                    break;
                }
                ports.push(token.clone());
            }
            current_subckt = Some(Subcircuit {
                name: tokens[1].clone(),
                ports,
                elements: Vec::new(),
                raw_params,
            });
            in_subckt = true;
            continue;
        }

        if upper.starts_with(".ENDS") {
            if let Some(subckt) = current_subckt.take() {
                spice_file.subcircuits.push(subckt);
            }
            in_subckt = false;
            continue;
        }

        if in_subckt {
            if let Some(subckt) = current_subckt.as_mut() {
                subckt.elements.push(parse_element(stripped));
            }
        } else if spice_file.subcircuits.is_empty() {
            spice_file.header_lines.push(line);
        } else {
            spice_file.trailer_lines.push(line);
        }
    }

    Ok(spice_file)
}

pub fn write_file(spice_file: &SpiceFile, path: impl AsRef<Path>) -> Result<(), String> {
    let mut lines = Vec::new();

    lines.extend(spice_file.header_lines.iter().cloned());

    for subckt in &spice_file.subcircuits {
        let mut parts = vec![".SUBCKT".to_string(), subckt.name.clone()];
        parts.extend(subckt.ports.iter().cloned());
        if !subckt.raw_params.is_empty() {
            parts.push(subckt.raw_params.clone());
        }
        lines.push(parts.join(" "));

        for elem in &subckt.elements {
            if matches!(elem.element_type.as_str(), "R" | "C")
                && let Some(value) = elem.value
            {
                let mut parts = vec![
                    elem.name.clone(),
                    elem.nodes[0].clone(),
                    elem.nodes[1].clone(),
                ];
                if !elem.model.is_empty() {
                    parts.push(elem.model.clone());
                    parts.push(format!("{}={}", elem.element_type, format_value(value)));
                } else {
                    parts.push(format_value(value));
                }
                for (key, val) in &elem.params {
                    parts.push(format!("{key}={val}"));
                }
                lines.push(parts.join(" "));
            } else {
                lines.push(elem.raw_line.clone());
            }
        }

        lines.push(format!(".ENDS {}", subckt.name));
    }

    lines.extend(spice_file.trailer_lines.iter().cloned());

    fs::write(path.as_ref(), format!("{}\n", lines.join("\n")))
        .map_err(|err| format!("{}: {err}", path.as_ref().display()))
}

fn parse_element(line: &str) -> Element {
    let stripped = line.trim();
    if stripped.is_empty() {
        return Element {
            name: String::new(),
            element_type: String::new(),
            nodes: Vec::new(),
            value: None,
            model: String::new(),
            params: BTreeMap::new(),
            raw_line: line.to_string(),
        };
    }

    let tokens: Vec<String> = stripped.split_whitespace().map(str::to_string).collect();
    let name = tokens[0].clone();
    let etype = name
        .chars()
        .next()
        .map(|ch| ch.to_ascii_uppercase().to_string())
        .unwrap_or_default();

    if matches!(etype.as_str(), "R" | "C") && tokens.len() >= 4 {
        let node_a = tokens[1].clone();
        let node_b = tokens[2].clone();
        if let Some(info) = extract_rc_info(&etype, &tokens) {
            return Element {
                name,
                element_type: etype,
                nodes: vec![node_a, node_b],
                value: Some(info.value),
                model: info.model,
                params: info.params,
                raw_line: stripped.to_string(),
            };
        }
        return Element {
            name,
            element_type: etype,
            nodes: vec![node_a, node_b],
            value: None,
            model: String::new(),
            params: BTreeMap::new(),
            raw_line: stripped.to_string(),
        };
    }

    let nodes = if etype == "X" {
        parse_x_nodes(&tokens)
    } else if let Some(count) = element_node_count(&etype) {
        if tokens.len() > count {
            tokens[1..1 + count].to_vec()
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    Element {
        name,
        element_type: etype,
        nodes,
        value: None,
        model: String::new(),
        params: BTreeMap::new(),
        raw_line: stripped.to_string(),
    }
}

fn parse_x_nodes(tokens: &[String]) -> Vec<String> {
    let rest = &tokens[1..];
    let param_start = rest
        .iter()
        .position(|token| token.contains('='))
        .unwrap_or(rest.len());

    if param_start == 4 && (param_start == rest.len() || has_fet_params(&rest[param_start..])) {
        rest[..4].to_vec()
    } else if param_start > 1 {
        rest[..param_start - 1].to_vec()
    } else if rest.len() > 1 {
        rest[..rest.len() - 1].to_vec()
    } else {
        Vec::new()
    }
}

fn has_fet_params(tokens: &[String]) -> bool {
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

fn element_node_count(etype: &str) -> Option<usize> {
    match etype {
        "M" => Some(4),
        "Q" => Some(3),
        "D" => Some(2),
        "J" => Some(3),
        "L" => Some(2),
        "V" => Some(2),
        "I" => Some(2),
        "E" => Some(4),
        "F" => Some(2),
        "G" => Some(4),
        "H" => Some(2),
        _ => None,
    }
}
