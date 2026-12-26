# DOM core: string representation

Issue #66 (tracking: #64). The DOM core serves two clients that do not see text the same way:
JavaScript counts in UTF-16 code units (`substringData`, `Range` offsets), a Wasm extension
speaks UTF-8. This note sets what the core stores, what happens at the two boundaries, and
what the conversion costs.

## 1. Decision

**The core stores strict UTF-8**: Rust `String`s, as today. Neither WTF-8 nor a dual
representation.

| Option | For | Against | Verdict |
|---|---|---|---|
| Strict UTF-8 | No transcoding towards Wasm, the HTML parser, layout and the network, which all speak UTF-8. Standard types, no `unsafe`. | A lone surrogate coming from JavaScript cannot be kept. UTF-16 offsets have to be converted. | **Chosen** |
| WTF-8 | Keeps lone surrogates. | A home-made type throughout the core and all its clients; an extension would receive bytes that are not valid UTF-8, to be validated or refused on every way out. | Rejected |
| Dual representation (UTF-8 and UTF-16 side by side) | Immediate UTF-16 offsets. | Memory doubled for text, and two copies to keep in agreement on every mutation: this is the kind of invariant the single mutation path is meant to avoid. | Rejected |

### Lone surrogates

A lone surrogate (one half of a UTF-16 pair without the other) arriving from JavaScript is
replaced by U+FFFD at the boundary of the binding, before entering the core. This is the rule
Web IDL applies to `USVString`s; we extend it to the `DOMString`s that enter the document.

- **Known gap**: `node.data = "\uD800"` then `node.data` returns U+FFFD, where the standard
  returns the surrogate. `dom/nodes/CharacterData-surrogates.html` of the Web Platform Tests
  covers split pairs; its six failing cases (out of eight) stay that way, and this is
  accepted.
- **Current state**: the JavaScript engine itself stores its strings in UTF-8 and already
  loses lone surrogates (see the roadmap, "UTF-16 or dual-representation strings", step L).
  The rule above therefore changes nothing today; it says where the conversion will happen
  the day the engine keeps UTF-16 code units: in the binding, never in the core.
- A core operation that cuts a pair in two (`substringData` in the middle of a character
  outside the Basic Multilingual Plane) returns U+FFFD for the cut half. This is already the
  behavior.

### Consistency with step L

The line of step L is about the strings **of the JavaScript engine**, not those of the DOM.
The two decisions are independent: whatever the engine chooses, the core stays in UTF-8 and
the binding converts. If the engine moves to UTF-16, every string that crosses the binding
will be transcoded; that is a cost to measure at that point, with this benchmark.

## 2. Offsets

The core keeps its offsets **in UTF-16 code units** where the standard defines them that way:
the `CharacterData` operations and the boundaries of ranges (`Range`). This is what
JavaScript expects, and live ranges are adjusted in that unit.

For Wasm, the rule is the following:

- Text host functions take and return **offsets in UTF-8 bytes**. The Wasm binding converts
  them to the core's units.
- An offset that falls in the middle of a character is an error (`IndexSizeError`), never a
  rounding.

## 3. Measured cost

Benchmark: `cargo run -p rutilium-bench --release -- chaines`
(`crates/rutilium-bench/src/chaines.rs`). It reads five units, then inserts one character,
ten units before the end of a text node. Median time per call, measured on 26 December 2026
in a 4-core container (2.3 GHz Xeon): orders of magnitude, not reference figures.

**Before this PR**, every operation transcoded the whole text:

| Text | Characters | `substringData` | `replaceData` | Slice by bytes |
|---|---|---|---|---|
| ASCII | 1,000 | 602 ns | 1.5 µs | 8 ns |
| ASCII | 64,000 | 42.1 µs | 84.9 µs | 8 ns |
| ASCII | 1,000,000 | 579 µs | 1.40 ms | 8 ns |
| accented | 1,000 | 888 ns | 2.3 µs | 9 ns |
| accented | 1,000,000 | 819 µs | 2.22 ms | 9 ns |
| outside the BMP | 1,000 | 1.9 µs | 4.4 µs | 9 ns |
| outside the BMP | 1,000,000 | 1.99 ms | 7.38 ms | 9 ns |

**After**, with a fast path for ASCII text (one UTF-16 code unit per byte):

| Text | Characters | `substringData` | `replaceData` |
|---|---|---|---|
| ASCII | 1,000 | 33 ns | 49 ns |
| ASCII | 64,000 | 842 ns | 2.3 µs |
| ASCII | 1,000,000 | 13.1 µs | 40.0 µs |
| accented | 1,000 | 886 ns | 2.7 µs |
| accented | 1,000,000 | 1.01 ms | 2.32 ms |
| outside the BMP | 1,000,000 | 1.98 ms | 6.37 ms |

What we take from it:

- The cost is **proportional to the length of the node**, not to what is read. On a node of
  1,000 characters it stays under 5 µs in all cases; it only becomes noticeable on nodes of
  several tens of thousands of characters read in a loop.
- The ASCII path divides the cost by 18 to 50 on reads. What remains is the `is_ascii` test,
  which walks the text: 13 µs for a million characters.
- For non-ASCII text, converting by walking without transcoding (third column of the
  benchmark) gains almost nothing on accented text and about 40% on characters outside the
  BMP: it is not the lever.
- `replaceData` keeps a floor cost proportional to the text: the old value is copied for
  mutation observers.

**If one day the measurement calls for it** (text editor, large non-ASCII nodes), the lever
is a per-node index: the UTF-16 length and an "ASCII" flag kept up to date on every mutation,
then markers every N characters. It is not done here: nothing justifies it yet.

## 4. Wasm boundary

- **In** (extension to core): the binding reads the bytes from the instance's memory,
  validates them once (`str::from_utf8`) and copies them into the core. Invalid bytes are an
  error returned to the extension, never a silent replacement: an extension that produces
  invalid UTF-8 has a bug it must see.
- **Out** (core to extension): the binding copies the UTF-8 into the instance's memory,
  without validation, since the core only contains valid UTF-8.
- **No memory sharing** between the core and an instance: every string is copied one way or
  the other. The cost of crossings is handled by the batch API of the specification, not by
  views onto the core's memory.
