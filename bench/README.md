# HTML parser benchmark

Compares `html5lib-parser` with other Rust HTML parsers on the same input. Each
parser reads the same text and builds its own tree, or runs its own tokenizer
when it has no tree.

```sh
cd bench
cargo run --release                       # every workload, speed
cargo run --release mem                   # memory kept and peak, by parser
cargo run --release tree                  # nodes, bytes and operations of each tree
cargo run --release nested                # one workload, by name
BENCH_DEPTH=1000 cargo run --release nested
BENCH_PARSER=html5lib-parser cargo run --release article   # one parser only
BENCH_CORPUS=/path/to/pages cargo run --release            # own set of pages
```

This directory is a separate Cargo workspace: it is not part of the crate
build, and it is not published.

## Parsers

| Name | What it does |
|---|---|
| `html5lib-parser` | The crate of this repository, into the bench tree |
| `html5ever + rcdom` | Servo's parser, into its reference tree |
| `scraper` | A popular parser, built on `html5ever` with its own tree |
| `html5gum` | A tokenizer only: no tree, so it is a reference, not a rival |

Versions: `html5ever` 0.40.1, `markup5ever_rcdom` 0.40.1, `scraper` 0.29.0,
`html5gum` 0.9.2.

## The tree the crate parses into

`src/tree.rs` is a tree of the shape a browser document has: nodes in a vector,
names in `Box<str>`, attributes behind one box, children in a vector, and a text
node is a `String` that grows in place. The crate writes only through its
`TreeSink` trait, so the benchmark can use this tree and no browser document.

A node of it is 72 bytes, and the memory numbers below are the parse with this
tree alive. A tree with wider nodes costs more; the point of these numbers is
the parser and a tree of this size, not a particular engine.

## Method

- One thread, `--release`, 2 seconds per parser and workload.
- Throughput is megabytes of input text per second, so a faster number means
  less CPU time for the same page.
- The result of every parse is passed to `std::hint::black_box`, so the
  optimizer cannot drop the work.
- Memory comes from a counting global allocator: `kept` is the bytes still
  allocated with the tree alive, `peak` is the highest total reached during the
  parse.
- The machine is not isolated: other programs can run at the same time. Read the
  numbers as a guide, not as a precise measurement. Run twice before you trust a
  difference of a few percent.

## Workloads

The first two workloads come from the Web Platform Tests, so the benchmark
measures the parser on the cases the project runs for conformance.

- **WPT tree construction cases**: all 1,973 `#data` inputs of the html5lib tree
  construction suite in `tests/tree-construction`, the same cases `cargo test`
  runs. Each input is small (76 KiB for the suite), so read the `us/input`
  column more than the MB/s one. A fragment case is parsed as a document here:
  the context element changes the tree, not the work, and every parser gets the
  same text. The suite memory table below parses all of them and keeps every
  tree alive.
- **WPT dom corpus**: 200 real `.html` files from a WPT checkout, parsed one by
  one. `BENCH_CORPUS` points at another directory of `.html` files; without it
  the bench looks for the checkout of the engine project next to this one, and
  skips the workload when it finds none.
- **article**: a generated page with sections, text, links, inline formatting
  and lists, 67.6 KiB.
- **adoption agency**: 2,000 misnested `<b><i><u><s>` runs, 62.5 KiB. Every
  close tag runs the adoption agency algorithm.
- **table**: 2,000 rows of 10 cells, 319.3 KiB.
- **nested**: 500 levels of `<div><span><em>`, 16.1 KiB. The depth is set by
  `BENCH_DEPTH`.

## Speed

Apple M4, rustc 1.97.1, 2026-12-13. MB/s, higher is better.

| Workload | html5lib-parser | html5ever + rcdom | scraper | html5gum (tokens) |
|---|---:|---:|---:|---:|
| WPT cases, MB/s | **46.4** | 28.7 | 29.1 | 88.1 |
| WPT cases, us per case | **0.86** | 1.38 | 1.36 | 0.45 |
| WPT dom corpus | **272.3** | 173.2 | 175.8 | 300.5 |
| article | 61.9 | 58.9 | **69.0** | 117.8 |
| adoption agency | **46.4** | 34.3 | 39.4 | 84.6 |
| table | 61.4 | 54.4 | 60.1 | 107.3 |
| nested (depth 500) | **18.8** | 13.3 | 13.7 | 104.6 |

What the numbers say:

- On the WPT cases, the work the project is held to, the parser handles a case
  in 0.86 us against 1.38 us for `html5ever` and 1.36 us for `scraper`: 1.6
  times faster than both.
- On the real pages of the WPT corpus it is 1.6 times faster.
- On misnested formatting it is 1.35 times faster, on a table 1.13 times and on
  deep nesting 1.4 times faster than `html5ever`.
- On an article-shaped page it is 5 percent ahead of `html5ever`, and `scraper`
  stays 12 percent ahead. `html5gum` shows that most of that time is tokenizing,
  not tree building: `scraper` uses the same `html5ever` tokenizer.
- `html5gum` tokenizes at 1.1 to 5.5 times the speed of a full parse, so the
  tree construction is the larger half of the work.

## Memory

Apple M4, rustc 1.97.1, 2026-12-13. KiB still allocated with the tree alive,
and the peak during the parse. Lower is better.

| Workload | html5lib-parser kept | peak | html5ever kept | peak | scraper kept | peak |
|---|---:|---:|---:|---:|---:|---:|
| WPT cases (1,973) | **1671.2** | **1671.3** | 2633.2 | 2634.0 | 2862.0 | 2862.8 |
| article (67 KiB) | **710.8** | **711.0** | 1289.8 | 1290.6 | 1116.8 | 1117.6 |
| adoption agency (62 KiB) | **1300.7** | **1300.9** | 1786.9 | 1849.9 | 2240.0 | 2303.0 |
| table (319 KiB) | **5222.4** | **5222.5** | 6470.1 | 6789.9 | 8192.1 | 8511.9 |
| nested (16 KiB) | **171.9** | **180.0** | 246.9 | 279.5 | 256.1 | 288.7 |

The WPT row is the whole suite at once: every case is parsed and every tree
stays alive, so it is the memory of a run of the suite. That is 0.85 KiB a case
against 1.33 for `html5ever` and 1.45 for `scraper`.

The crate keeps 19 to 45 percent less than `html5ever` on the other inputs, and
less than `scraper` everywhere. Three choices carry most of it:

- A node is 72 bytes: short names are a `Box<str>`, attributes sit behind one
  box, and a doctype carries no payload it never shows.
- Appending a child does not walk up the tree to look for a cycle when the child
  has no children, which is the case for every element the parser makes.
- Text is one `String` per run, and adjacent runs grow it in place.

## The tree itself

A parse builds a tree, and the tree is part of what a page costs. This mode
measures the trees alone on the 1,973 WPT cases: how many nodes each one makes,
the bytes it keeps for the whole suite divided by the nodes, and four operations
that a browser runs all the time.

| Tree | nodes | bytes per node | attribute ns | children ns | insert ns | remove ns |
|---|---:|---:|---:|---:|---:|---:|
| html5lib-parser | 14,736 | **116.1** | 5.2 | **0.9** | **1.5** | 1.7 |
| html5ever + rcdom | 14,269 | 184.4 | **4.7** | 1.2 | 30.7 | 27.8 |
| scraper | 14,681 | 199.6 | 9.5 | 1.3 | 5.1 | **1.2** |

The three trees make about the same number of nodes, so the number to read is
the bytes per node: the parser's tree is 37 percent smaller than `RcDom` and 42
percent smaller than scraper's, which is the same gap the memory table shows.

The operations, each with the tree's own primitive:

- **attribute**: find an attribute by name on an element that has it.
- **children**: walk the children of a node.
- **insert**: put a node before the first child of a parent.
- **remove**: take that node out again, and put it back each round.

The trees are not equally good at all four. The bench tree wins insert and
remove because its nodes sit in one vector, so a write goes to a warm cache
line; `RcDom` pays about 30 ns for the same insert because every node is a
separate `Rc` allocation, and the walk jumps between them. scraper, an arena
too, is close to the bench tree for insert, and wins remove.

Read the nanosecond columns with care: they come from the median of five
batches of 50 milliseconds, and they still move by 10 to 30 percent between
runs, more than the byte columns.

What this mode does not measure: selector matching, serialization, script
access, or the DOM API a page sees. It measures the shape of the tree and four
basic operations.

## Deep nesting

The tokenizer and tree builder walk the stack of open elements on each block
start tag, as the specification asks. Throughput falls with depth, and
`html5ever` falls faster:

| Depth | html5lib-parser MB/s | html5ever + rcdom MB/s |
|---:|---:|---:|
| 125 | 40.8 | 28.1 |
| 250 | 29.7 | 19.7 |
| 500 | 19.0 | 13.3 |
| 1,000 | 11.2 | 8.4 |

## The tokenizer on an article

A sample of the article run puts about a quarter of the time in the tokenizer:
start tag and attribute scanning, the text scan and character reference
decoding. Three changes took that share down:

- The tokenizer returns straight to the text scan when the next byte is not `<`,
  so a text run costs one compare instead of seven prefix tests.
- An unquoted attribute value is scanned as a slice and decoded once, instead of
  being copied into a `String` and then decoded into a second one.
- Whitespace between an attribute name, `=` and its value is skipped on bytes.

## Limits of the comparison

- `scraper` and `html5ever` build different trees, so part of the difference is
  the tree, not the tokenizer or the tree construction rules.
- `html5gum` only tokenizes. It is here to show the cost of tree building.
- Memory is the allocator's view: it sees the bytes the program asks for, not
  the `malloc` header that macOS adds.
- No network, no CSS, no script: only the parse of one string.
