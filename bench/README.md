# HTML parser benchmark

Compares `html5lib-parser` with other Rust HTML parsers on the same input. Each
parser reads the same text and builds its own tree, or runs its own tokenizer
when it has no tree.

```sh
cd bench
cargo run --release                       # every workload, speed
cargo run --release mem                   # memory kept and peak, by parser
cargo run --release tree                  # nodes, bytes and operations of each tree
cargo run --release allocs                # allocator calls per input, by parser
cargo run --release nested                # one workload, by name
BENCH_DEPTH=1000 cargo run --release nested
BENCH_PARSER=html5lib-parser cargo run --release article   # one parser only
BENCH_CORPUS=/path/to/pages cargo run --release            # own set of pages
BENCH_ALLOC_TRACE=40000 cargo run --release article        # backtrace of one allocation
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
names shared through one table of the thread, attributes behind one box,
children in a vector, and a text node is a `String` that grows in place. The
crate writes only through its `TreeSink` trait, so the benchmark can use this
tree and no browser document.

A name is interned in one table of 1,024 slots: a page repeats a few dozen
names, so an element pays a hash and a compare instead of an allocation. The
table holds 16 KiB, starts again empty when it fills, and never grows past that.

A node of it is 72 bytes, and the memory numbers below are the parse with this
tree alive. A tree with wider nodes costs more; the point of these numbers is
the parser and a tree of this size, not a particular engine.

## Method

- One thread, `--release`, 2 seconds per parser and workload. Each run is
  timed pass by pass and the fastest pass is reported: a machine changes its
  clock speed while it works, and the fastest pass is the one least disturbed.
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
| WPT cases, MB/s | **64.4** | 29.6 | 31.1 | 87.2 |
| WPT cases, us per case | **0.62** | 1.34 | 1.27 | 0.45 |
| WPT dom corpus | **373.1** | 179.5 | 187.6 | 306.7 |
| article | **96.6** | 60.4 | 72.4 | 121.7 |
| adoption agency | **69.1** | 34.4 | 41.7 | 82.0 |
| table | **92.5** | 54.8 | 64.7 | 109.2 |
| nested (depth 500) | **21.4** | 14.7 | 15.4 | 104.7 |

What the numbers say:

- On the WPT cases, the work the project is held to, the parser handles a case
  in 0.62 us against 1.34 us for `html5ever` and 1.27 us for `scraper`: 2.1 times
  faster than both.
- On the real pages of the WPT corpus it is 2.1 times faster than both.
- On misnested formatting it is 2.0 times faster, on a table 1.7 times and on
  deep nesting 1.5 times faster than `html5ever`.
- On an article-shaped page it is 1.6 times faster than `html5ever` and 1.3
  times faster than `scraper`.
- `html5gum` tokenizes 1.3 times faster than this parser parses an article, and
  1.4 times faster on the cases, but it builds no tree: the tree building is
  still most of the work. On the corpus it is slower than the full parse.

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
stays alive, so it is the memory of a run of the suite. That is 0.83 KiB a case
against 1.33 for `html5ever` and 1.45 for `scraper`.

The name table counts once per run, which is why the article row went up by
about 7 KiB when names became shared: a single page pays the 16 KiB table and
gets little back, while a run of many pages gets the names for free.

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
| html5lib-parser | 14,736 | **113.0** | **3.2** | **0.9** | **1.5** | 1.7 |
| html5ever + rcdom | 14,269 | 184.4 | 3.6 | 1.1 | 25.0 | 22.4 |
| scraper | 14,681 | 199.6 | 8.9 | 1.3 | 5.0 | **1.1** |

The three trees make about the same number of nodes, so the number to read is
the bytes per node: the parser's tree is 37 percent smaller than `RcDom` and 42
percent smaller than scraper's, which is the same gap the memory table shows.

The operations, each with the tree's own primitive:

- **attribute**: find an attribute by name on an element that has it.
- **children**: walk the children of a node.
- **insert**: put a node before the first child of a parent.
- **remove**: take that node out again, and put it back each round.

The bench tree wins four of the five numbers. Its nodes sit in one vector, so a
write lands in a warm cache line: `RcDom` pays 25 ns for the same insert because
every node is a separate `Rc` allocation. A name is shared like `RcDom` shares
its names, and the attribute read compares the bytes first and folds case only
when they differ.

`remove` is the one number another tree wins. scraper's tree keeps children in a
linked list, so taking one out is constant time, while this tree removes from a
`Vec` and moves the children after it. The trade goes the other way for the walk,
where the vector wins, and for the size of a node: 116 bytes against 200. The gap
is 0.5 ns, and the test a browser runs far more often, walking and appending, is
the one this tree wins.

Read the nanosecond columns with care: they come from the median of five
batches of 50 milliseconds, and they still move by 10 to 30 percent between
runs, more than the byte columns.

What this mode does not measure: selector matching, serialization, script
access, or the DOM API a page sees. It measures the shape of the tree and four
basic operations.

## Allocations

A parse that asks the allocator less usually runs faster, so the bench counts
allocator calls too. The number is per input, on the second pass, so the first
pass has warmed the allocator.

| Workload | html5lib-parser | html5ever + rcdom | scraper |
|---|---:|---:|---:|
| WPT cases | **15.5** | 21.6 | 9.8 |
| WPT dom corpus | 92.2 | 83.0 | 40.3 |
| article | 17,442 | 12,711 | 1,502 |
| adoption agency | **18,032** | 18,070 | 32 |
| table | 90,037 | 68,190 | 23 |
| nested | 3,526 | 3,034 | 26 |

Two changes brought the article down from 34,526 calls to 17,442, and with it
from 62 to 97 MB/s. A token borrows its text and its names from the input
instead of copying them into a `String`. An element name is then shared through
the table of the thread instead of being allocated for every element, which also
brings the WPT cases under `html5ever`, 15.5 calls against 21.6.

The column is still not one the crate wins outright: scraper's tree takes one
block for the whole document, and `html5ever` needs fewer calls per article. It
is here to explain the speed.

## Deep nesting## Deep nesting

The tokenizer and tree builder walk the stack of open elements on each block
start tag, as the specification asks. Throughput falls with depth, and
`html5ever` falls faster:

| Depth | html5lib-parser MB/s | html5ever + rcdom MB/s |
|---:|---:|---:|
| 125 | 49.7 | 31.3 |
| 250 | 34.0 | 23.4 |
| 500 | 21.2 | 15.3 |
| 1,000 | 12.0 | 8.9 |

## The tokenizer on an article

A sample of the article run puts about a quarter of the time in the tokenizer:
start tag and attribute scanning, the text scan and character reference
decoding. Four changes took that share down:

- A token borrows its text, its tag names and its attribute names and values
  from the input, and copies only what it must change: a name with an uppercase
  letter, a value with a character reference, text with a NUL or a CR. A common
  token now allocates nothing.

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
