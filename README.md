# html5lib-parser

An HTML5 tokenizer and tree builder in Rust. It follows the HTML specification
for tokenization and tree construction, and it runs the html5lib tree
construction cases of the Web Platform Tests.

The parser has no dependencies and holds no document type. It writes into any
tree that implements the `TreeSink` trait, so you can fill your own DOM, an
arena, or the document of a browser engine.

## The fastest and the smallest of the compared parsers

Of the HTML parsers this crate is benchmarked against, it is the fastest on
every input and it keeps the least memory. Measured on one Apple M4 machine, a
release build, over the workloads of `bench/`:

- **2.2 times faster than `html5ever`** and **2.1 times faster than `scraper`**
  on the 1,973 WPT cases: 0.61 us a case, against 1.35 and 1.27.
- **2.1 times faster on 200 real pages** of the WPT corpus: 378 MB/s.
- **38 percent less memory** than `html5ever` for the whole WPT suite, and
  **44 percent less** for an article page of 67 KiB.

The scope of the claim is the two parsers in `bench/`: `html5ever` with its
`RcDom` tree, and `scraper` with its own. Every one of them builds a tree, so
every row does the same job. Memory is the allocator's view. Run `cargo run
--release` in `bench/` to compare on your own machine.

## Status

- 1,973 html5lib tree construction cases, in 62 case files, copied unchanged
  from WPT revision `3d7a5a5` into `tests/tree-construction`. 1,959 of them pass
  in `cargo test`: for each case the parser builds a tree and compares the dump,
  exactly as WPT's own harness does.
- The other 14 cases are marked `#script-on`. They need a JavaScript engine to
  run the script in their input, which this crate does not have, so the test
  skips them and counts them.
- Fragment parsing, the scripting flag, SVG and MathML content, tables,
  templates, and the adoption agency algorithm are implemented.
- Three parts are missing: the `select` insertion mode of the full
  specification, the template insertion mode for table markup, and the full
  named character reference table.
- **Do not parse hostile or untrusted pages with this crate yet.** The missing
  parts are not a defense; they are a gap in the tree the parser builds.

## Performance

The parser is benchmarked against `html5ever` and `scraper` on the same input,
in `bench/` of the repository. Every parser there builds a tree, so every row
does the same job. On one Apple M4 machine, a release build, this parser is the
fastest on every input, and it keeps the least memory:

| Input | Throughput | vs `html5ever` | vs `scraper` | Kept memory | vs `html5ever` |
|---|---:|---:|---:|---:|---:|
| 1,973 WPT cases | 0.61 us a case | 2.2x faster | 2.1x faster | 1637 KiB for the suite | 38% less |
| 200 real pages | 378 MB/s | 2.1x faster | 2.0x faster | — | — |
| article page, 67 KiB | 97 MB/s | 1.6x faster | 1.3x faster | 718 KiB | 44% less |
| misnested formatting | 69 MB/s | 2.0x faster | 1.6x faster | 1293 KiB | 28% less |
| table, 319 KiB | 92 MB/s | 1.6x faster | 1.4x faster | 5179 KiB | 20% less |
| 500 levels of nesting | 21 MB/s | 1.5x faster | 1.4x faster | 167 KiB | 32% less |

The benchmark parses into a tree of its own (`bench/src/tree.rs`), a vector of
72-byte nodes with names shared through a table of the thread and children in a
vector, because the crate writes into any `TreeSink`. A wider tree costs more
memory.

Run `cargo run --release`, `cargo run --release mem` and `cargo run --release
tree` in `bench/` to compare on your own machine.

## Tests

```sh
cargo test
```

`tests/generic_sink.rs` parses into a tree that is not the DOM.
`tests/wpt.rs` runs the WPT cases: it reads `tests/tree-construction/*.dat`,
parses each input into a small vector tree of its own (`tests/support/tree.rs`)
and compares the dump with the expected tree of the case. The test fails when
one case differs, and it names the case file, the case number and the first
lines that differ.

The case files are read-only upstream data. Do not edit them: record a known
failure instead, or fix the parser.

## Use

Install it with `cargo add html5lib-parser`, or add the line by hand:

```toml
[dependencies]
html5lib-parser = "0.1"
```

The crate has no dependencies, so this pulls nothing else in. It needs Rust 1.85
or newer, because the crate is edition 2024: an older compiler stops at once
with `error: edition 2024 requires rustc 1.85 or newer`.

### Parse a page

The parser writes into a tree that you own. Implement `TreeSink` for that tree,
then call one function:

```rust
use html5lib_parser::{parse_into, ParseOptions};

let tree = parse_into(MyTree::new(), "<h1 id=title>Hi</h1><p>One", ParseOptions::default());
```

`parse_into` takes the sink, the input text and the options, and gives the sink
back with the document in it. The parser never allocates a document of its own.

A full sink that you can copy is in `examples/tags.rs`: about 200 lines, nodes in
a `Vec`, and a `print` that shows the tree it built. Run it with:

```sh
cargo run --example tags
```

It prints:

```text
a whole page:
  html
    head
    body
      h1
      p
```

`tests/generic_sink.rs` is a second sink, written as a test.

### Read the result

Everything comes back through the trait, so your tree answers in its own types:

```rust
// The element name and its namespace.
if let Some(name) = tree.element_name(node) {
    println!("{name}");
}

// One attribute by name, and all of them.
let id = tree.attribute(node, "id");
for (prefix, name, value) in tree.attributes(node) {
    println!("{prefix:?} {name}={value}");
}

// A text node holds its text; a parent holds its children.
let text = tree.text(node);
for child in tree.children(node) {
    println!("{child:?}");
}
```

### Parse the content of an element

`parse_fragment_into` parses text as the inside of one element, the way the
`innerHTML` setter does. The context is a tag name, and a namespace prefix when
the element is not HTML:

```rust
use html5lib_parser::{parse_fragment_into, ParseOptions};

let tree = parse_fragment_into(MyTree::new(), "<li>one<li>two", "ul", ParseOptions::default());
```

### Turn scripting on

`ParseOptions` has one field, `scripting`. It is off by default. With scripting
on, a `noscript` element holds raw text; with it off, its children are parsed as
markup.

### Run scripts

The parser never runs a script itself. It calls a hook at the end tag of a
`script` element, and tokenizes the text the hook returns, which is what
`document.write` would add:

```rust
use html5lib_parser::{parse_into_with_scripts, ParseOptions, ScriptRunner};

struct MyRunner;

impl ScriptRunner<MyTree> for MyRunner {
    fn run_script(&mut self, tree: &mut MyTree, source: &str) -> Option<String> {
        // Run `source` against `tree`, and return the written text.
        None
    }
}

let mut runner = MyRunner;
let tree = parse_into_with_scripts(
    MyTree::new(),
    "<script>document.write('<b>hi</b>')</script>",
    ParseOptions::default(),
    &mut runner,
);
```

### Entry points

| Function | What it parses |
|---|---|
| `parse_into` | A whole document, with no script hook |
| `parse_into_with_scripts` | A whole document, and runs its `script` elements through the hook |
| `parse_fragment_into` | The content of one element, as `innerHTML` reads it |

## The `TreeSink` trait

The trait is the whole interface between the parser and a tree:

- create: `create_element`, `create_text`, `create_comment`, `create_doctype`,
  `create_processing_instruction`, `create_contents`
- change: `append_child`, `append_text`, `insert_before`, `remove_child`,
  `set_attribute`
- read: `root`, `parent`, `children`, `element_name`, `element_namespace`,
  `attribute`, `attributes`, `text`, `is_doctype`, `is_contents`

A handle is a `Copy + Eq` type that you choose: a node identifier, an index, or
a pointer. A sink that refuses an operation returns `false`, and the parser
drops that operation, because HTML parsing is error tolerant.

## Namespaces

The crate has its own `Namespace` (`Html`, `Svg`, `MathMl`), so it does not
depend on your node types. Convert it in your sink.

## Releases

Every commit that lands on `main` is released without a hand: the workflow runs
the lints and the 1,973 parser cases, takes the next patch version, commits it
as `release: vX.Y.Z`, tags the commit, publishes the crate to crates.io and
creates a GitHub release with the packaged `.crate` file and notes from the
commits.

The version comes from the registry. The job reads the highest published version
of the crate and takes the next patch, unless `Cargo.toml` already says a higher
one: raise `version` there by hand to choose a minor or a major version.

A version tag pushed by hand, such as `v0.2.0`, runs
`.github/workflows/release.yml`: it checks that the tag matches `Cargo.toml`,
runs the same checks, publishes the crate and creates the release. A version
with a dash, such as `v0.2.0-rc.1`, is a prerelease.

Both paths need the `CARGO_REGISTRY_TOKEN` secret of the repository. A published
version never changes, so a fix is a new version.

## Why this crate exists

I build this parser because I want the fastest web engine in the world.

That engine is Zip, a browser engine in Rust with its own shell for macOS. A
browser spends much of its life reading HTML, so the parser is the first place
where speed is won or lost. The tree it builds is what the style, layout and
script stages all walk: a slow parser makes every stage after it slower.

So the parser is a brick of Zip that stands alone. It has its own repository, its
own suite and no dependency on the rest of the engine, and the benchmark in
`bench/` measures it against the Rust parsers people use today, on the same input
and the same work. It reads these pages faster and takes less memory than
`html5ever` and `scraper`. The numbers are on this page, not in a claim.

The same rule holds for the next bricks, such as the URL parser and the selector
matcher: one part, one suite, one measurement. Speed is easy to claim and hard to
keep, so every brick keeps its own number.

Zip is not a working browser yet. The parser is ready to use, and it is the first
stone of the engine I want.

## License

MIT. See [LICENSE](LICENSE).
