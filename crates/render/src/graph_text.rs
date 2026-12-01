//! A graph as text, and text as a graph: the shader opened as nodes.
//!
//! The text is a header, then one block per node, each its occupant's own source as written, declarations included:
//!
//! ```text
//! // @graph 1
//! // @node 3 colour builtin outcome_state <- 0,_
//! <the node's WGSL>
//! // @end
//! ```
//!
//! A marker says the node's id, kind, what occupies it (`none`, `field <name>`, `builtin <id>` or `custom`) and the id
//! feeding each in-port (`_` for none). Values of the settings are the stain's, not the shader's, so they are not in the
//! text.
//!
//! **Reading** ([`open`]) takes the text alone. A block whose code is exactly what the marker's shipped source or
//! field generates is that occupant; any other block is a custom occupant holding the text, so an edit inside one
//! function changes that node and no other. The text has a graph form only if writing what was read gives the text back
//! byte for byte ([`write`]): don't trust the parse alone, a name an author chose can look like our markers. Whatever
//! fails that stays code.
//!
//! The assembled pipeline ([`crate::assemble`]) is a different text: its names are prefixed, its declarations blanked
//! and its baked values written in, none of which can be undone from the text. This one is the editable view; the
//! pipeline is what compiles.

use crate::assemble::{self, Kind, Node, Occupant, Stain};

/// The first line of a graph text.
const HEAD: &str = "// @graph 1";
/// The line that opens a node's block, before its fields.
const NODE: &str = "// @node ";
/// The line that closes a block.
const END: &str = "// @end";

/// One node of a graph text: its id, kind, occupant, and the id feeding each in-port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u32,
    pub kind: Kind,
    pub occupant: Occupant,
    pub inputs: Vec<Option<u32>>,
}

/// What a text is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// A graph: its nodes in text order. Whether the wires fit the ports is for the graph that takes them.
    Graph(Vec<Entry>),
    /// No graph text, but one function of ours and what it needs: one node of `kind` holding `text`.
    Single { kind: Kind, text: String },
    /// No graph form: it stays code, and why.
    Code(String),
}

/// `stain`'s nodes as entries, each numbered by its position.
pub fn entries_of(stain: &Stain) -> Vec<Entry> {
    stain
        .nodes()
        .iter()
        .enumerate()
        .map(|(i, n)| Entry {
            id: u32::try_from(i).expect("a stain's nodes are few"),
            kind: n.kind,
            occupant: n.occupant.clone(),
            inputs: n
                .inputs
                .iter()
                .map(|j| j.map(|j| u32::try_from(j).expect("a stain's nodes are few")))
                .collect(),
        })
        .collect()
}

/// `entries` as a stain: ordered by id, each wire naming the node of that id. The assembler refuses a wire that runs
/// backward in that order.
pub fn stain_of(entries: &[Entry]) -> Result<Stain, assemble::AssembleError> {
    let mut sorted: Vec<&Entry> = entries.iter().collect();
    sorted.sort_by_key(|e| e.id);
    let position = |id: u32| sorted.iter().position(|e| e.id == id);
    let mut nodes = Vec::with_capacity(sorted.len());
    for e in &sorted {
        let mut inputs = Vec::with_capacity(e.inputs.len());
        for i in &e.inputs {
            inputs.push(match i {
                None => None,
                Some(id) => Some(position(*id).ok_or_else(|| {
                    assemble::AssembleError::Wire(format!("a wire from node {id}, which is none"))
                })?),
            });
        }
        nodes.push(Node {
            kind: e.kind,
            occupant: e.occupant.clone(),
            inputs,
        });
    }
    Stain::new(nodes)
}

/// The text of `entries`, or why a node cannot be written: its occupant does not give a source, a name has white space
/// in it, or its code holds a line that is one of the text's own.
pub fn write(entries: &[Entry]) -> Result<String, String> {
    write_tagged(entries, &[])
}

/// [`write`], each entry's occupant tag as `tags` gives it where it gives one: a block edited under a `builtin` tag is
/// custom code, and the text that holds it still says what it was edited from.
fn write_tagged(entries: &[Entry], tags: &[String]) -> Result<String, String> {
    let mut out = format!("{HEAD}\n");
    for (k, e) in entries.iter().enumerate() {
        let (tag, source) = match &e.occupant {
            Occupant::None => ("none".to_owned(), None),
            Occupant::Field(f) => (format!("field {}", word(f)?), source_of(e)?),
            Occupant::BuiltIn(id) => (format!("builtin {}", word(id)?), source_of(e)?),
            Occupant::Custom(_) => ("custom".to_owned(), source_of(e)?),
        };
        let tag = tags.get(k).cloned().unwrap_or(tag);
        out.push_str(&format!("{NODE}{} {} {tag}", e.id, e.kind.name()));
        if !e.inputs.is_empty() {
            let wires: Vec<String> = e
                .inputs
                .iter()
                .map(|i| i.map_or("_".to_owned(), |id| id.to_string()))
                .collect();
            out.push_str(&format!(" <- {}", wires.join(",")));
        }
        out.push('\n');
        if let Some(s) = source {
            if s.lines()
                .any(|l| l == END || l.starts_with(NODE) || l == HEAD)
            {
                return Err(format!(
                    "node {}'s code holds a line of the graph text's own (`{END}`, `{NODE}…`)",
                    e.id
                ));
            }
            out.push_str(&s);
            out.push('\n');
        }
        out.push_str(END);
        out.push('\n');
    }
    Ok(out)
}

/// The occupant's source for the entry's kind.
fn source_of(e: &Entry) -> Result<Option<String>, String> {
    assemble::occupant_source(e.kind, &e.occupant).map_err(|why| format!("node {}: {why}", e.id))
}

/// `name`, which must be one word.
fn word(name: &str) -> Result<&str, String> {
    if name.is_empty() || name.chars().any(char::is_whitespace) {
        Err(format!("`{name}` is no one-word name"))
    } else {
        Ok(name)
    }
}

/// What `text` is: a graph, one node's function, or code that stays code.
pub fn open(text: &str) -> Opened {
    if text.starts_with(HEAD) {
        return match read(text) {
            Ok(entries) => Opened::Graph(entries),
            Err(why) => Opened::Code(why),
        };
    }
    single(text)
}

/// Text with no header: one node, if it defines exactly one of our slot functions and declares what that node takes.
fn single(text: &str) -> Opened {
    let defined = match assemble::defined_functions(text) {
        Ok(d) => d,
        Err(why) => return Opened::Code(why.to_string()),
    };
    let slots: Vec<Kind> = [
        Kind::Source,
        Kind::Colour,
        Kind::Brightness,
        Kind::Combiner,
        Kind::Post,
    ]
    .into_iter()
    .filter(|k| {
        k.slot()
            .is_some_and(|s| defined.iter().any(|d| d.as_str() == s))
    })
    .collect();
    let [kind] = slots[..] else {
        return Opened::Code(format!(
            "the text defines {} of the slot functions; a node defines one",
            slots.len()
        ));
    };
    let checked = assemble::check_slot(kind, text)
        .and_then(|()| assemble::declaration(kind, &Occupant::Custom(text.to_owned())).map(|_| ()));
    match checked {
        Ok(()) => Opened::Single {
            kind,
            text: text.to_owned(),
        },
        Err(why) => Opened::Code(why.to_string()),
    }
}

fn read(text: &str) -> Result<Vec<Entry>, String> {
    let mut rest = text
        .strip_prefix(HEAD)
        .and_then(|r| r.strip_prefix('\n'))
        .ok_or("the header line is not `// @graph 1`")?;
    let mut entries: Vec<Entry> = Vec::new();
    let mut tags: Vec<String> = Vec::new();
    while !rest.is_empty() {
        let (marker, tail) = rest.split_once('\n').ok_or("a marker line has no end")?;
        let fields = marker
            .strip_prefix(NODE)
            .ok_or_else(|| format!("expected a `{NODE}…` line, found `{marker}`"))?;
        let (region, after) = split_block(tail)?;
        // A block with no code is `none`'s; code is the text between the marker and the end line, less the line break
        // `write` puts before it.
        let body = match region {
            "" => None,
            r => Some(
                r.strip_suffix('\n')
                    .ok_or("a block's code has no line end")?,
            ),
        };
        let (entry, tag) = entry(fields, body)?;
        if entries.iter().any(|e| e.id == entry.id) {
            return Err(format!("node {} is in the text twice", entry.id));
        }
        entries.push(entry);
        tags.push(tag);
        rest = after;
    }
    let written = write_tagged(&entries, &tags)?;
    if written != text {
        return Err("the text is not what its graph is written as".to_owned());
    }
    Ok(entries)
}

/// The text up to the first line that is the end line, and what follows that line.
fn split_block(tail: &str) -> Result<(&str, &str), String> {
    let mut at = 0;
    for line in tail.split_inclusive('\n') {
        if line.strip_suffix('\n').unwrap_or(line) == END {
            let after = &tail[at + line.len()..];
            return Ok((&tail[..at], after));
        }
        at += line.len();
    }
    Err("a block has no `// @end` line".to_owned())
}

/// A marker's fields and its code as an entry.
fn entry(fields: &str, body: Option<&str>) -> Result<(Entry, String), String> {
    let (head, wires) = match fields.split_once(" <- ") {
        Some((h, w)) => (h, Some(w)),
        None => (fields, None),
    };
    let mut words = head.split(' ');
    let id: u32 = words
        .next()
        .and_then(|w| w.parse().ok())
        .ok_or("a marker has no node id")?;
    let kind_name = words.next().ok_or("a marker has no kind")?;
    let kind = [
        Kind::Source,
        Kind::Colour,
        Kind::Brightness,
        Kind::Combiner,
        Kind::Post,
        Kind::Out,
    ]
    .into_iter()
    .find(|k| k.name() == kind_name)
    .ok_or_else(|| format!("`{kind_name}` is no node kind"))?;
    let tag = words.next().ok_or("a marker has no occupant")?;
    let arg = words.next();
    if words.next().is_some() {
        return Err(format!("node {id}'s marker has more fields than it takes"));
    }
    let inputs = match wires {
        None => Vec::new(),
        Some(w) => w
            .split(',')
            .map(|i| match i {
                "_" => Ok(None),
                n => n
                    .parse()
                    .map(Some)
                    .map_err(|_| format!("`{n}` is no node id")),
            })
            .collect::<Result<Vec<_>, _>>()?,
    };
    let occupant = match (tag, arg, body) {
        ("none", None, None) => Occupant::None,
        ("custom", None, Some(text)) => Occupant::Custom(text.to_owned()),
        ("field", Some(f), Some(text)) => as_shipped(kind, Occupant::Field(f.to_owned()), text),
        ("builtin", Some(b), Some(text)) => as_shipped(kind, Occupant::BuiltIn(b.to_owned()), text),
        _ => return Err(format!("node {id}'s marker and code do not agree")),
    };
    let tag = match arg {
        Some(a) => format!("{tag} {a}"),
        None => tag.to_owned(),
    };
    Ok((
        Entry {
            id,
            kind,
            occupant,
            inputs,
        },
        tag,
    ))
}

/// `named` where `text` is exactly the source it gives, else the custom occupant of `text`.
fn as_shipped(kind: Kind, named: Occupant, text: &str) -> Occupant {
    match assemble::occupant_source(kind, &named) {
        Ok(Some(source)) if source == text => named,
        _ => Occupant::Custom(text.to_owned()),
    }
}
