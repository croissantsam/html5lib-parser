//! What a tree costs, apart from the parser.
//!
//! Every parser writes into its own tree, so a benchmark that compares the
//! parsers also compares the trees. This module measures the tree alone: the
//! nodes it makes for the same cases, and the time of four operations that a
//! browser does all the time: read an attribute by name, walk the children of a
//! node, insert a node before a reference, and remove it again.
//!
//! The operations use each tree's own primitive, because that is the cost its
//! user pays:
//!
//! | Tree | attribute | children | insert before | remove |
//! |---|---|---|---|---|
//! | bench tree | `TreeSink::attribute` | `Tree::children_of` | `TreeSink::insert_before` | `TreeSink::remove_child` |
//! | `RcDom` | `attrs.borrow()` find | `children.borrow()` | `children.borrow_mut().insert(0, ..)` | `children.borrow_mut().remove(0)` |
//! | scraper | `Element::attr` | `NodeRef::children` | `NodeMut::insert_id_before` | `NodeMut::detach` |

use std::cell::RefCell;
use std::hint::black_box;
use std::time::Instant;

use html5ever::tendril::TendrilSink;
use html5ever::{parse_document, ParseOpts};
use html5lib_parser::{parse_into, ParseOptions, TreeSink};
use markup5ever_rcdom::{Handle, Node, NodeData, RcDom};
use scraper::Html as ScraperHtml;
use scraper::Node as ScraperNode;

use crate::tree::Tree;

/// How long one batch of an operation runs, in seconds.
const BATCH_SECONDS: f64 = 0.05;

/// How many batches one measurement takes. The median of them is reported.
const BATCHES: usize = 5;

/// The cost of one tree on the cases.
pub struct Report {
    /// Name of the parser that made the tree.
    pub parser: &'static str,
    /// Number of nodes in all trees.
    pub nodes: usize,
    /// Nanoseconds to read an attribute by name.
    pub attribute: f64,
    /// Nanoseconds to walk the children of a node.
    pub children: f64,
    /// Nanoseconds to insert a node before a reference.
    pub insert: f64,
    /// Nanoseconds to remove an attached node.
    pub remove: f64,
}

/// Measures the tree of every parser on `cases`.
pub fn run(cases: &[String]) -> Vec<Report> {
    vec![ours(cases), rcdom(cases), scraper_tree(cases)]
}

/// Runs `op` for one batch and returns its seconds and its round count.
fn time_batch(mut op: impl FnMut() -> usize) -> (f64, usize) {
    let mut rounds = 0;
    let mut sum = 0_usize;
    let start = Instant::now();
    loop {
        sum = sum.wrapping_add(op());
        rounds += 1;
        if start.elapsed().as_secs_f64() >= BATCH_SECONDS {
            break;
        }
    }
    let seconds = start.elapsed().as_secs_f64();
    black_box(sum);
    (seconds, rounds)
}

/// Runs `op` `rounds` times and returns its seconds.
fn run_rounds(rounds: usize, mut op: impl FnMut() -> usize) -> f64 {
    let start = Instant::now();
    let mut sum = 0_usize;
    for _ in 0..rounds {
        sum = sum.wrapping_add(op());
    }
    let seconds = start.elapsed().as_secs_f64();
    black_box(sum);
    seconds
}

/// Returns the median of the samples.
fn median(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(|left, right| left.total_cmp(right));
    samples[samples.len() / 2]
}

/// Runs `op` over `targets` items and returns the median nanoseconds per item.
///
/// One batch is short, so a single run is too noisy: the median of five
/// batches of 50 milliseconds is stable to a few percent.
fn nanos_per_item(targets: usize, mut op: impl FnMut() -> usize) -> f64 {
    let items = targets.max(1) as f64;
    let samples = (0..BATCHES)
        .map(|_| {
            let (seconds, rounds) = time_batch(&mut op);
            seconds / (rounds as f64 * items)
        })
        .collect();
    median(samples) * 1e9
}

/// Times an insert pass and a remove pass that alternate, and returns the
/// nanoseconds per item of each.
fn nanos_for_insert_remove(
    targets: usize,
    mut insert: impl FnMut() -> usize,
    mut remove: impl FnMut() -> usize,
) -> (f64, f64) {
    let items = targets.max(1) as f64;
    let mut inserts = Vec::with_capacity(BATCHES);
    let mut removes = Vec::with_capacity(BATCHES);
    for _ in 0..BATCHES {
        // The remove pass runs as many rounds as the insert pass, so every
        // node that went in comes out and the tree ends each batch as it
        // started.
        let (seconds, rounds) = time_batch(&mut insert);
        inserts.push(seconds / (rounds as f64 * items));
        let seconds = run_rounds(rounds, &mut remove);
        removes.push(seconds / (rounds as f64 * items));
    }
    (median(inserts) * 1e9, median(removes) * 1e9)
}

fn ours(cases: &[String]) -> Report {
    let trees = RefCell::new(
        cases
            .iter()
            .map(|case| parse_into(Tree::new(), case, ParseOptions::default()))
            .collect::<Vec<Tree>>(),
    );
    let nodes: usize = trees.borrow().iter().map(Tree::len).sum();

    let mut attributes = Vec::new();
    let mut walk = Vec::new();
    let mut parents = Vec::new();
    for (index, tree) in trees.borrow().iter().enumerate() {
        for node in 0..tree.len() as u32 {
            walk.push((index, node));
            if let Some(name) = tree.first_attribute_name(node) {
                attributes.push((index, node, name.to_owned()));
            }
            if let Some(&first) = tree.children_of(node).first() {
                parents.push((index, node, first));
            }
        }
    }

    let attribute = nanos_per_item(attributes.len(), || {
        let trees = trees.borrow();
        let mut found = 0;
        for (index, node, name) in &attributes {
            if TreeSink::attribute(&trees[*index], *node, name).is_some() {
                found += 1;
            }
        }
        found
    });
    let children = nanos_per_item(walk.len(), || {
        let trees = trees.borrow();
        let mut count = 0;
        for (index, node) in &walk {
            count += trees[*index].children_of(*node).len();
        }
        count
    });

    let markers: Vec<u32> = {
        let mut trees = trees.borrow_mut();
        parents
            .iter()
            .map(|(index, ..)| trees[*index].create_text("x"))
            .collect()
    };
    let (insert, remove) = nanos_for_insert_remove(
        parents.len(),
        || {
            let mut trees = trees.borrow_mut();
            let mut inserted = 0;
            for ((index, parent, reference), marker) in parents.iter().zip(&markers) {
                if trees[*index].insert_before(*parent, *marker, Some(*reference)) {
                    inserted += 1;
                }
            }
            inserted
        },
        || {
            let mut trees = trees.borrow_mut();
            let mut removed = 0;
            for ((index, parent, _), marker) in parents.iter().zip(&markers) {
                if trees[*index].remove_child(*parent, *marker) {
                    removed += 1;
                }
            }
            removed
        },
    );

    Report {
        parser: "html5lib-parser",
        nodes,
        attribute,
        children,
        insert,
        remove,
    }
}

fn rcdom(cases: &[String]) -> Report {
    let doms: Vec<RcDom> = cases
        .iter()
        .map(|case| parse_document(RcDom::default(), ParseOpts::default()).one(case.as_str()))
        .collect();

    let mut nodes = 0;
    let mut attributes: Vec<(usize, Handle, String)> = Vec::new();
    let mut walk: Vec<(usize, Handle)> = Vec::new();
    let mut parents: Vec<(usize, Handle, Handle)> = Vec::new();
    for (index, dom) in doms.iter().enumerate() {
        let mut stack = vec![dom.document.clone()];
        while let Some(handle) = stack.pop() {
            nodes += 1;
            walk.push((index, handle.clone()));
            if let NodeData::Element { attrs, .. } = &handle.data {
                if let Some(attribute) = attrs.borrow().first() {
                    attributes.push((index, handle.clone(), attribute.name.local.to_string()));
                }
            }
            let children = handle.children.borrow();
            if let Some(first) = children.first() {
                parents.push((index, handle.clone(), first.clone()));
            }
            for child in children.iter() {
                stack.push(child.clone());
            }
        }
    }

    let attribute = nanos_per_item(attributes.len(), || {
        let mut found = 0;
        for (_, handle, name) in &attributes {
            if let NodeData::Element { attrs, .. } = &handle.data {
                let found_here = attrs.borrow().iter().any(|attribute| {
                    let local: &str = attribute.name.local.as_ref();
                    local == name
                });
                if found_here {
                    found += 1;
                }
            }
        }
        found
    });
    let children = nanos_per_item(walk.len(), || {
        let mut count = 0;
        for (_, handle) in &walk {
            count += handle.children.borrow().len();
        }
        count
    });

    // One marker per parent, so an insert moves its own node and not a shared
    // one, as the other trees do.
    let markers: Vec<Handle> = parents
        .iter()
        .map(|_| {
            Node::new(NodeData::Text {
                contents: RefCell::new("x".into()),
            })
        })
        .collect();
    let (insert, remove) = nanos_for_insert_remove(
        parents.len(),
        || {
            let mut inserted = 0;
            for ((_, handle, _), marker) in parents.iter().zip(&markers) {
                handle.children.borrow_mut().insert(0, marker.clone());
                inserted += 1;
            }
            inserted
        },
        || {
            let mut removed = 0;
            for (_, handle, _) in &parents {
                handle.children.borrow_mut().remove(0);
                removed += 1;
            }
            removed
        },
    );

    Report {
        parser: "html5ever + rcdom",
        nodes,
        attribute,
        children,
        insert,
        remove,
    }
}

fn scraper_tree(cases: &[String]) -> Report {
    let docs = RefCell::new(
        cases
            .iter()
            .map(|case| ScraperHtml::parse_document(case))
            .collect::<Vec<ScraperHtml>>(),
    );

    let mut nodes = 0;
    let mut attributes = Vec::new();
    let mut walk = Vec::new();
    let mut parents = Vec::new();
    for (index, doc) in docs.borrow().iter().enumerate() {
        for node in doc.tree.nodes() {
            nodes += 1;
            walk.push((index, node.id()));
            if let ScraperNode::Element(element) = node.value() {
                if let Some((name, _)) = element.attrs.first() {
                    attributes.push((index, node.id(), name.local.to_string()));
                }
            }
            if let Some(first) = node.first_child() {
                parents.push((index, node.id(), first.id()));
            }
        }
    }

    let attribute = nanos_per_item(attributes.len(), || {
        let mut found = 0;
        let docs = docs.borrow();
        for (index, id, name) in &attributes {
            if let Some(node) = docs[*index].tree.get(*id) {
                if let ScraperNode::Element(element) = node.value() {
                    if element.attr(name).is_some() {
                        found += 1;
                    }
                }
            }
        }
        found
    });
    let children = nanos_per_item(walk.len(), || {
        let mut count = 0;
        let docs = docs.borrow();
        for (index, id) in &walk {
            if let Some(node) = docs[*index].tree.get(*id) {
                count += node.children().count();
            }
        }
        count
    });

    // One marker per parent, appended to the root before the timed region.
    let markers: Vec<_> = {
        let mut docs = docs.borrow_mut();
        parents
            .iter()
            .map(|(index, ..)| {
                let doc = &mut docs[*index];
                let root = doc.tree.root().id();
                doc.tree
                    .get_mut(root)
                    .expect("the root of a parsed tree")
                    .append(ScraperNode::Text(scraper::node::Text { text: "x".into() }))
                    .id()
            })
            .collect()
    };

    let (insert, remove) = nanos_for_insert_remove(
        parents.len(),
        || {
            let mut docs = docs.borrow_mut();
            let mut inserted = 0;
            for ((index, _, reference), marker) in parents.iter().zip(&markers) {
                let doc = &mut docs[*index];
                if let Some(mut node) = doc.tree.get_mut(*reference) {
                    node.insert_id_before(*marker);
                    inserted += 1;
                }
            }
            inserted
        },
        || {
            let mut docs = docs.borrow_mut();
            let mut removed = 0;
            for ((index, ..), marker) in parents.iter().zip(&markers) {
                let doc = &mut docs[*index];
                if let Some(mut node) = doc.tree.get_mut(*marker) {
                    node.detach();
                    removed += 1;
                }
            }
            removed
        },
    );

    Report {
        parser: "scraper",
        nodes,
        attribute,
        children,
        insert,
        remove,
    }
}
