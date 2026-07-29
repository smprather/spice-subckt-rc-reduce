use crate::value::{format_value, parse_value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufWriter, Write};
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

impl Element {
    /// True for comment and blank lines kept so the output preserves them.
    pub fn is_text_only(&self) -> bool {
        self.element_type.is_empty()
    }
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
    /// Non-fatal problems found while parsing, for the caller to report.
    pub warnings: Vec<String>,
    /// Negative R/C values found in the input and rewritten. Never silent:
    /// simulators disagree on how to treat negative passives, and they are
    /// almost always an extraction artifact rather than intent.
    pub negatives: Vec<NegativeValue>,
}

/// A negative passive that was rewritten on the way in.
#[derive(Clone, Debug, PartialEq)]
pub struct NegativeValue {
    pub name: String,
    pub element_type: String,
    pub original: f64,
    pub action: NegativeAction,
}

/// What was done about a negative passive.
///
/// A negative resistance keeps its magnitude: the sign is the artifact, the
/// magnitude is the series resistance the extractor computed, and keeping the
/// element preserves the node it sits between. Shorting it out instead would
/// merge those nodes, which can silently join two device terminals.
///
/// A negative capacitance is commented out rather than given a value. These
/// come from over-subtraction when an extractor decomposes coupling, so the
/// physical value is at or near zero — but the original line stays in the file
/// as a comment, so the artifact is still visible where it occurred.
#[derive(Clone, Debug, PartialEq)]
pub enum NegativeAction {
    Magnitude(f64),
    CommentedOut,
}

impl NegativeValue {
    pub fn describe(&self) -> String {
        match self.action {
            NegativeAction::Magnitude(value) => format!(
                "{} = {} replaced with its magnitude, now {}",
                self.name,
                format_value(self.original),
                format_value(value)
            ),
            NegativeAction::CommentedOut => format!(
                "{} = {} commented out of the netlist",
                self.name,
                format_value(self.original)
            ),
        }
    }
}

/// Comments a line out, keeping the original text visible in the output.
fn comment_out(line: &str, reason: &str) -> String {
    format!("* {reason}: {line}")
}

#[derive(Clone, Debug, PartialEq)]
pub struct RcParseResult {
    pub value: f64,
    pub model: String,
    pub params: BTreeMap<String, String>,
}

pub fn join_continuation_lines(lines: &[String]) -> Vec<String> {
    join_continuations(lines.iter().map(String::as_str))
}

/// Folds `+` continuation lines into the line they extend. Takes an iterator so
/// reading a file does not have to materialise the raw lines first.
fn join_continuations<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    for line in lines {
        let stripped = line.trim();
        if stripped.starts_with('+')
            && let Some(prev) = result.last_mut()
        {
            prev.push(' ');
            prev.push_str(stripped[1..].trim());
        } else {
            result.push(line.to_string());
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
    let lines = join_continuations(raw.lines());

    let mut spice_file = SpiceFile::default();
    let mut current_subckt: Option<Subcircuit> = None;

    for line in lines {
        let stripped = line.trim();

        if stripped.is_empty() || stripped.starts_with('*') {
            match current_subckt.as_mut() {
                // Comments and blank lines inside a subcircuit are carried
                // through as text-only elements so they survive rewriting.
                Some(subckt) => subckt.elements.push(text_only_element(&line)),
                None => push_outside_line(&mut spice_file, line),
            }
            continue;
        }

        let upper = stripped.to_ascii_uppercase();
        if upper.starts_with(".SUBCKT") {
            let tokens: Vec<String> = stripped.split_whitespace().map(str::to_string).collect();
            if tokens.len() < 2 {
                spice_file
                    .warnings
                    .push(format!("ignoring malformed .SUBCKT line: {stripped}"));
                continue;
            }
            if let Some(unterminated) = current_subckt.take() {
                spice_file.warnings.push(format!(
                    "subcircuit {} has no .ENDS; closing it at the next .SUBCKT",
                    unterminated.name
                ));
                spice_file.subcircuits.push(unterminated);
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
            continue;
        }

        if upper.starts_with(".ENDS") {
            match current_subckt.take() {
                Some(subckt) => spice_file.subcircuits.push(subckt),
                None => spice_file
                    .warnings
                    .push(format!("ignoring .ENDS outside a subcircuit: {stripped}")),
            }
            continue;
        }

        match current_subckt.as_mut() {
            Some(subckt) => {
                let (element, warning, negative) = parse_element(stripped);
                subckt.elements.push(element);
                spice_file.warnings.extend(warning);
                spice_file.negatives.extend(negative);
            }
            None => push_outside_line(&mut spice_file, line),
        }
    }

    // A subcircuit left open at EOF is kept rather than silently dropped.
    if let Some(unterminated) = current_subckt.take() {
        spice_file.warnings.push(format!(
            "subcircuit {} has no .ENDS; closing it at end of file",
            unterminated.name
        ));
        spice_file.subcircuits.push(unterminated);
    }

    Ok(spice_file)
}

fn push_outside_line(spice_file: &mut SpiceFile, line: String) {
    if spice_file.subcircuits.is_empty() {
        spice_file.header_lines.push(line);
    } else {
        spice_file.trailer_lines.push(line);
    }
}

fn text_only_element(line: &str) -> Element {
    Element {
        name: String::new(),
        element_type: String::new(),
        nodes: Vec::new(),
        value: None,
        model: String::new(),
        params: BTreeMap::new(),
        raw_line: line.to_string(),
    }
}

/// Streams the netlist out. A large PEX file holds hundreds of thousands of
/// lines, so nothing is buffered whole a second time.
pub fn write_file(spice_file: &SpiceFile, path: impl AsRef<Path>) -> Result<(), String> {
    let path = path.as_ref();
    let file = fs::File::create(path).map_err(|err| format!("{}: {err}", path.display()))?;
    let mut out = BufWriter::new(file);

    write_all(spice_file, &mut out).map_err(|err| format!("{}: {err}", path.display()))?;
    out.flush()
        .map_err(|err| format!("{}: {err}", path.display()))
}

fn write_all(spice_file: &SpiceFile, out: &mut impl Write) -> io::Result<()> {
    for line in &spice_file.header_lines {
        writeln!(out, "{line}")?;
    }

    for subckt in &spice_file.subcircuits {
        write!(out, ".SUBCKT {}", subckt.name)?;
        for port in &subckt.ports {
            write!(out, " {port}")?;
        }
        if !subckt.raw_params.is_empty() {
            write!(out, " {}", subckt.raw_params)?;
        }
        writeln!(out)?;

        for elem in &subckt.elements {
            if matches!(elem.element_type.as_str(), "R" | "C")
                && let Some(value) = elem.value
            {
                write!(out, "{} {} {}", elem.name, elem.nodes[0], elem.nodes[1])?;
                if elem.model.is_empty() {
                    write!(out, " {}", format_value(value))?;
                } else {
                    write!(
                        out,
                        " {} {}={}",
                        elem.model,
                        elem.element_type,
                        format_value(value)
                    )?;
                }
                for (key, val) in &elem.params {
                    write!(out, " {key}={val}")?;
                }
                writeln!(out)?;
            } else {
                writeln!(out, "{}", elem.raw_line)?;
            }
        }

        writeln!(out, ".ENDS {}", subckt.name)?;
    }

    for line in &spice_file.trailer_lines {
        writeln!(out, "{line}")?;
    }

    Ok(())
}

/// Parses one element line, also returning a warning when an R or C looks like
/// it should have a value but none could be read. Such an element is treated as
/// a passthrough, which silently blocks reduction, so the caller must say so.
fn parse_element(line: &str) -> (Element, Option<String>, Option<NegativeValue>) {
    let stripped = line.trim();
    if stripped.is_empty() {
        return (text_only_element(line), None, None);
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
            // A negative capacitance is dropped rather than valued: the line is
            // commented out so the artifact stays visible where it occurred.
            if info.value < 0.0 && etype == "C" {
                let negative = NegativeValue {
                    name,
                    element_type: etype,
                    original: info.value,
                    action: NegativeAction::CommentedOut,
                };
                let line = comment_out(stripped, "negative capacitance removed");
                return (text_only_element(&line), None, Some(negative));
            }

            let value = if info.value < 0.0 {
                info.value.abs()
            } else {
                info.value
            };
            let negative = (value != info.value).then(|| NegativeValue {
                name: name.clone(),
                element_type: etype.clone(),
                original: info.value,
                action: NegativeAction::Magnitude(value),
            });
            return (
                Element {
                    name,
                    element_type: etype,
                    nodes: vec![node_a, node_b],
                    value: Some(value),
                    model: info.model,
                    params: info.params,
                    raw_line: stripped.to_string(),
                },
                None,
                negative,
            );
        }
        let warning = format!(
            "{name}: no {etype} value found, keeping the line unchanged and protecting its nodes"
        );
        return (
            Element {
                name,
                element_type: etype,
                nodes: vec![node_a, node_b],
                value: None,
                model: String::new(),
                params: BTreeMap::new(),
                raw_line: stripped.to_string(),
            },
            Some(warning),
            None,
        );
    }

    let nodes = if name.starts_with('.') {
        // Dot directives (.MODEL, .PARAM, .IC, ...) carry no nodes.
        Vec::new()
    } else if etype == "X" {
        parse_x_nodes(&tokens)
    } else {
        match element_node_count(&etype) {
            Some(count) if tokens.len() > count => tokens[1..1 + count].to_vec(),
            // Unknown or truncated element: protect every leading token that is
            // not a `key=value` param. Over-protecting costs some reduction;
            // under-protecting leaves dangling node references in the output.
            _ => leading_non_param_tokens(&tokens),
        }
    };

    (
        Element {
            name,
            element_type: etype,
            nodes,
            value: None,
            model: String::new(),
            params: BTreeMap::new(),
            raw_line: stripped.to_string(),
        },
        None,
        None,
    )
}

fn leading_non_param_tokens(tokens: &[String]) -> Vec<String> {
    tokens
        .iter()
        .skip(1)
        .take_while(|token| !token.contains('='))
        .cloned()
        .collect()
}

/// Nodes of an `X` subcircuit instance: every token before the params, minus
/// the trailing subcircuit name.
fn parse_x_nodes(tokens: &[String]) -> Vec<String> {
    let rest = &tokens[1..];
    let param_start = rest
        .iter()
        .position(|token| token.contains('='))
        .unwrap_or(rest.len());

    if param_start > 1 {
        rest[..param_start - 1].to_vec()
    } else if rest.len() > 1 {
        rest[..rest.len() - 1].to_vec()
    } else {
        Vec::new()
    }
}

fn element_node_count(etype: &str) -> Option<usize> {
    match etype {
        "M" => Some(4),
        "Q" => Some(3),
        "D" => Some(2),
        "J" => Some(3),
        "Z" => Some(3),
        "L" => Some(2),
        "V" => Some(2),
        "I" => Some(2),
        "E" => Some(4),
        "F" => Some(2),
        "G" => Some(4),
        "H" => Some(2),
        "B" => Some(2),
        "S" => Some(4),
        "W" => Some(2),
        "T" => Some(4),
        "O" => Some(4),
        // Mutual inductance couples two inductors by name, not by node.
        "K" => Some(0),
        _ => None,
    }
}
