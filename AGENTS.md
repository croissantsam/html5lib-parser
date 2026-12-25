# html5lib-parser

## Responsibility

HTML tokenizer and tree builder. It turns HTML text into a tree through the
`TreeSink` trait, so the parser holds no document type of its own. The `zip-dom`
document is one sink: `zip-dom` implements the trait and calls this crate. No
CSS, layout, networking, I/O or
engine policy belongs here. The crate never executes a script: it calls the hook
that the caller supplies.

This crate is a brick of the project: one spec area, one suite, no engine
dependency. It is also the public face of the project: it has no dependencies,
and it is published on crates.io. Keep it that way. It lives in its own
repository, and the engine of the project uses it through a path dependency.

This repository belongs to the project. Its code, tests and docs are editable
and pushable: it is not read-only vendor code. Only the WPT case files under
`tests/tree-construction` are upstream data.

## Public API

- `parse_into`: parses a string into any sink and returns it. It starts at
  `TreeSink::root` and runs no script.
- `parse_into_with_scripts`: parses into a sink and runs its scripts through a
  `ScriptRunner` hook. The parser calls the hook with the sink and the script
  text at the end tag of a `script` element, and tokenizes the text the hook
  returns (`document.write` output) where the script ended.
- `parse_fragment_into`: parses the content of one context element, as an
  `innerHTML` setter does. The context is a tag name such as `div`, or a
  foreign element written as `svg path`. The returned sink holds the fragment
  children directly, because a fragment has no document structure. A `template`
  context keeps its children in a contents node, and the first token picks the
  mode of that content, so `<td>` survives and starts the row rules.
- `ParseOptions`: the scripting flag. With scripting on, `noscript` holds raw
  text; with scripting off, its children are markup.
- `TreeSink`: the tree interface. It creates, attaches and reads nodes, and the
  parser uses nothing else. A sink for any tree implements it.
- `Namespace`: the parser's own `Html`, `Svg` and `MathMl`. A sink converts it
  to its own namespace type.
- `ScriptRunner<S>`: the hook that runs one script. A closure that takes
  `&mut S` and the source, and returns the written text, implements it.

Everything else is private to the crate.

## Module layout

| File | Responsibility |
|---|---|
| `lib.rs` | Crate docs, module declarations, re-exports |
| `sink.rs` | `TreeSink`, `Namespace`, and the sink for a mutable reference |
| `token.rs` | The `Token` type |
| `character_references/mod.rs` | Named, numeric and hex character reference decoding |
| `character_references/table.rs` | Generated WHATWG named reference table (do not edit) |
| `raw_text.rs` | Raw text and RCDATA element matching and end scanning |
| `tokenizer/mod.rs` | Tokenizer state, cursor, comments, doctype, raw text, main loop |
| `tokenizer/tag.rs` | Start tag, end tag and attribute value scanning |
| `tree_builder/mod.rs` | `parse_document`, open element stack, scope and DOM helpers |
| `tree_builder/modes.rs` | Before head, in head and after head handlers |
| `tree_builder/template.rs` | Template element and contents, the in template mode, foster target |
| `tree_builder/frameset.rs` | Body replacement, the frameset and after frameset modes |
| `tree_builder/after_body.rs` | After body and after after body modes |
| `tree_builder/body.rs` | In body handlers, formatting start tags |
| `tree_builder/formatting.rs` | List of active formatting elements and reconstruction |
| `tree_builder/adoption.rs` | Adoption agency algorithm, including the furthest-block step |
| `tree_builder/foreign.rs` | SVG and MathML names, integration points, breakouts |
| `tree_builder/fragment.rs` | Fragment setup, the context mode and the finished tree |
| `tree_builder/table.rs` | Table insertion modes and foster parenting |
| `tree_builder/rules.rs` | Element predicates: void, heading, formatting, scope, block, whitespace, optional end tags |
| `tree_builder/select.rs` | Select and "in select in table" insertion modes |

Keep each file under roughly 400 lines. Split by responsibility, not by line
count.

## Invariants

- The tokenizer never fails on input. Malformed markup produces tokens that the
  tree builder can consume; the parser is error tolerant by design.
- Raw text belongs to HTML elements. The tokenizer sets it for a start tag, and
  the tree builder cancels it when the element is foreign, so an SVG `title`
  keeps its children as markup.
- A foreign element has no HTML name: the scope checks, the implied end tags and
  the table parts count HTML elements only. `TreeBuilder::element_name` returns
  `None` for them.
- The foreign rules take every token while the current node is foreign, except a
  start tag or a character token at an integration point: those are HTML again.
  An end tag at an integration point stays foreign, so `</foreignObject>` closes
  the element.
- An end tag in foreign content pops the element it names. When the walk reaches
  an HTML element first, the body rules take the token, and a special element
  above the target ignores it.
- A breakout start tag pops the foreign elements above an HTML element or an
  integration point, so the tag is inserted inside that integration point.
- The parser adjusts the foreign attributes of the specification's list: the
  prefix and the local name are stored apart, so a dump shows `xlink href` and
  `xml lang`. The pinned corpus keeps `xml:base` as one name.
- A fragment's stack bottom is its context clone. A mode that would pop that
  clone ignores the token and keeps its mode, and fostered content goes into the
  fragment when the open table is the clone.
- The parser writes only through `TreeSink`. Every node handle is
  `TreeSink::Node`, so a tree that is not the DOM parses the same input the same
  way.
- Text is appended through `TreeSink::append_text`, so adjacent text merges into
  one node.
- The parser never runs a script. With a `ScriptRunner` it records the source of
  the open `script` element, calls the hook when that element's end tag or the
  end of the input arrives, and inserts the returned text into the tokenizer at
  that point. The hook is a separate argument and not a `ParseOptions` field,
  because the parser owns the document and `ParseOptions` stays `Copy`.
- The tokenizer produces one text token per run of characters, whitespace
  included. A mode that keeps the whitespace where it is and moves the rest of
  the run elsewhere splits the run with `split_leading_whitespace`. The table
  modes do not split: a run that holds any other character is fostered whole,
  so the text keeps its leading and trailing spaces.
- A `<![CDATA[ ... ]]>` section reaches the tree builder as a comment token with
  a leading NUL marker. It is text when the adjusted current node is not an HTML
  element, even at an HTML integration point, and a bogus comment elsewhere. The
  tokenizer ends the section at `]]>`, so `<` and `>` stay inside it.
- A NUL in foreign text becomes U+FFFD and does not rule out a frameset; a NUL
  at an HTML integration point is dropped like body text. Only a non-NUL,
  non-whitespace character clears the frameset-ok flag there.
- The tokenizer normalizes CR and CRLF to LF before it produces a token, and a
  `pre` or `listing` element drops one newline that directly starts its content.
- The open element stack is never empty: the `html` element is created before
  any body content is handled.
- Element and attribute names reach the DOM lowercase, and the document root is
  never attached as a child.
- A repeated `html` or `body` start tag adds only the attributes the element does
  not have yet, so the first value of each name wins. `merge_attributes` does
  this; `apply_attributes` overwrites and is for a new element only.
- The active list holds at most three entries with the same name and
  attributes: `push_formatting` drops the earliest of them, so a long run of one
  formatting element does not grow the list without limit.
- Formatting elements stay in the active list after they leave the open stack.
  Reconstruction clones the name and attributes into a new element, so the
  clone is never the same node.
- A list entry keeps the attributes of the token that created its element, not
  the attributes that the element has now. A script can change an element after
  the parser made it, and a later clone still gets the parse-time attributes.
- Fostered content whose target is the document root is dropped: a document
  holds one element child and no text, so the DOM rejects the insertion. A
  `script` that removes `html` and moves the table to the document makes the
  later table content vanish this way.
- Closing a formatting element removes it from the active list, so later text is
  not wrapped again.
- When a block element sits between a formatting element and its end tag, the
  block is the furthest block: the block's children move into a clone of the
  formatting element, the clone stays open below the block, and the active list
  holds the clone. `adoption.rs` keeps the open stack as a `Vec` with `html`
  first, so a node "below" another node means a larger index.
- Scope ends at `applet`, `caption`, `html`, `marquee`, `object`, `table`, `td`,
  `th` and `template`. Button scope adds `button`.
- A block start tag closes an open `p` only when the `p` is in button scope, so
  a `button` above the `p` keeps it open.
- `rb`, `rt`, `rtc` and `rp` close the previous ruby text when a `ruby` element
  is in scope. `rt` and `rp` stop at an open `rtc`, so they nest inside it.
  `close_implied_end_tags` pops the elements that an implied end tag closes.
- The active list holds a marker per open cell, caption, `object`, `marquee` or
  template as a length. A close truncates the list back to that length.
- No `unwrap` or `expect` in production paths, except the existing documented
  stack and DOM guard invariants.
- This crate forbids `unsafe`.

## Supported subset (M1)

Doctype, comments, start and end tags, quoted and unquoted attributes, common
character references, `script` and `style` raw text, `title` and `textarea`
RCDATA, implied `html`, `head` and `body`, common optional end tags, active
formatting elements with reconstruction, and the adoption agency algorithm for
formatting end tags.

A `script` element tracks the escaped states of the specification: `<!--`
enters the escaped state, `<script` there enters the double escaped state, and
`-->` leaves them. `</script` closes the element only in the plain or the
single escaped state.

A comment ends at `-->` or at the `--!>` form, and `<!-->` and `<!--->` close an
empty comment at once. A doctype identifier may follow `PUBLIC` or `SYSTEM` with
no space.

A legacy doctype puts the document in quirks mode, and a `table` start tag then
keeps an open `p` open. `doctype_is_quirks` holds the list.

A `frameset` start tag replaces the body with the frameset, and the document then
has no body. Content before the frameset, other than whitespace, a hidden
`input` or form and iframe markup, keeps the body and the frameset is ignored.
In the frameset mode only nested `frameset`, `frame` and `noframes` are kept. A
`noframes` after `</frameset>` or `</html>` still runs the head rules and keeps
its raw text, and only then do characters keep their whitespace alone.

A NUL in body text is dropped, and a NUL in raw text, RCDATA or a comment becomes
U+FFFD. `plaintext` keeps the rest of the input as text; it has no end tag.

`<?target data?>` becomes a processing instruction node, because the html5lib
tree dumps show them. A target that is empty, starts with `xml`, or holds a
character outside ASCII letters, digits, `-` and `_` falls back to a bogus
comment that keeps the `?`. An unterminated target at end of input is dropped. A
comment or instruction after `</body>` belongs to `html`, and after `</html>` to
the document.

The adoption agency covers the current-node fast path, the stale-entry cleanup,
the scope check, the close with list removal, and the furthest-block step over a
special element. The markers of the active list stop reconstruction across table
cells, captions, `object`, `marquee` and templates.

Foreign content is supported for `svg` and `math`: children stay in the foreign
namespace, the SVG and MathML names and attributes get their own case, an HTML
start tag such as `b` or `p` leaves the foreign content, and the children of an
integration point such as `foreignObject` are HTML again.

Tables use their own insertion modes: `table`, `tbody`/`thead`/`tfoot`, `tr`,
`td`/`th`, `colgroup` and `caption`. A cell or caption records a marker in the
active formatting list and clears back to it when it closes. Content that does
not belong in a table is foster parented: it goes before the table, in the
parent of the table.

A `template` element owns a contents node, which the tree dump shows as
`content` below the template. The template children go into that node, and
`</template>` closes the template and clears the active formatting list back to
its marker.

A `select` element has its own insertion mode. A start tag closes the option or
optgroup that it replaces, `hr` closes both, a second `select` closes the open
one and is then dropped, and an `input` leaves the select. Every other token
runs through the body rules, so an option keeps its text and its markup. An end
tag closes the select through the "any other end tag" rule: an element that is
not special may sit above it, and a special one keeps the select open. A select
that sits inside an open table uses the "in select in table" mode, where a table
part closes the select and then runs again in the table mode. A fragment whose
context is a `select` keeps its context clone open, so an `input` in it is
dropped.

Fragment parsing follows the specification for every context of the corpus:
the context clone picks the insertion mode, a raw text context keeps the whole
input as text, and the finished document holds the clone's children.

A `select` copies the children of its selected option into its
`selectedcontent` element when the parse ends. The named character reference
table holds all 2,231 WHATWG names and is generated in
`src/character_references/table.rs`.

The parser does not sanitize its output. A caller that takes hostile markup
must sanitize the tree itself, and the parser does not claim full web-platform
support.

## The benchmark

`bench/` is a separate Cargo workspace that compares this crate with `html5ever`
and `scraper`. It is not a workspace member, it is not part of a
release build, and a published package does not carry it. It parses into `bench/src/tree.rs`, a compact arena tree of 72-byte
nodes, so the numbers show the parser and a tree of that shape. Keep the tree
small: a wider node is a real memory cost on a page. A node stays at 72 bytes
and a test holds it there.

An element or attribute name is interned in one table of the thread, 1,024
slots, which starts again empty when it fills. A change to that table must keep
three things: the table never grows past its capacity, a name is a single `Rc`
shared by every node that uses it, and the benchmark still reports the same
numbers. `cargo run --release allocs` counts the allocator calls per input and
shows whether a change lowered them.

```sh
cd bench
cargo run --release        # speed
cargo run --release mem    # memory kept and peak
cargo run --release tree   # nodes, bytes and the operations of each tree
```

`bench/src/tree_bench.rs` measures the tree alone on the WPT cases: nodes,
bytes per node, and the cost of reading an attribute, walking children,
inserting before and removing. Each tree uses its own primitive, which is the
cost its user pays. Keep the four operations the same for all three when you
change it, or the table stops comparing the same work.

## Development and performance discipline

- Prefer minimal changes that keep the `TreeSink` boundary and the public API
  stable between releases.
- Measure a parser, tree-builder or interner change with the benchmark and the
  WPT suite before and after it. Keep the 72-byte bench node and the bounded
  1,024-slot interner.
- Track passed, failed, skipped and timed-out cases separately; never count a
  skipped or scripted case as passed.
- Run the affected case before and after the change, the related suite subset
  before a commit, and the full suite in CI or nightly.
- Do not add a time limit without measuring the current baseline.

## Dependencies

None. This crate must stay free of document, engine, shell and FFI crates: the
`zip-dom` document, its sink implementation and the `Document` entry points all
live in `zip-dom`. Never depend on `zip-engine`,
`zip-ffi` or shell code.

## Minimum Rust

`Cargo.toml` says `edition = "2024"` and `rust-version = "1.85"`, and the
benchmark states the same minimum. An older compiler stops with
`error: edition 2024 requires rustc 1.85 or newer`, before the crate builds.
Raise the two lines together, and say the new number in the README.

## Tests

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo doc --no-deps
```

`cargo test` runs `tests/wpt.rs`, the suite. `examples/tags.rs` is the sink a reader copies first: it is a
whole `TreeSink` in one file, and `cargo run --example tags` prints the tree it
builds. Keep it compiling and keep its output matching the README.

`tests/wpt.rs` runs the html5lib tree construction cases from
`tests/tree-construction`, which are copied unchanged from WPT. The revision is
in `tests/tree-construction/WPT-REVISION`, the test counts it, and 14 cases that
need a JavaScript engine are skipped and counted. A change to the case files is
a change to upstream data: do not make one, and do not edit a case.

## Publishing

`Cargo.toml` carries the metadata a release needs: `license`, `repository`,
`readme`, `keywords`, `categories` and the file `include` list. Check a release
without uploading it:

```sh
cargo publish --dry-run
```

Three ways to publish:

- Push a commit to `main`. Agents work on `dev` and push there; the owner
  merges `dev` into `main`, and that merge starts the auto-release. The `auto-release` job of `.github/workflows/ci.yml`
  waits for the tests and the parser cases, takes the next patch version from
  crates.io, commits it as `release: vX.Y.Z`, tags it, publishes and creates
  the GitHub release. A release commit starts with `release: v` and does not
  start the job again; a push with the default token starts no run at all, so
  the test only keeps a token with wider rights from looping. Raise `version` in
  `Cargo.toml` by hand to take a minor or a major version.
- Push a version tag. `.github/workflows/release.yml` runs the tests and the
  parser cases first, and publishes only when they pass.
- From a terminal, with a crates.io token:

```sh
cargo login            # once, with the token from crates.io
cargo publish
```

The tag is `v` and the version of `Cargo.toml`, such as `v0.1.0`. The release
workflow stops when the tag and the version differ, so a version bump comes
before the tag.

Both workflows create the GitHub release themselves. `auto-release` and
`github-release` pack the crate with `cargo package`, attach the `.crate` file
and write the notes from the commits. They need no secret of their own: they
use the repository token, and they are the only jobs with `contents: write`. A
version with a dash, such as `v0.2.0-rc.1`, is marked as a prerelease. A second
run of the same tag uploads over the release instead of failing.

`CARGO_REGISTRY_TOKEN` must exist as a secret of the repository, or the publish
step stops with a message that says so.

A published version never changes. To ship a fix, raise `version` in
`Cargo.toml` and publish again, and keep the public API of this crate stable
between releases.

`tests/wpt.rs` runs the 1,973 tree construction cases of WPT that ship in
`tests/tree-construction`. It is the only test of this crate.

A case in the WPT html5lib files is the test when it covers the behavior. Run
it before the parser change and after it (§16).
