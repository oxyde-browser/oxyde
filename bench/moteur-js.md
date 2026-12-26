# Speed of the JavaScript engine

Fourteen elementary loops, the same for each engine
([moteur-js/essais.js](moteur-js/essais.js)). They do not tell the speed of a site, but
where the engine loses its time.

```
rutilium --dump-dom bench/moteur-js/rutilium.html      # Rutilium (read the error output)
node bench/moteur-js/node.js                     # full V8
node --jitless bench/moteur-js/node.js           # V8's interpreter alone
```

Measurements of 14 November 2026, in milliseconds, on the same machine (Windows 11,
`--release` build). For Rutilium, the smallest of three runs; for Node, one run. Each
Rutilium test runs in its own script task.

| Test | Rutilium, before | Rutilium | V8 without JIT | V8 |
|---|---|---|---|---|
| arithmetic loop (5 M) | 1000 | 291 | 57 | 16 |
| function calls (2 M) | 692 | 384 | 40 | 2 |
| property read (3 M) | 560 | 168 | 32 | 1 |
| method call (2 M) | 815 | 484 | 51 | 1 |
| object allocation (500 k) | 351 | 295 | 29 | 3 |
| closures (1 M) | 424 | 311 | 68 | 11 |
| array: `push` then sum (1 M) | 678 | 505 | 48 | 17 |
| `map` / `filter` / `reduce` (300 k) | 212 | 184 | 21 | 15 |
| string concatenation (200 k) | 3056 | 2733 | 4 | 2 |
| `Map`: `set` then `get` (300 k) | 480 | 430 | 144 | 130 |
| global variables (2 M) | 534 | 266 | 22 | 2 |
| `try` / `catch` without error (2 M) | 310 | 130 | 26 | 4 |
| regular expression (100 k) | 100 | 86 | 12 | 2 |
| JSON round trip (20 k) | 96 | 83 | 8 | 7 |
| **Total** | **9308** | **6350** | **562** | **213** |

"Rutilium, before": state of the main branch before the work of 14 November (a single
run).

## Reading

- Apart from string concatenation, Rutilium went from 6.3 s to 3.6 s; it remains **6 to 7
  times slower than V8's interpreter** and 17 times slower than full V8.
- **String concatenation**: `s += "ab"` copied the whole string again at each turn
  (quadratic cost). Fixed on 26 December 2026 for local and captured variables: additions
  are written one after another in a shared buffer, and the string is only produced at its
  first read. On another machine than that of the table (Linux), the test goes from
  3,087 ms to 38 ms; the "Rutilium" column above dates from before and remains to be
  measured again on the reference machine. A string built in a property or a global
  variable is still copied at each addition.
- **Calls**: each call allocated the list of its arguments and a full frame. Since
  26 December 2026, the list is only built if the function reads `arguments`, a rest
  parameter or calls `eval`; the frame remains heavy. Measured on Linux, on another machine
  than that of the table, with the in-place updates of `i++` and `s += x`: function calls
  614 → 485 ms (V8 without JIT: 51 ms), property read 307 → 156 ms (46 ms), method call
  680 → 570 ms (80 ms), `try`/`catch` 215 → 92 ms (39 ms).
- **Objects**: each object carries its own hash table; there are neither shared shapes nor
  a property access cache.
- **Compiler**: the code produced is naive (an empty `for` loop runs eight instructions per
  turn).
- No just-in-time compilation (milestone 8).

Two defects found the same day do not show in this table, because they made whole programs
unusable rather than slow; they are fixed:

- reading a string character by character (`length`, `charCodeAt`, `s[i]`, `slice`,
  `indexOf`) cost the square of its length: 200,000 characters did not finish in two
  minutes, 63 ms now;
- each function return walked all the captured variables still open.
