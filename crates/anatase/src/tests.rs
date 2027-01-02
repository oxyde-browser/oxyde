//! Tests de bout en bout du moteur : du source à la valeur.

use crate::{EvalError, Value, Vm, with_large_stack};

/// Évalue `source` et renvoie la représentation de son résultat.
fn eval(source: &str) -> String {
    let mut vm = Vm::new();
    match vm.eval(source) {
        Ok(value) => vm.display(&value),
        Err(error) => format!("ERREUR {error}"),
    }
}

#[test]
fn equality_of_values_that_need_no_conversion() {
    let source = "
        var built = 'a'; built += 'b';
        var table = [undefined, null, true, false, 0, NaN, '', 'ab', 'cd', 10n, built];
        var out = '';
        for (const x of table) {
            for (const y of table) out += x === y ? 1 : x !== y ? 0 : '?';
            out += ' ';
        }
        out";
    assert_eq!(
        eval(source),
        "10000000000 01000000000 00100000000 00010000000 00001000000 00000000000 \
         00000010000 00000001001 00000000100 00000000010 00000001001 "
    );
    // `==` still converts when the types differ.
    assert_eq!(
        eval("['1' == 1, '' == 0, 'a' == 'a', 'a' != 'b', null == undefined, '1' == '01'].join()"),
        "true,true,true,true,true,false"
    );
    assert_eq!(
        eval("var o = {}, s = Symbol(); [o === o, o === {}, s === s, s === Symbol()].join()"),
        "true,false,true,false"
    );
}

#[test]
fn arithmetic_and_strings() {
    assert_eq!(eval("1 + 2 * 3"), "7");
    assert_eq!(eval("'a' + 1 + 2"), "a12");
    assert_eq!(eval("1 + 2 + 'a'"), "3a");
    assert_eq!(eval("7 % 3 + 2 ** 10 - 10 / 4"), "1022.5");
    assert_eq!(eval("0.1 + 0.2"), "0.30000000000000004");
    assert_eq!(eval("(5 >> 1) | (1 << 4) ^ 3"), "19");
    assert_eq!(eval("-1 >>> 28"), "15");
    assert_eq!(eval("`a${1 + 1}b${'c'}`"), "a2bc");
    assert_eq!(
        eval("typeof 1 + typeof 'a' + typeof null + typeof undefined + typeof (() => 1)"),
        "numberstringobjectundefinedfunction"
    );
    assert_eq!(eval("typeof inconnu"), "undefined");
    assert_eq!(
        eval("1 < 2 && 'a' < 'b' && !(NaN <= NaN) && null == undefined && null !== undefined"),
        "true"
    );
    assert_eq!(eval("'5' * '2' + +'3' - -'1'"), "14");
    assert_eq!(eval("[] + [] + 'x' + [1, 2] + {}"), "x1,2[object Object]");
}

#[test]
fn variables_scopes_and_closures() {
    assert_eq!(eval("let a = 1; { let a = 2; } a"), "1");
    assert_eq!(
        eval("var x = 1; function f() { return x; var x = 2; } f()"),
        "undefined"
    );
    assert_eq!(
        eval("function make() { let n = 0; return () => ++n; } const c = make(); c(); c(); c()"),
        "3"
    );
    // Chaque tour de boucle a sa propre liaison.
    assert_eq!(
        eval(
            "const fs = []; for (let i = 0; i < 3; i++) fs.push(() => i); fs.map(f => f()).join()"
        ),
        "0,1,2"
    );
    assert_eq!(
        eval("var gs = []; for (var j = 0; j < 3; j++) gs.push(() => j); gs.map(f => f()).join()"),
        "3,3,3"
    );
    assert_eq!(
        eval("const hs = []; for (const k of [1, 2]) hs.push(() => k); hs[0]() + hs[1]()"),
        "3"
    );
    assert_eq!(
        eval(
            "function outer() { let v = 1; function inc() { v++; } inc(); inc(); return v; } outer()"
        ),
        "3"
    );
    assert_eq!(
        eval("function f() { return g(); function g() { return 42; } } f()"),
        "42"
    );
    assert_eq!(
        eval("(function fact(n) { return n <= 1 ? 1 : n * fact(n - 1); })(10)"),
        "3628800"
    );
    assert!(eval("{ x; let x = 1; }").contains("ReferenceError"));
    assert!(eval("function f() { const c = 1; c = 2; } f()").contains("TypeError"));
    assert!(eval("inconnu + 1").contains("ReferenceError"));
}

#[test]
fn control_flow() {
    assert_eq!(
        eval(
            "let s = 0; for (let i = 0; i < 10; i++) { if (i % 2) continue; if (i > 6) break; s += i; } s"
        ),
        "12"
    );
    assert_eq!(
        eval("let n = 0; while (true) { if (++n >= 5) break; } n"),
        "5"
    );
    assert_eq!(eval("let m = 0; do { m++; } while (m < 3); m"), "3");
    assert_eq!(
        eval(
            "let r = ''; outer: for (const a of [1, 2, 3]) { for (const b of [1, 2, 3]) { \
             if (b === 2) continue outer; if (a === 3) break outer; r += a + '' + b + ' '; } } r"
        ),
        "11 21 "
    );
    assert_eq!(
        eval(
            "function f(x) { switch (x) { case 1: return 'un'; case 2: case 3: return 'deux-trois'; \
             default: return 'autre'; } } f(1) + f(3) + f(9)"
        ),
        "undeux-troisautre"
    );
    assert_eq!(
        eval(
            "let t = ''; switch (2) { case 1: t += 'a'; case 2: t += 'b'; case 3: t += 'c'; break; case 4: t += 'd'; } t"
        ),
        "bc"
    );
    assert_eq!(
        eval("const o = {a: 1, b: 2}; let ks = ''; for (const k in o) ks += k; ks"),
        "ab"
    );
    assert_eq!(
        eval("let q = ''; for (const c of 'héé') q += c + '.'; q"),
        "h.é.é."
    );
    assert_eq!(eval("1 ? 2 ? 'a' : 'b' : 'c'"), "a");
    assert_eq!(eval("null ?? 'x'"), "x");
    assert_eq!(eval("0 || '' || 'y'"), "y");
    assert_eq!(eval("let z = 0; z ||= 5; z &&= z + 1; z ??= 9; z"), "6");
}

#[test]
fn exceptions() {
    assert_eq!(
        eval("try { throw new Error('boum'); } catch (e) { e.message }"),
        "boum"
    );
    assert_eq!(
        eval("let log = ''; try { log += 'a'; } finally { log += 'b'; } log"),
        "ab"
    );
    assert_eq!(
        eval("function f() { try { return 'try'; } finally { g = 'fin'; } } var g; f() + g"),
        "tryfin"
    );
    assert_eq!(
        eval(
            "function f() { for (const i of [1, 2]) { try { if (i === 1) continue; return i; } \
             finally { n++; } } } var n = 0; f() + ':' + n"
        ),
        "2:2"
    );
    assert_eq!(
        eval("let s = ''; try { try { throw 1; } finally { s += 'f'; } } catch (e) { s += e; } s"),
        "f1"
    );
    assert_eq!(
        eval(
            "let s = ''; try { try { throw 1; } catch (e) { throw e + 1; } finally { s += 'f'; } } catch (e) { s += e; } s"
        ),
        "f2"
    );
    assert_eq!(
        eval("try { null.x } catch (e) { e instanceof TypeError }"),
        "true"
    );
    assert_eq!(
        eval("try { undefined() } catch (e) { e.name }"),
        "TypeError"
    );
    assert_eq!(
        eval(
            "class E extends Error { constructor(m) { super(m); this.name = 'E'; } } \
             try { throw new E('x') } catch (e) { e instanceof E && e instanceof Error && String(e) }"
        ),
        "E: x"
    );
    assert_eq!(
        eval("throw new RangeError('trop')"),
        "ERREUR RangeError: trop"
    );
    assert_eq!(
        eval("function f() { throw 'chaîne'; } try { f() } catch { 'vu' }"),
        "vu"
    );
}

#[test]
fn objects_and_prototypes() {
    assert_eq!(
        eval("const o = {a: 1, 'b c': 2, [1 + 1]: 3}; o.a + o['b c'] + o[2]"),
        "6"
    );
    assert_eq!(
        eval(
            "const o = {get x() { return this.y * 2 }, set x(v) { this.y = v }, y: 1}; o.x = 5; o.x"
        ),
        "10"
    );
    assert_eq!(
        eval("const a = 1, b = 2; JSON.stringify({a, b, ...{c: 3}, m() { return 1 }})"),
        r#"{"a":1,"b":2,"c":3}"#
    );
    assert_eq!(
        eval(
            "function P(n) { this.n = n; } P.prototype.get = function () { return this.n; }; new P(7).get()"
        ),
        "7"
    );
    assert_eq!(
        eval(
            "const p = {hi() { return 'p' }}; const c = Object.create(p); c.hi() + Object.getPrototypeOf(c).hi()"
        ),
        "pp"
    );
    assert_eq!(eval("const o = {a: 1}; delete o.a; 'a' in o"), "false");
    assert_eq!(
        eval("const o = {a: 1}; Object.freeze(o); o.a = 2; o.b = 3; JSON.stringify(o)"),
        r#"{"a":1}"#
    );
    assert_eq!(
        eval(
            "const o = {}; Object.defineProperty(o, 'x', {value: 1}); o.x = 2; Object.keys(o).length + ':' + o.x"
        ),
        "0:1"
    );
    assert_eq!(
        eval("Object.entries({a: 1, b: 2}).map(([k, v]) => k + v).join()"),
        "a1,b2"
    );
    assert_eq!(
        eval("({}).toString() + [].toString() + Object.prototype.toString.call([])"),
        "[object Object][object Array]"
    );
    assert_eq!(
        eval("const o = {a: {b: null}}; o.a?.b?.c + '' + o.x?.y.z + o.a.f?.()"),
        "undefinedundefinedundefined"
    );
    assert_eq!(
        eval(
            "const f = function () { return this.v; }; f.call({v: 1}) + f.apply({v: 2}, []) + f.bind({v: 3})()"
        ),
        "6"
    );
    assert_eq!(
        eval("function f(a, b) { return arguments.length + a + (b ?? 0); } f(1) + f(1, 2, 3)"),
        "8"
    );
}

#[test]
fn classes() {
    let source = "
        class Animal {
            static count = 0;
            #secret = 'x';
            legs = 4;
            constructor(name) { this.name = name; Animal.count++; }
            speak() { return this.name + ' fait du bruit'; }
            get upper() { return this.name.toUpperCase(); }
            static create(n) { return new this(n); }
            reveal() { return this.#secret; }
        }
        class Dog extends Animal {
            sound = 'ouaf';
            constructor(name) { super(name); this.kind = 'chien'; }
            speak() { return super.speak() + ' : ' + this.sound; }
        }
        const d = Dog.create('Rex');
        [d.speak(), d.upper, d.legs, d.kind, Animal.count, d instanceof Animal, d.reveal(), typeof Dog,
         Object.keys(d).join('+')].join('|')";
    assert_eq!(
        eval(source),
        "Rex fait du bruit : ouaf|REX|4|chien|1|true|x|function|legs+name+sound+kind"
    );
    assert_eq!(
        eval("class A {} class B extends A {} new B() instanceof A"),
        "true"
    );
    assert!(
        eval("class A { constructor() { this.x = 1; } } class B extends A { constructor() { this.y = 2; } } new B()")
            .contains("ReferenceError")
    );
    assert_eq!(
        eval("const C = class { m() { return 1; } }; new C().m()"),
        "1"
    );
    assert_eq!(
        eval("class A { static make() { return 'a'; } } class B extends A {} B.make()"),
        "a"
    );
}

#[test]
fn destructuring_spread_and_defaults() {
    assert_eq!(
        eval("const [a, , b = 5, ...rest] = [1, 2, undefined, 4, 5]; a + b + rest.length"),
        "8"
    );
    assert_eq!(
        eval(
            "const {x, y: {z = 3} = {}, ...others} = {x: 1, p: 2, q: 3}; x + z + Object.keys(others).join('')"
        ),
        "4pq"
    );
    assert_eq!(eval("let a = 1, b = 2; [a, b] = [b, a]; '' + a + b"), "21");
    assert_eq!(
        eval(
            "function f({a, b = 2} = {}, [c] = [3], ...r) { return a + b + c + r.length; } f({a: 1}, [10], 0, 0)"
        ),
        "15"
    );
    assert_eq!(
        eval("const f = (x = 1, y = x + 1) => x + y; f() + f(5)"),
        "14"
    );
    assert_eq!(
        eval("Math.max(...[1, 5, 3], 2) + [...'ab', ...[1]].length"),
        "8"
    );
    assert_eq!(
        eval("const o = {}; ({a: o.p, b: o['q']} = {a: 1, b: 2}); o.p + o.q"),
        "3"
    );
    assert_eq!(
        eval("const m = new Map([[1, 'a']]); const [[k, v]] = m; k + v"),
        "1a"
    );
    assert!(eval("const {a} = null").contains("TypeError"));
}

#[test]
fn arrays() {
    assert_eq!(
        eval("[3, 1, 2].sort().concat([9]).reverse().join('')"),
        "9321"
    );
    assert_eq!(
        eval("[10, 9, 1].sort() + '|' + [10, 9, 1].sort((a, b) => a - b)"),
        "1,10,9|1,9,10"
    );
    assert_eq!(
        eval("[1, 2, 3, 4].filter(x => x % 2).map(x => x * 10).reduce((a, b) => a + b, 1)"),
        "41"
    );
    assert_eq!(
        eval(
            "const a = [1, 2, 3, 4, 5]; a.splice(1, 2, 'x') + '|' + a + '|' + a.slice(-2) + '|' + a.indexOf(4)"
        ),
        "2,3|1,x,4,5|4,5|2"
    );
    assert_eq!(
        eval(
            "const a = []; a[3] = 1; a.length + ':' + a.push(2) + ':' + a.pop() + ':' + a.shift()"
        ),
        "4:5:2:undefined"
    );
    assert_eq!(
        eval("[1, [2, [3, [4]]]].flat(2).length + [1, 2].flatMap(x => [x, x]).join('')"),
        "41122"
    );
    assert_eq!(
        eval("[1, 2, 3].find(x => x > 1) + [1, 2, 3].findIndex(x => x > 5) + [1, 2, 3].at(-1)"),
        "4"
    );
    assert_eq!(
        eval(
            "[1, 2, 3].includes(2) && [NaN].includes(NaN) && [NaN].indexOf(NaN) === -1 && [1].some(x => x) && [].every(x => x)"
        ),
        "true"
    );
    assert_eq!(
        eval(
            "Array.from({length: 3}, (_, i) => i * 2) + '|' + Array.isArray([]) + '|' + Array.of(1, 2) + '|' + new Array(3).length"
        ),
        "0,2,4|true|1,2|3"
    );
    assert_eq!(
        eval("const a = [1, 2, 3]; a.length = 1; a.fill(7); a + ''"),
        "7"
    );
    // Tri stable, et comparateur incohérent sans panique.
    assert_eq!(
        eval(
            "[{k: 1, v: 'a'}, {k: 0, v: 'b'}, {k: 1, v: 'c'}].sort((x, y) => x.k - y.k).map(o => o.v).join('')"
        ),
        "bac"
    );
    assert_eq!(eval("[5, 3, 8, 1, 9, 2].sort(() => 1).length"), "6");
    assert!(eval("[].reduce((a, b) => a + b)").contains("TypeError"));
    assert!(eval("new Array(-1)").contains("RangeError"));
    assert!(eval("const a = []; a[1e9] = 1").contains("RangeError"));
}

#[test]
fn strings_numbers_math_json() {
    assert_eq!(
        eval(
            "'Rutilium'.toUpperCase() + 'abc'.slice(1) + 'abc'.substring(2, 0) + 'a-b-c'.split('-').length + ' x '.trim()"
        ),
        "RUTILIUMbcab3x"
    );
    assert_eq!(
        eval(
            "'héllo'.length + ':' + '😀'.length + ':' + 'héllo'.indexOf('l') + ':' + 'héllo'[1] + ':' + 'abc'.at(-1)"
        ),
        "5:2:2:é:c"
    );
    assert_eq!(
        eval(
            "'a.b.c'.replace('.', '-') + 'a.b.c'.replaceAll('.', '-') + 'x'.padStart(3, 'ab') + 'ab'.repeat(2) + 'abc'.includes('bc')"
        ),
        "a-b.ca-b-cabxababtrue"
    );
    assert_eq!(
        eval("'abc'.charCodeAt(1) + String.fromCharCode(72, 105) + 'b'.localeCompare('a')"),
        "98Hi1"
    );
    assert_eq!(
        eval(
            "(255).toString(16) + (0.5).toString(2) + (1.005).toFixed(2) + (1234.5678).toFixed(1) + parseInt('42px') + parseFloat('3.14abc') + parseInt('ff', 16)"
        ),
        "ff0.11.001234.6423.14255"
    );
    assert_eq!(
        eval(
            "Number('12') + Number('') + Number(true) + Number.isInteger(5) + Number.MAX_SAFE_INTEGER"
        ),
        "9007199254741004"
    );
    assert_eq!(
        eval("isNaN(Number('x')) && Number.isNaN(NaN) && !Number.isNaN('x') && isFinite('1')"),
        "true"
    );
    assert_eq!(
        eval(
            "Math.round(2.5) + ':' + Math.round(-2.5) + ':' + Math.round(-0.4) + ':' + Math.hypot(3, 4) + ':' + Math.PI.toFixed(4) + ':' + Math.max(1, 3, 2) + ':' + Math.min()"
        ),
        "3:-2:0:5:3.1416:3:Infinity"
    );
    assert_eq!(
        eval("const r = Math.random(); r >= 0 && r < 1 && Math.random() !== r"),
        "true"
    );
    assert_eq!(
        eval(
            r#"JSON.stringify({a: [1, "x", null, undefined, () => 1], b: {c: true}, d: undefined, e: NaN})"#
        ),
        r#"{"a":[1,"x",null,null,null],"b":{"c":true},"e":null}"#
    );
    assert_eq!(
        eval(
            r#"const o = JSON.parse('{"a": [1, 2.5e1, "\\u00e9\\n"], "b": {"c": null}, "__proto__": 1}');
               o.a[1] + o.a[2].length + (o.b.c === null) + Object.keys(o).length"#
        ),
        "31"
    );
    assert_eq!(
        eval("JSON.stringify([1, {a: 2}], null, 2)"),
        "[\n  1,\n  {\n    \"a\": 2\n  }\n]"
    );
    assert!(eval("const o = {}; o.self = o; JSON.stringify(o)").contains("TypeError"));
    for bad in [
        "{", "[1,]", "01", "'a'", "{\"a\":}", "nul", "1 2", "\"\\x\"", "",
    ] {
        assert!(
            eval(&format!("JSON.parse({bad:?})")).contains("SyntaxError"),
            "{bad:?}"
        );
    }
    assert_eq!(
        eval("encodeURIComponent('a b&é') + decodeURIComponent('%C3%A9%20')"),
        "a%20b%26%C3%A9é "
    );
}

#[test]
fn maps_and_sets() {
    assert_eq!(
        eval(
            "const m = new Map(); m.set('a', 1).set(NaN, 2).set(0, 3); m.get(NaN) + m.get(-0) + m.size + m.has('a') + m.delete('a') + m.size"
        ),
        "12"
    );
    assert_eq!(
        eval(
            "const s = new Set([1, 2, 2, 3]); s.add(1); let t = 0; for (const v of s) t += v; s.size + ':' + t + ':' + [...s].join('')"
        ),
        "3:6:123"
    );
    assert_eq!(
        eval(
            "const m = new Map([['x', 1], ['y', 2]]); let out = ''; m.forEach((v, k) => out += k + v); for (const [k, v] of m) out += k + v; out + [...m.keys()].join('')"
        ),
        "x1y2x1y2xy"
    );
    assert_eq!(
        eval("const k = {}; const w = new WeakMap(); w.set(k, 1); w.get(k) + (w.has({}) ? 1 : 0)"),
        "1"
    );
}

#[test]
fn symbols() {
    assert_eq!(eval("typeof Symbol()"), "symbol");
    assert_eq!(eval("Symbol('a') === Symbol('a')"), "false");
    assert_eq!(eval("const s = Symbol('a'); s === s"), "true");
    assert_eq!(eval("Symbol.for('k') === Symbol.for('k')"), "true");
    assert_eq!(eval("Symbol.keyFor(Symbol.for('k'))"), "k");
    assert_eq!(eval("Symbol('desc').toString()"), "Symbol(desc)");
    assert_eq!(eval("Symbol('desc').description"), "desc");
    assert_eq!(eval("Symbol().description"), "undefined");
    // Les propriétés à clé symbole sont distinctes des clés chaînes et
    // invisibles des énumérations ordinaires.
    assert_eq!(
        eval(
            "const s = Symbol('k'); const o = { [s]: 1, k: 2 }; o[s] = o[s] + 10;
             [o[s], o.k, Object.keys(o).length, JSON.stringify(o), s in o,
              Object.getOwnPropertySymbols(o).length, Object.hasOwn(o, s), delete o[s], s in o].join()"
        ),
        "11,2,1,{\"k\":2},true,1,true,true,false"
    );
    assert_eq!(
        eval(
            "const s = Symbol(); const o = {}; for (const k in { [s]: 1, a: 2 }) o[k] = 1; Object.keys(o).join()"
        ),
        "a"
    );
    assert_eq!(
        eval("const s = Symbol('x'); const a = { [s]: 1 }; const b = { ...a }; b[s]"),
        "1"
    );
    assert_eq!(
        eval("class A { get [Symbol.toStringTag]() { return 'Truc'; } } String(new A())"),
        "[object Truc]"
    );
    // Un symbole ne se convertit ni en chaîne ni en nombre implicitement.
    assert!(eval("'' + Symbol()").starts_with("ERREUR TypeError"));
    assert!(eval("+Symbol()").starts_with("ERREUR TypeError"));
    assert!(eval("new Symbol()").starts_with("ERREUR TypeError"));
    assert_eq!(
        eval("const m = new Map(); const s = Symbol(); m.set(s, 1); m.get(s)"),
        "1"
    );
}

#[test]
fn iteration_protocol() {
    // Itérable défini par un script.
    assert_eq!(
        eval(
            "const compte = { de: 1, a: 4, [Symbol.iterator]() {
                 let n = this.de; const fin = this.a;
                 return { next: () => n <= fin ? { value: n++, done: false } : { value: undefined, done: true } };
             } };
             let somme = 0; for (const n of compte) somme += n;
             const [premier, ...reste] = compte;
             somme + ':' + [...compte].join('') + ':' + premier + ':' + reste.length + ':' + Array.from(compte).length"
        ),
        "10:1234:1:3:4"
    );
    // Itérateurs intégrés : objets munis de `next`, eux-mêmes itérables.
    assert_eq!(
        eval(
            "const it = [10, 20][Symbol.iterator](); const a = it.next(); const b = it.next(); const c = it.next();
             [a.value, a.done, b.value, c.value, c.done, it[Symbol.iterator]() === it].join()"
        ),
        "10,false,20,,true,true"
    );
    assert_eq!(eval("[...'aé😀'].length"), "3");
    assert_eq!(eval("[...[1, 2].entries()].join('|')"), "0,1|1,2");
    assert_eq!(eval("[...[5, 6].keys()].join()"), "0,1");
    assert_eq!(
        eval(
            "const m = new Map([['a', 1]]); [...m.values()].join() + [...m.entries()][0].join() + [...new Set([7]).values()].join()"
        ),
        "1a,17"
    );
    assert_eq!(
        eval("typeof [][Symbol.iterator] + typeof ''[Symbol.iterator]"),
        "functionfunction"
    );
    assert!(eval("for (const x of { next() {} }) {}").starts_with("ERREUR TypeError"));
    assert!(eval("const [a] = 5;").starts_with("ERREUR TypeError"));
    assert!(eval("[...{ [Symbol.iterator]() { return 1; } }]").starts_with("ERREUR TypeError"));
}

#[test]
fn generators() {
    assert_eq!(
        eval(
            "function* compte(n) { for (let i = 0; i < n; i++) yield i; return 'fin'; }
             const g = compte(2); const a = g.next(), b = g.next(), c = g.next(), d = g.next();
             [a.value, a.done, b.value, c.value, c.done, d.value, d.done].join()"
        ),
        "0,false,1,fin,true,,true"
    );
    assert_eq!(
        eval("function* g() { yield 1; yield 2; } [...g()].join()"),
        "1,2"
    );
    assert_eq!(
        eval(
            "function* g() { yield 1; yield 2; yield 3; } let s = 0; for (const v of g()) s += v; s"
        ),
        "6"
    );
    // Les valeurs envoyées par `next(v)` deviennent le résultat de `yield`.
    assert_eq!(
        eval(
            "function* echo() { let recu = yield 'pret'; while (true) recu = yield recu * 2; }
             const g = echo(); g.next(); [g.next(5).value, g.next(7).value].join()"
        ),
        "10,14"
    );
    // `throw()` lève au point de suspension ; le générateur peut rattraper.
    assert_eq!(
        eval(
            "function* g() { try { yield 1; } catch (e) { yield 'rattrape ' + e; } }
             const it = g(); it.next(); it.throw('boum').value"
        ),
        "rattrape boum"
    );
    assert!(
        eval("function* g() { yield 1; } const it = g(); it.next(); it.throw(new Error('x'))")
            .contains("Error: x")
    );
    assert_eq!(
        eval(
            "function* g() { yield 1; yield 2; } const it = g(); it.next(); const r = it.return(9); [r.value, r.done, it.next().done].join()"
        ),
        "9,true,true"
    );
    // `yield*` délègue à un autre itérable.
    assert_eq!(
        eval(
            "function* a() { yield 1; yield 2; } function* b() { yield 0; yield* a(); yield* [3, 4]; } [...b()].join('')"
        ),
        "01234"
    );
    // Variables capturées par une fermeture : elles survivent aux suspensions.
    assert_eq!(
        eval(
            "function* g() { let n = 0; const inc = () => ++n; yield inc; yield n; inc(); yield n; }
             const it = g(); const inc = it.next().value; inc(); inc(); const a = it.next().value; const b = it.next().value; a + ':' + b"
        ),
        "2:3"
    );
    // Méthodes génératrices, `Symbol.iterator` écrit comme un générateur.
    assert_eq!(
        eval(
            "class Liste { constructor(...v) { this.v = v; } *[Symbol.iterator]() { yield* this.v; } }
             const o = { *pairs() { yield 2; yield 4; } };
             [...new Liste(1, 2, 3)].join('') + [...o.pairs()].join('')"
        ),
        "12324"
    );
    assert_eq!(
        eval(
            "function* g() { const [a, b] = yield; return a + b; } const it = g(); it.next(); it.next([1, 2]).value"
        ),
        "3"
    );
    // Un générateur infini ne coûte rien tant qu'on ne le consomme pas.
    assert_eq!(
        eval(
            "function* n() { let i = 0; while (true) yield i++; } const [a, b, c] = n(); a + b + c"
        ),
        "3"
    );
    assert_eq!(
        eval("function* g() {} typeof g().next + String(g())"),
        "function[object Generator]"
    );
    assert!(
        eval("function* g() { it.next(); yield 1; } const it = g(); it.next()")
            .contains("TypeError")
    );
    assert!(eval("function* g() {} new g()").contains("TypeError"));
    // Hors d'un générateur, `yield` reste un identifiant.
    assert_eq!(eval("var yield = 3; yield + 1"), "4");
    assert!(eval("function f() { yield 1; }").contains("SyntaxError"));
}

/// Évalue `source`, laisse s'exécuter les microtâches, puis évalue `probe`.
fn eval_then(source: &str, probe: &str) -> String {
    let mut vm = Vm::new();
    if let Err(error) = vm.eval(source) {
        return format!("ERREUR {error}");
    }
    match vm.eval(probe) {
        Ok(value) => vm.display(&value),
        Err(error) => format!("ERREUR {error}"),
    }
}

#[test]
fn promises() {
    // Les réactions s'exécutent après le script, dans l'ordre d'inscription.
    assert_eq!(
        eval_then(
            "var out = []; Promise.resolve(1).then(v => out.push('a' + v)); out.push('sync');
             new Promise(r => { out.push('exec'); r(2); }).then(v => out.push('b' + v));",
            "out.join()"
        ),
        "sync,exec,a1,b2"
    );
    // Chaînage, valeurs de retour, promesses rendues par un gestionnaire.
    assert_eq!(
        eval_then(
            "var out; Promise.resolve(1).then(v => v + 1).then(v => Promise.resolve(v * 10)).then(v => { out = v; });",
            "out"
        ),
        "20"
    );
    // Rejets : `catch`, exceptions levées dans un gestionnaire, passage au travers.
    assert_eq!(
        eval_then(
            "var out = []; Promise.reject('r').then(() => out.push('non')).catch(e => out.push('c:' + e));
             Promise.resolve().then(() => { throw new Error('x'); }).catch(e => out.push(e.message));
             new Promise(() => { throw 'exec'; }).then(null, e => out.push(e));",
            "out.join()"
        ),
        "exec,c:r,x"
    );
    assert_eq!(
        eval_then(
            "var out = []; Promise.resolve(1).finally(() => out.push('f')).then(v => out.push(v));
             Promise.reject(2).finally(() => out.push('g')).catch(e => out.push(e));",
            "out.join()"
        ),
        "f,g,1,2"
    );
    // Seul le premier appel à resolve / reject compte.
    assert_eq!(
        eval_then(
            "var out; new Promise((res, rej) => { res(1); rej(2); res(3); }).then(v => { out = v; }, () => { out = 'non'; });",
            "out"
        ),
        "1"
    );
    // Objets « thenable ».
    assert_eq!(
        eval_then(
            "var out; Promise.resolve({ then(ok) { ok(42); } }).then(v => { out = v; });",
            "out"
        ),
        "42"
    );
    assert_eq!(
        eval_then(
            "var out; const p = new Promise(r => { globalThis.fin = r; }); p.then(v => { out = v; }); fin(p);",
            "typeof out"
        ),
        "undefined"
    );
    // Combinateurs.
    assert_eq!(
        eval_then(
            "var out = {}; const p = (v, ok = true) => new Promise((res, rej) => ok ? res(v) : rej(v));
             Promise.all([p(1), 2, p(3)]).then(v => { out.all = v.join(''); });
             Promise.all([p(1), p('e', false)]).catch(e => { out.allKo = e; });
             Promise.all([]).then(v => { out.vide = v.length; });
             Promise.allSettled([p(1), p('e', false)]).then(v => { out.settled = v.map(r => r.status + ':' + (r.value ?? r.reason)).join(); });
             Promise.race([new Promise(() => {}), p('vite')]).then(v => { out.race = v; });
             Promise.any([p('a', false), p('b')]).then(v => { out.any = v; });
             Promise.any([p('a', false)]).catch(e => { out.anyKo = e.name + e.errors.join(); });",
            "[out.all, out.allKo, out.vide, out.settled, out.race, out.any, out.anyKo].join('|')"
        ),
        "123|e|0|fulfilled:1,rejected:e|vite|b|AggregateErrora"
    );
    assert_eq!(
        eval("String(Promise.resolve()) + (Promise.resolve(1) instanceof Promise)"),
        "[object Promise]true"
    );
    assert!(eval("Promise()").contains("TypeError"));
    assert!(eval("new Promise(1)").contains("TypeError"));

    // Un rejet sans gestionnaire est signalé dans la console, un rejet géré non.
    let mut vm = Vm::new();
    vm.eval("Promise.reject(new Error('perdu')); Promise.reject('géré').catch(() => {});")
        .expect("script valide");
    let messages = vm.take_console();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].level, "error");
    assert!(
        messages[0].text.contains("Error: perdu"),
        "{}",
        messages[0].text
    );
}

#[test]
fn async_functions() {
    assert_eq!(
        eval_then(
            "var out = []; async function f(x) { out.push('debut'); const v = await x; out.push('apres ' + v); return v + 1; }
             f(1).then(v => out.push('fin ' + v)); out.push('sync');",
            "out.join()"
        ),
        "debut,sync,apres 1,fin 2"
    );
    assert_eq!(
        eval("async function f() {} (f() instanceof Promise) + typeof f"),
        "truefunction"
    );
    // Exceptions : `await` d'un rejet lève, `try`/`catch` le rattrape.
    assert_eq!(
        eval_then(
            "var out = []; async function f() { try { await Promise.reject('r'); } catch (e) { out.push('c:' + e); } throw new Error('fin'); }
             f().catch(e => out.push(e.message));",
            "out.join()"
        ),
        "c:r,fin"
    );
    // Boucles, appels imbriqués, fonctions fléchées et méthodes async.
    assert_eq!(
        eval_then(
            "var out; const double = async x => (await x) * 2;
             const o = { async somme(...v) { let s = 0; for (const x of v) s += await double(x); return s; } };
             class C { async m() { return await o.somme(1, 2, 3); } static async s() { return 'st'; } }
             (async () => { out = (await new C().m()) + (await C.s()); })();",
            "out"
        ),
        "12st"
    );
    // `await` d'une valeur ordinaire, d'un thenable ; variables capturées.
    assert_eq!(
        eval_then(
            "var out; async function f() { let n = 0; const inc = () => ++n; await null; inc(); await { then(ok) { ok(inc()); } }; return n; }
             f().then(v => { out = v; });",
            "out"
        ),
        "2"
    );
    // Entrelacement de deux fonctions async.
    assert_eq!(
        eval_then(
            "var out = []; async function f(nom) { for (let i = 0; i < 2; i++) { out.push(nom + i); await 0; } }
             f('a'); f('b');",
            "out.join('')"
        ),
        "a0b0a1b1"
    );
    assert_eq!(
        eval_then(
            "var out; Promise.all([1, 2, 3].map(async x => x * 2)).then(v => { out = v.join(); });",
            "out"
        ),
        "2,4,6"
    );
    // Hors d'une fonction async, `await` reste un identifiant.
    assert_eq!(eval("var await = 2; await * 2"), "4");
    assert!(eval("function f() { await 1; }").contains("SyntaxError"));
    assert_eq!(eval("const async = 5; async + 1"), "6");
    assert_eq!(eval("const async = x => x * 2; async(4)"), "8");

    // Le ramasse-miettes peut passer pendant une longue chaîne de microtâches.
    let mut vm = Vm::new();
    vm.eval("var total = 0; (async () => { for (let i = 0; i < 20000; i++) { total += (await { v: [i] }).v[0]; } })();")
        .expect("script valide");
    let total = vm.eval("total").expect("lecture");
    assert_eq!(vm.display(&total), "199990000");
    assert!(vm.collections() > 0, "le ramasse-miettes est passé");
    assert!(
        vm.live_objects() < 5_000,
        "{} objets vivants",
        vm.live_objects()
    );
}

#[test]
fn regular_expressions() {
    assert_eq!(
        eval("/a+/.test('caab') + ':' + /^a/.test('ba')"),
        "true:false"
    );
    assert_eq!(
        eval(
            r"const m = /(\d+)-(\d+)/.exec('tel 12-345 fin'); [m[0], m[1], m[2], m.index, m.input, m.length].join()"
        ),
        "12-345,12,345,4,tel 12-345 fin,3"
    );
    assert_eq!(eval("/x/.exec('abc')"), "null");
    assert_eq!(
        eval(
            r"const m = /(?<an>\d{4})-(?<mois>\d\d)/.exec('le 2026-11'); m.groups.an + '/' + m.groups.mois"
        ),
        "2026/11"
    );
    // Drapeau g : `lastIndex` avance, puis revient à zéro.
    assert_eq!(
        eval(
            "const re = /a./g; const s = 'a1 a2 a3'; const vus = []; let m;
             while ((m = re.exec(s))) vus.push(m[0] + '@' + m.index + '>' + re.lastIndex);
             vus.join() + ' ' + re.lastIndex"
        ),
        "a1@0>2,a2@3>5,a3@6>8 0"
    );
    assert_eq!(
        eval(
            "const re = /b/y; re.lastIndex = 1; re.test('abc') + ':' + re.lastIndex + ':' + re.test('abc')"
        ),
        "true:2:false"
    );
    // Propriétés et conversions.
    assert_eq!(
        eval(
            r"const re = /a\/b/gi; [re.source, re.flags, re.global, re.ignoreCase, re.multiline, String(re), typeof re].join(' ')"
        ),
        r"a\/b gi true true false /a\/b/gi object"
    );
    assert_eq!(
        eval("String(new RegExp('a/b')) + new RegExp('') + new RegExp(/x/g, 'i')"),
        r"/a\/b//(?:)//x/i"
    );
    assert_eq!(eval("new RegExp('^\\\\d+$').test('123')"), "true");
    assert_eq!(eval("/a/ instanceof RegExp"), "true");
    assert_eq!(
        eval("Object.prototype.toString.call(/a/)"),
        "[object RegExp]"
    );
    // Méthodes de String.
    assert_eq!(eval("'a1b22c333'.match(/\\d+/g).join()"), "1,22,333");
    assert_eq!(eval("'abc'.match(/x/g)"), "null");
    assert_eq!(
        eval("const m = 'abc'.match(/(b)(c)/); m.index + m[1] + m[2]"),
        "1bc"
    );
    assert_eq!(eval("'abc'.match('b').index"), "1");
    assert_eq!(
        eval("[...'a1b2'.matchAll(/[a-z](\\d)/g)].map(m => m[1] + '@' + m.index).join()"),
        "1@0,2@2"
    );
    assert!(eval("'a'.matchAll(/a/)").contains("TypeError"));
    assert_eq!(
        eval("'abc'.search(/c/) + ':' + 'abc'.search(/x/) + ':' + 'héé'.search(/é/)"),
        "2:-1:1"
    );
    assert_eq!(
        eval("'2026-11-12'.replace(/(\\d+)-(\\d+)-(\\d+)/, '$3/$2/$1')"),
        "12/11/2026"
    );
    assert_eq!(eval("'a b  c'.replace(/\\s+/g, '_')"), "a_b_c");
    assert_eq!(
        eval("'aaa'.replace(/a/, 'b') + 'aaa'.replaceAll(/a/g, 'b')"),
        "baabbb"
    );
    assert!(eval("'a'.replaceAll(/a/, 'b')").contains("TypeError"));
    assert_eq!(
        eval("'jean dupont'.replace(/(?<p>\\w+) (?<n>\\w+)/, '$<n>, $<p> [$&] [$`] [$\\'] $$ $9')"),
        "dupont, jean [jean dupont] [] [] $ $9"
    );
    assert_eq!(
        eval("'a-b-c'.replace(/-(\\w)/g, (tout, lettre, index) => lettre.toUpperCase() + index)"),
        "aB1C3"
    );
    assert_eq!(eval("'abc'.replace(/x*/g, '-')"), "-a-b-c-");
    assert_eq!(eval("'xay'.replace('a', \"[$`|$&|$']\")"), "x[x|a|y]y");
    assert_eq!(eval("'a, b ;c'.split(/\\s*[,;]\\s*/).join('|')"), "a|b|c");
    assert_eq!(
        eval("'a1b2c'.split(/(\\d)/).join('|') + ' ' + 'abc'.split(/(?:)/).join('|')"),
        "a|1|b|2|c a|b|c"
    );
    assert_eq!(
        eval("'a,b,c'.split(/,/, 2).join('|') + ''.split(/x/).length + ''.split(/(?:)/).length"),
        "a|b10"
    );
    // Unicode : index en unités UTF-16, classes de propriétés.
    assert_eq!(eval("const m = /b/.exec('😀b'); m.index"), "2");
    assert_eq!(eval("'Été à Paris'.match(/\\p{Lu}/gu).join('')"), "ÉP");
    assert_eq!(eval("'aXbxc'.split(/x/i).join('')"), "abc");
    assert_eq!(
        eval(
            "[['a', ','], ['a,', ','], [',a', ','], [',', ','], ['', ','], ['a--b', '--'], ['a-b', '--'],
              ['é€é', '€'], ['a,b,c', ',', 2], ['abc', ',', 0], ['abc', ',', 1], ['a,b', undefined, 1]]
              .map(([text, by, limit]) => JSON.stringify(text.split(by, limit))).join(' ')"
        ),
        r#"["a"] ["a",""] ["","a"] ["",""] [""] ["a","b"] ["a-b"] ["é","é"] ["a","b"] [] ["abc"] ["a,b"]"#
    );
    // Erreurs de syntaxe et motifs explosifs.
    assert!(eval("new RegExp('(')").contains("SyntaxError"));
    assert!(eval("new RegExp('a', 'gg')").contains("SyntaxError"));
    assert!(
        eval("/(a+)+$/.test('aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaab')")
            .contains("RangeError")
    );
    // Division et littéral ne se confondent pas.
    assert_eq!(
        eval("const a = 8, g = 2; a / 2 / g + (/2/.test('12') ? 1 : 0)"),
        "3"
    );
}

#[test]
fn eval_reflect_and_function_names() {
    // `eval` évalue dans la portée globale.
    assert_eq!(
        eval("eval('1 + 2') + eval(4) + eval('var créé = 10; créé')"),
        "17"
    );
    assert_eq!(eval("eval('var x = 5'); x"), "5");
    assert!(eval("eval('var = 1')").contains("SyntaxError"));
    assert_eq!(
        eval("try { eval('('); } catch (e) { e instanceof SyntaxError }"),
        "true"
    );
    assert_eq!(
        eval("const f = new Function('return 40 + 2'); f() + Function('x', 'return x * 2')(4)"),
        "50"
    );
    assert_eq!(eval("function f() { return eval('1 + 1'); } f()"), "2");

    // Noms inférés des fonctions et classes anonymes.
    assert_eq!(
        eval(
            "const fleche = () => {}; let fn = function () {}; var cls = class {}; let autre; autre = function* () {};
             const o = { methode() {}, prop: () => {}, [Symbol.iterator]: function () {} };
             const { defaut = () => {} } = {}; const nommee = function interne() {};
             [fleche.name, fn.name, cls.name, autre.name, o.methode.name, o.prop.name, defaut.name, nommee.name, (() => {}).name].join()"
        ),
        "fleche,fn,cls,autre,methode,prop,defaut,interne,"
    );
    assert_eq!(
        eval("const C = class extends (function () {}) {}; C.name + Object.getPrototypeOf(C).name"),
        "C"
    );
    assert_eq!(
        eval(
            "const d = Object.getOwnPropertyDescriptor(function f(a, b) {}, 'length'); [d.value, d.writable, d.enumerable, d.configurable].join()"
        ),
        "2,false,false,true"
    );

    // Reflect.
    assert_eq!(
        eval(
            "const o = { a: 1 }; const s = Symbol('s');
             [Reflect.has(o, 'a'), Reflect.get(o, 'a'), Reflect.set(o, 'b', 2), o.b, Reflect.defineProperty(o, s, { value: 3 }),
              Reflect.ownKeys(o).length, Reflect.deleteProperty(o, 'a'), 'a' in o, Reflect.getPrototypeOf(o) === Object.prototype,
              Reflect.isExtensible(o), Reflect.preventExtensions(o), Reflect.isExtensible(o), Reflect.setPrototypeOf(o, null)].join()"
        ),
        "true,1,true,2,true,3,true,false,true,true,true,false,false"
    );
    assert_eq!(
        eval(
            "Reflect.apply(Math.max, null, [1, 5, 3]) + Reflect.apply(function () { return this.v; }, { v: 10 }, [])"
        ),
        "15"
    );
    assert_eq!(
        eval(
            "class A { constructor(x) { this.x = x; } } class B extends A {} const b = Reflect.construct(A, [7], B); b.x + ':' + (b instanceof B)"
        ),
        "7:true"
    );
    assert_eq!(
        eval("Reflect.get({ get v() { return this.w; } }, 'v', { w: 9 })"),
        "9"
    );
    assert!(eval("Reflect.construct(() => {}, [])").contains("TypeError"));
    assert!(eval("Reflect.get(1, 'a')").contains("TypeError"));
    assert_eq!(eval("String(Reflect)"), "[object Reflect]");
}

/// Chargeur de modules de test : les textes sont dans `vm.host`, sous leur nom.
fn test_loader(vm: &mut Vm, specifier: &str, _referrer: &str) -> Result<(String, String), String> {
    let name = specifier.trim_start_matches("./");
    let sources = vm
        .host
        .as_ref()
        .and_then(|h| h.downcast_ref::<Vec<(&'static str, &'static str)>>())
        .ok_or("pas de modules")?;
    sources
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(n, source)| ((*n).to_owned(), (*source).to_owned()))
        .ok_or_else(|| format!("{name} absent"))
}

/// Évalue le module `main` parmi `modules`, puis l'expression globale `probe`.
fn eval_modules(modules: &[(&'static str, &'static str)], probe: &str) -> String {
    let mut vm = Vm::new();
    vm.host = Some(Box::new(modules.to_vec()));
    vm.set_module_loader(test_loader);
    let main = modules
        .iter()
        .find(|(n, _)| *n == "main")
        .map_or("", |(_, s)| s);
    if let Err(error) = vm.eval_module(main, "main") {
        return format!("ERREUR {error}");
    }
    match vm.eval(probe) {
        Ok(value) => vm.display(&value),
        Err(error) => format!("ERREUR {error}"),
    }
}

#[test]
fn modules() {
    // Imports nommés, par défaut, renommés, espace de noms.
    assert_eq!(
        eval_modules(
            &[
                ("main", "import defaut, { un, deux as two, somme } from './maths';
                          import * as maths from './maths';
                          globalThis.out = [defaut, un, two, somme(un, two), Object.keys(maths).join('|'), Object.prototype.toString.call(maths), typeof maths.somme].join();"),
                ("maths", "export const un = 1; export let deux = 2; export function somme(a, b) { return a + b; }
                           export default 'défaut';"),
            ],
            "out"
        ),
        "défaut,1,2,3,default|deux|somme|un,[object Module],function"
    );
    // Les liaisons sont vivantes : l'importateur voit les modifications.
    assert_eq!(
        eval_modules(
            &[
                ("main", "import { compteur, incrementer } from './etat'; const avant = compteur; incrementer(); incrementer();
                          globalThis.out = avant + ':' + compteur;"),
                ("etat", "export let compteur = 0; export function incrementer() { compteur++; }"),
            ],
            "out"
        ),
        "0:2"
    );
    // Un module n'est évalué qu'une fois, dépendances d'abord ; sa portée est
    // privée et `this` y vaut `undefined`.
    assert_eq!(
        eval_modules(
            &[
                ("main", "import './a'; import './b'; import { trace } from './journal'; const prive = 1;
                          globalThis.out = trace.join() + ':' + typeof this + ':' + typeof globalThis.prive + ':' + import.meta.url;"),
                ("a", "import { trace } from './journal'; import './b'; trace.push('a');"),
                ("b", "import { trace } from './journal'; trace.push('b');"),
                ("journal", "export const trace = []; trace.push('journal');"),
            ],
            "out + ':' + typeof trace"
        ),
        "journal,b,a:undefined:undefined:main:undefined"
    );
    // Réexportations : nommées, en bloc, sous un espace de noms, par défaut.
    assert_eq!(
        eval_modules(
            &[
                ("main", "import { x, y as z, tout, d, local } from './facade'; globalThis.out = [x, z, tout.x, d, local].join();"),
                ("facade", "export * from './base'; export { y } from './base'; export * as tout from './base';
                            export { default as d } from './base'; const local = 'ici'; export { local };"),
                ("base", "export const x = 1, y = 2; export default 3;"),
            ],
            "out"
        ),
        "1,2,1,3,ici"
    );
    // Formes de `export default` et inférence du nom.
    assert_eq!(
        eval_modules(
            &[
                ("main", "import f from './f'; import C from './c'; import g from './g'; import v from './v';
                          globalThis.out = [f(), f.name, new C().m(), C.name, g.name, v].join();"),
                ("f", "export default function nommee() { return 'f'; }"),
                ("c", "export default class Classe { m() { return 'm'; } }"),
                ("g", "export default () => {};"),
                ("v", "const a = 20; export default a * 2 + 2;"),
            ],
            "out"
        ),
        "f,nommee,m,Classe,default,42"
    );
    // Cycle d'importations : les fonctions hissées sont utilisables, une
    // liaison pas encore initialisée lève ReferenceError.
    assert_eq!(
        eval_modules(
            &[
                (
                    "main",
                    "import { pair } from './pair'; globalThis.out = pair(10) + ':' + pair(7);"
                ),
                (
                    "pair",
                    "import { impair } from './impair'; export function pair(n) { return n === 0 ? true : impair(n - 1); }"
                ),
                (
                    "impair",
                    "import { pair } from './pair'; export function impair(n) { return n === 0 ? false : pair(n - 1); }"
                ),
            ],
            "out"
        ),
        "true:false"
    );
    assert!(
        eval_modules(
            &[
                ("main", "import { b } from './b'; export const a = 1;"),
                ("b", "import { a } from './main'; export const b = a + 1;"),
            ],
            "1"
        )
        .contains("ReferenceError")
    );
    // Fermetures et async dans un module gardent sa portée.
    assert_eq!(
        eval_modules(
            &[
                (
                    "main",
                    "import { lire } from './m'; globalThis.out = 'attente'; lire().then(v => { globalThis.out = v; });"
                ),
                (
                    "m",
                    "const secret = 7; export async function lire() { await null; return secret * 6; }"
                ),
            ],
            "out"
        ),
        "42"
    );
    // Erreurs.
    for (modules, expected) in [
        (
            &[
                ("main", "import { absent } from './m';"),
                ("m", "export const x = 1;"),
            ][..],
            "does not export",
        ),
        (&[("main", "import './nulle-part';")][..], "not found"),
        (
            &[("main", "import './m';"), ("m", "export const = 1;")][..],
            "SyntaxError",
        ),
        (
            &[("main", "import './m';"), ("m", "throw new Error('boum');")][..],
            "Error: boum",
        ),
        (
            &[("main", "export const a = 1; export { a };")][..],
            "exported twice",
        ),
        (
            &[
                ("main", "import { a } from './m'; import { a } from './m';"),
                ("m", "export const a = 1;"),
            ][..],
            "imported twice",
        ),
        (
            &[
                ("main", "export { inconnu } from './m';"),
                ("m", "export const a = 1;"),
            ][..],
            "re-exports",
        ),
        (&[("main", "function f() { await 1; }")][..], "SyntaxError"),
        (&[("main", "var await;")][..], "SyntaxError"),
        (&[("main", "new import('./m');")][..], "SyntaxError"),
        (&[("main", "import();")][..], "SyntaxError"),
    ] {
        let result = eval_modules(modules, "1");
        assert!(result.contains(expected), "{modules:?} → {result}");
    }
    // `import()` : une promesse de l'espace de noms, réglée après le code
    // synchrone ; le module n'est évalué qu'une fois.
    assert_eq!(
        eval_modules(
            &[
                ("main", "const trace = []; const p = import('./m'); trace.push(typeof p.then);
                          p.then(ns => import('./m').then(again => {
                              globalThis.out = [...trace, ns.a, ns === again, globalThis.evaluations].join();
                          }));
                          trace.push('fin');"),
                ("m", "export const a = 1; globalThis.evaluations = (globalThis.evaluations || 0) + 1;"),
            ],
            "out"
        ),
        "function,fin,1,true,1"
    );
    assert_eq!(
        eval_modules(
            &[
                ("main", "Promise.allSettled([import('./absent'), import('./casse'), import({ toString() { throw 7; } }), import('./m', {})])
                              .then(r => { globalThis.out = r.map(x => x.status === 'fulfilled' ? 'ok' : (x.reason.name || x.reason)).join(); });"),
                ("casse", "export const a = ;"),
                ("m", "export default 1;"),
            ],
            "out"
        ),
        "TypeError,SyntaxError,7,ok"
    );
    // `await` au premier niveau : le module qui l'importe attend sa fin.
    assert_eq!(
        eval_modules(
            &[
                (
                    "main",
                    "import { valeur, trace } from './lent'; trace.push('main');
                          const plus = await Promise.resolve(valeur + 1);
                          for await (const x of [Promise.resolve(10)]) trace.push(x);
                          globalThis.out = [plus, ...trace].join();"
                ),
                (
                    "lent",
                    "export const trace = ['début']; export const valeur = await new Promise(r => r(41)); trace.push('fin');"
                ),
            ],
            "out"
        ),
        "42,début,fin,main,10"
    );
    assert!(
        eval_modules(
            &[
                ("main", "import './casse';"),
                ("casse", "await Promise.reject(new RangeError('x'));")
            ],
            "1"
        )
        .contains("RangeError")
    );
    // Hors d'un module, `import` et `export` restent refusés.
    assert!(eval("import x from 'y'").contains("SyntaxError"));
    assert!(eval("export const a = 1").contains("SyntaxError"));
    assert!(eval("import.meta").contains("SyntaxError"));
    assert_eq!(
        crate::module_requests(
            "import a from 'x'; export * from 'y'; import 'x'; export { b } from 'z';"
        )
        .expect("module valide"),
        ["x", "y", "z"]
    );
}

#[test]
fn async_generators_and_for_await() {
    // `next()` rend une promesse ; les valeurs rendues sont attendues.
    assert_eq!(
        eval_then(
            "var out = []; async function* g() { yield 1; const v = await Promise.resolve(2); yield v; yield Promise.resolve(3); return 'fin'; }
             const it = g();
             (async () => { for (let i = 0; i < 5; i++) { const r = await it.next(); out.push(r.value + ':' + r.done); } })();",
            "out.join()"
        ),
        "1:false,2:false,3:false,fin:true,undefined:true"
    );
    assert_eq!(
        eval(
            "async function* g() {} const it = g(); [it.next() instanceof Promise, it[Symbol.asyncIterator]() === it, Object.prototype.toString.call(it), typeof it.return].join()"
        ),
        "true,true,[object AsyncGenerator],function"
    );
    // for await : itérables asynchrones, synchrones, promesses dans un tableau.
    assert_eq!(
        eval_then(
            "var out = []; async function* compte(n) { for (let i = 1; i <= n; i++) { await null; yield i; } }
             (async () => {
               for await (const v of compte(3)) out.push(v);
               for await (const v of [Promise.resolve('a'), 'b']) out.push(v);
               for await (const [k, v] of new Map([['x', 1]])) out.push(k + v);
               const source = { [Symbol.asyncIterator]() { let n = 0; return { next: async () => ({ value: n, done: n++ >= 2 }) }; } };
               for await (const v of source) out.push('s' + v);
               out.push('fin');
             })();",
            "out.join()"
        ),
        "1,2,3,a,b,x1,s0,s1,fin"
    );
    // Les requêtes sont servies dans l'ordre, même émises d'un coup.
    assert_eq!(
        eval_then(
            "var out = []; async function* g() { yield 'a'; yield 'b'; }
             const it = g(); Promise.all([it.next(), it.next(), it.next()]).then(rs => { out = rs.map(r => r.value + ':' + r.done); });",
            "out.join()"
        ),
        "a:false,b:false,undefined:true"
    );
    // Exceptions : levées dans le générateur, rattrapées, ou propagées en rejet.
    assert_eq!(
        eval_then(
            "var out = []; async function* g() { try { yield 1; } catch (e) { out.push('rattrapé ' + e); yield 2; } throw new Error('boum'); }
             (async () => {
               const it = g(); await it.next(); out.push((await it.throw('x')).value);
               try { await it.next(); } catch (e) { out.push(e.message); }
               out.push((await it.next()).done);
               try { for await (const v of (async function* () { yield 1; throw 'arrêt'; })()) out.push(v); } catch (e) { out.push(e); }
               try { for await (const v of [Promise.reject('rejet')]) out.push(v); } catch (e) { out.push(e); }
             })();",
            "out.join()"
        ),
        "rattrapé x,2,boum,true,1,arrêt,rejet"
    );
    // return() et throw() sur un générateur non démarré ou terminé.
    assert_eq!(
        eval_then(
            "var out = []; async function* g() { yield 1; }
             (async () => {
               const a = g(); const r = await a.return(Promise.resolve('tôt')); out.push(r.value + ':' + r.done, (await a.next()).done);
               const b = g(); try { await b.throw('jeté'); } catch (e) { out.push(e); }
               const c = g(); await c.next(); await c.next(); out.push((await c.return(9)).value);
             })();",
            "out.join()"
        ),
        "tôt:true,true,jeté,9"
    );
    // yield* délègue à un itérable asynchrone ou synchrone ; méthodes de classe.
    assert_eq!(
        eval_then(
            "var out = []; async function* interne() { yield 1; yield 2; }
             class C { async *tout() { yield 0; yield* interne(); yield* [3, 4]; } static async *s() { yield 's'; } }
             const o = { async *m() { yield 'm'; } };
             (async () => {
               for await (const v of new C().tout()) out.push(v);
               for await (const v of C.s()) out.push(v);
               for await (const v of o.m()) out.push(v);
               const expr = async function* () { yield 'e'; }; for await (const v of expr()) out.push(v);
             })();",
            "out.join('')"
        ),
        "01234sme"
    );
    // break quitte la boucle ; les étiquettes et continue fonctionnent.
    assert_eq!(
        eval_then(
            "var out = []; async function* infini() { let i = 0; while (true) yield i++; }
             (async () => { for await (const v of infini()) { if (v === 1) continue; if (v > 3) break; out.push(v); } out.push('fin'); })();",
            "out.join()"
        ),
        "0,2,3,fin"
    );
    assert!(eval("function f() { for await (const x of []) {} }").contains("SyntaxError"));
    assert!(eval("async function f() { for await (const x in {}) {} }").contains("SyntaxError"));
    assert!(eval("async function* g() {} new g()").contains("TypeError"));
    assert_eq!(
        eval_then(
            "var out; (async function* () {})().next.call({}).catch(e => { out = e.name; });",
            "out"
        ),
        "TypeError"
    );
}

#[test]
fn array_methods_are_generic() {
    // Les méthodes opèrent sur tout objet muni d'une longueur.
    assert_eq!(
        eval(
            "const o = { length: 3, 0: 'a', 1: 'b', 2: 'c' };
             const A = Array.prototype;
             [A.join.call(o, '-'), A.map.call(o, x => x + x).join(), A.indexOf.call(o, 'c'), A.slice.call(o, 1).join(),
              A.includes.call('xyz', 'y'), A.reduce.call(o, (a, b) => a + b), A.push.call(o, 'd'), o.length, o[3],
              A.pop.call(o), o.length, A.shift.call(o), o[0], o.length, A.filter.call('abc', c => c > 'a').join('')].join()"
        ),
        "a-b-c,aa,bb,cc,2,b,c,true,abc,4,4,d,d,3,a,b,2,bc"
    );
    // Trous : sautés par forEach/map, lus comme undefined par find, préservés par slice.
    assert_eq!(
        eval(
            "const a = [1, , 3]; let vus = 0; a.forEach(() => vus++);
             [vus, a.map(x => x * 2).length, 1 in a.map(x => x), a.findIndex(x => x === undefined), 1 in a.slice(), a.indexOf(undefined), a.includes(undefined)].join()"
        ),
        "2,3,false,1,false,-1,true"
    );
    // Les éléments hérités du prototype sont vus.
    assert_eq!(
        eval("Array.prototype[1] = 'p'; const r = [0, , 2].join(); delete Array.prototype[1]; r"),
        "0,p,2"
    );
    assert_eq!(
        eval(
            "[3, 1, 2].toSorted().join() + [1, 2, 3].toReversed().join() + [1, 2, 3].with(1, 9).join() + [1, 2, 3].toSpliced(0, 1).join()"
        ),
        "1,2,33,2,11,9,32,3"
    );
    assert_eq!(eval("[1, 2, 3, 4, 5].copyWithin(0, 3).join()"), "4,5,3,4,5");
    assert_eq!(
        eval("const a = [5, , 1, undefined, 3]; a.sort(); [a.join(), 4 in a, a.length].join('|')"),
        "1,3,5,,|false|5"
    );
    assert_eq!(
        eval(
            "[[1, [2]], [3]].flat().length + ':' + [1, [2, [3, [4]]]].flat(Infinity).join() + ':' + [1, 2].flatMap(x => [x, [x]]).length"
        ),
        "3:1,2,3,4:4"
    );
    assert_eq!(
        eval(
            "const it = Array.prototype.entries.call({ length: 2, 0: 'x', 1: 'y' }); [...it].join('|')"
        ),
        "0,x|1,y"
    );
    assert_eq!(
        eval("const a = [1]; const it = a.values(); a.push(2); [...it].join()"),
        "1,2"
    );
    assert_eq!(
        eval("Array.from({ length: 2, 0: 'a', 1: 'b' }, (v, i) => v + i).join()"),
        "a0,b1"
    );
    assert!(eval("[].reduce((a, b) => a)").contains("TypeError"));
    assert!(eval("Array.prototype.forEach.call(null, () => {})").contains("TypeError"));
    assert!(eval("[1].forEach(1)").contains("TypeError"));
    // Une longueur démesurée est arrêtée par le budget, pas par un blocage.
    let mut vm = Vm::new();
    vm.set_budget(Some(100_000));
    assert!(
        vm.eval("Array.prototype.forEach.call({ length: 2 ** 53 }, () => {})")
            .is_err()
    );
    assert!(vm.was_interrupted());
}

#[test]
fn typed_arrays_and_buffers() {
    assert_eq!(
        eval(
            "const b = new ArrayBuffer(8); const u8 = new Uint8Array(b); const u32 = new Uint32Array(b, 4, 1);
             u8[0] = 257; u8[1] = -1; u32[0] = 0x01020304; u8[9] = 5;
             [u8.length, u8[0], u8[1], u8[4], u8[7], u8[9], u32.byteOffset, u32.byteLength, b.byteLength, u8.buffer === b,
              Object.prototype.toString.call(u8), u8 instanceof Uint8Array, Uint8Array.BYTES_PER_ELEMENT, '9' in u8, 1 in u8].join()"
        ),
        "8,1,255,4,1,,4,4,8,true,[object Uint8Array],true,1,false,true"
    );
    // Conversions à l'écriture.
    assert_eq!(
        eval(
            "const c = new Uint8ClampedArray([300, -5, 1.5, 2.5]); const i8 = new Int8Array([200]); const f32 = new Float32Array([0.1]);
             const f16 = new Float16Array([1.5, 65520, 1e-8]); const i16 = Int16Array.of(70000, '12');
             [c.join(), i8[0], f32[0] === Math.fround(0.1), f16.join(), i16.join()].join('|')"
        ),
        "255,0,2,2|-56|true|1.5,Infinity,0|4464,12"
    );
    // Méthodes : celles d'Array, plus les variantes typées.
    assert_eq!(
        eval(
            "const a = new Float64Array([3, 1, 2]);
             [a.map(x => x * 2).join(), a.filter(x => x > 1).join(), a.slice(1).join(), a.indexOf(2), a.includes(1),
              a.reduce((s, x) => s + x), [...a].join(), [...a.entries()].join('|'), a.toSorted().join(), a.join(),
              a.sort().join(), a.reverse().join(), a.fill(7, 1).join(), a.at(-1), a.subarray(1).length,
              new Float64Array([1, NaN, -0, 0, -1]).sort().join(), a.map(x => x) instanceof Float64Array, a.with(0, 9).join()].join(';')"
        ),
        "6,2,4;3,2;1,2;2;true;6;3,1,2;0,3|1,1|2,2;1,2,3;3,1,2;1,2,3;3,2,1;3,7,7;7;2;-1,0,0,1,NaN;true;9,7,7"
    );
    // Une vue partage les octets de son tampon ; subarray aussi, slice non.
    assert_eq!(
        eval(
            "const a = new Uint8Array([1, 2, 3, 4]); const vue = a.subarray(1, 3); const copie = a.slice(1, 3);
             vue[0] = 9; copie[1] = 8; const b = new Uint16Array(a.buffer); a.set([5, 6], 2);
             [a.join(), vue.join(), copie.join(), b.length, vue.byteOffset].join('|')"
        ),
        "1,9,5,6|9,5|2,8|2|1"
    );
    // Constructions.
    assert_eq!(
        eval(
            "[new Uint8Array(3).join(), new Uint8Array([1, 2]).join(), new Uint8Array(new Set([7, 8])).join(),
              new Int16Array(new Uint8Array([255])).join(), Uint8Array.from('123', Number).join(), new Uint8Array({ length: 2, 0: 4 }).join(),
              new Float32Array().length].join('|')"
        ),
        "0,0,0|1,2|7,8|255|1,2,3|4,0|0"
    );
    // DataView et boutisme.
    assert_eq!(
        eval(
            "const v = new DataView(new ArrayBuffer(8)); v.setUint16(0, 0x1234); v.setUint16(2, 0x1234, true); v.setFloat32(4, 1.5);
             [v.getUint8(0), v.getUint8(1), v.getUint8(2), v.getUint16(0, true), v.getInt8(3), v.getFloat32(4), v.byteLength, v.getFloat16(4)].join()"
        ),
        "18,52,52,13330,18,1.5,8,1.9375"
    );
    // Tampons redimensionnables et détachés.
    assert_eq!(
        eval(
            "const b = new ArrayBuffer(4, { maxByteLength: 8 }); const suit = new Uint8Array(b); const fixe = new Uint8Array(b, 0, 4);
             b.resize(8); const grand = [suit.length, fixe.length]; b.resize(2);
             const t = b.transfer(); [grand.join(), suit.length, fixe.length, b.detached, b.byteLength, t.byteLength, t.resizable, ArrayBuffer.isView(suit), b.slice === t.slice].join()"
        ),
        "8,4,0,0,true,0,2,true,true,true"
    );
    for source in [
        "new Uint8Array(-1)",
        "new Uint16Array(new ArrayBuffer(3))",
        "new Uint32Array(new ArrayBuffer(8), 2)",
        "new DataView(new ArrayBuffer(1)).getUint16(0)",
        "new ArrayBuffer(2 ** 40)",
        "new Uint8Array(new ArrayBuffer(2), 4)",
        "new ArrayBuffer(8, { maxByteLength: 4 })",
        "new Uint8Array(1).with(3, 0)",
    ] {
        assert!(
            eval(source).contains("RangeError"),
            "{source} → {}",
            eval(source)
        );
    }
    for source in [
        "Uint8Array(2)",
        "new (Object.getPrototypeOf(Uint8Array))()",
        "Uint8Array.prototype.length",
        "ArrayBuffer(1)",
        "const b = new ArrayBuffer(1); const a = new Uint8Array(b); b.transfer(); a.fill(0)",
        "new DataView({})",
        "Uint8Array.prototype.map.call([], x => x)",
    ] {
        assert!(
            eval(source).contains("TypeError"),
            "{source} → {}",
            eval(source)
        );
    }
    assert_eq!(
        eval("JSON.stringify(new Uint8Array([1, 2])) + Object.keys(new Uint8Array(2)).join()"),
        "{\"0\":1,\"1\":2}0,1"
    );
}

#[test]
fn bigints() {
    assert_eq!(
        eval("typeof 1n + ' ' + (2n ** 100n) + ' ' + (0xffn + 0b11n + 0o7n) + ' ' + 1_000n"),
        "bigint 1267650600228229401496703205376 265 1000"
    );
    assert_eq!(
        eval(
            "[7n / 2n, -7n / 2n, 7n % -2n, -7n % 2n, 5n - 8n, 3n * -4n, -(5n), ~5n, 1n << 70n, -5n >> 1n, 6n & 3n, 6n | 3n, 6n ^ 3n].join()"
        ),
        "3,-3,1,-1,-3,-12,-5,-6,1180591620717411303424,-3,2,7,5"
    );
    assert_eq!(
        eval("let x = 9007199254740993n; x++; ++x; x--; String(x) + ':' + (x += 2n)"),
        "9007199254740994:9007199254740996"
    );
    // Comparaisons et égalités, y compris avec des nombres et des chaînes.
    assert_eq!(
        eval(
            "[1n < 2, 2 < 1n, 1n == 1, 1n === 1, 1n == '1', 2n > 1.5, 1n < NaN, 10n > '9', 0n == false, 1n === 1n, 2n >= 2n, 1n < 'x'].join()"
        ),
        "true,false,true,false,true,true,false,true,true,true,true,false"
    );
    // Conversions.
    assert_eq!(
        eval(
            "[BigInt(42), BigInt('0x10'), BigInt(true), BigInt(' 12 '), Number(2n ** 64n), String(-3n), 5n + '', `${7n}`, (255n).toString(16), parseInt(1n), Boolean(0n), !!1n, 0n ? 'a' : 'b'].join()"
        ),
        "42,16,1,12,18446744073709552000,-3,5,7,ff,1,false,true,b"
    );
    assert_eq!(
        eval(
            "[BigInt.asUintN(8, -1n), BigInt.asIntN(8, 255n), BigInt.asIntN(64, 2n ** 63n), BigInt.asUintN(3, 9n)].join()"
        ),
        "255,-1,-9223372036854775808,1"
    );
    assert_eq!(
        eval(
            "const o = { 1n: 'a' }; o[1] + o['1'] + [10, 20][1n] + Object(1n).valueOf() + typeof Object(1n)"
        ),
        "aa201object"
    );
    assert_eq!(
        eval(
            "const m = new Map([[1n, 'un']]); m.get(1n) + m.has(1) + new Set([1n, 1n, 2n]).size + [1n, 2n].includes(1n) + [3n, 1n, 2n].sort().join()"
        ),
        "unfalse2true1,2,3"
    );
    assert_eq!(
        eval("Object.prototype.toString.call(1n) + (1n).constructor.name"),
        "[object BigInt]BigInt"
    );
    // Mélanges et conversions implicites interdits.
    for source in [
        "1n + 1",
        "1 * 2n",
        "+1n",
        "Math.abs(1n)",
        "1n >>> 0n",
        "BigInt(undefined)",
        "new BigInt(1)",
        "JSON.stringify({ a: 1n })",
        "BigInt.asIntN(8, 1)",
        "isNaN(1n)",
    ] {
        assert!(
            eval(source).contains("TypeError"),
            "{source} → {}",
            eval(source)
        );
    }
    for source in [
        "1n / 0n",
        "1n % 0n",
        "2n ** -1n",
        "BigInt(1.5)",
        "BigInt(NaN)",
        "2n ** (2n ** 30n)",
        "(1n).toString(1)",
        "1n << (2n ** 40n)",
    ] {
        assert!(
            eval(source).contains("RangeError"),
            "{source} → {}",
            eval(source)
        );
    }
    assert!(eval("BigInt('1.5')").contains("SyntaxError"));
    for source in ["1.5n", "1e3n", "01n", "1n2", ".5n"] {
        assert!(
            eval(source).contains("SyntaxError"),
            "{source} → {}",
            eval(source)
        );
    }
}

#[test]
fn bigint_typed_arrays() {
    assert_eq!(
        eval(
            "const a = new BigInt64Array([1n, -1n, 2n ** 63n]); const u = new BigUint64Array(a.buffer);
             const v = new DataView(new ArrayBuffer(8)); v.setBigInt64(0, -2n); a[0] = 5n;
             [a.join(), u[1], typeof a[0], a.map(x => x * 2n).join(), a.toSorted().join(), a.includes(5n), a.fill(7n, 2).join(),
              v.getBigUint64(0), v.getBigInt64(0), v.getUint8(7), BigInt64Array.BYTES_PER_ELEMENT, BigInt64Array.of(3n).with(0, 4n).join()].join('|')"
        ),
        "5,-1,-9223372036854775808|18446744073709551615|bigint|10,-2,0|-9223372036854775808,-1,5|true|5,-1,7|18446744073709551614|-2|254|8|4"
    );
    for source in [
        "new BigInt64Array([1])",
        "new BigInt64Array(1)[0] = 1",
        "new Uint8Array([1n])",
        "new BigInt64Array(new Uint8Array(1))",
        "new BigInt64Array(1).fill(1)",
    ] {
        assert!(
            eval(source).contains("TypeError"),
            "{source} → {}",
            eval(source)
        );
    }
}

#[test]
fn dates() {
    assert_eq!(
        eval(
            "const d = new Date(2022, 1, 1, 10, 20, 30, 456);
             [d.getTime(), d.getFullYear(), d.getMonth(), d.getDate(), d.getDay(), d.getHours(), d.getMinutes(), d.getSeconds(),
              d.getMilliseconds(), d.toISOString(), d.toUTCString(), d.toDateString(), d.getTimezoneOffset(), JSON.stringify(d)].join('|')"
        ),
        "1643710830456|2022|1|1|2|10|20|30|456|2022-02-01T10:20:30.456Z|Tue, 01 Feb 2022 10:20:30 GMT|Tue Feb 01 2022|0|\"2022-02-01T10:20:30.456Z\""
    );
    assert_eq!(
        eval(
            "const d = new Date(0); d.setFullYear(2000, 1, 29); d.setHours(25); const a = d.toISOString();
             d.setMonth(12); d.setDate(0); d.setMilliseconds(-1);
             [a, d.toISOString(), d.setTime(NaN), d.getFullYear(), String(d), d.setFullYear(1999), d.getMonth()].join('|')"
        ),
        "2000-03-01T01:00:00.000Z|2000-12-31T00:59:59.999Z|NaN|NaN|Invalid Date|915148800000|0"
    );
    assert_eq!(
        eval(
            "[Date.UTC(2020, 0), Date.parse('2020-01-01'), Date.parse('Wed, 01 Jan 2020 00:00:00 GMT'), Date.parse('x'), new Date('2020-01-01T00:00:00+01:00').getTime(),
              new Date(99, 0).getFullYear(), new Date(new Date(5)).getTime(), new Date(8.64e15 + 1).getTime(), typeof Date(), typeof Date.now(), new Date(2020, 0) < new Date(2021, 0)].join('|')"
        ),
        "1577836800000|1577836800000|1577836800000|NaN|1577833200000|1999|5|NaN|string|number|true"
    );
    // Une date préfère la chaîne dans `+`, le nombre dans les opérations numériques.
    assert_eq!(
        eval(
            "const d = new Date(86400000); [typeof (d + 1), d - 1, +d, d == d.toString(), `${d}` === d.toString(), d[Symbol.toPrimitive]('number')].join('|')"
        ),
        "string|86399999|86400000|true|true|86400000"
    );
    assert_eq!(
        eval("const o = { [Symbol.toPrimitive](h) { return h; } }; [`${o}`, o + '', o * 1].join()"),
        "string,default,NaN"
    );
    assert!(eval("new Date(NaN).toISOString()").contains("RangeError"));
    assert!(eval("Date.prototype.getTime.call({})").contains("TypeError"));
    assert!(eval("({ [Symbol.toPrimitive]() { return {}; } }) + 1").contains("TypeError"));
    assert_eq!(
        eval("new Date(NaN).toJSON() + Object.prototype.toString.call(new Date())"),
        "null[object Date]"
    );
}

#[test]
fn private_members_and_escaped_identifiers() {
    assert_eq!(
        eval(
            "class C {
               #x = 1; static #compte = 0; #m() { return this.#x * 2; } static #s() { return 'statique'; }
               get #g() { return 'lu'; } set #g(v) { this.#x = v; }
               static creer() { C.#compte++; return new C(); }
               tout() { this.#x += 10; this.#g = this.#x + 1; return [this.#x, this.#m(), this.#g, C.#s(), C.#compte, #x in this, #x in {}].join(); }
               static a(o) { return #x in o; }
             }
             const c = C.creer();
             [c.tout(), Object.keys(c).length, Object.getOwnPropertyNames(C).includes('#s'), Reflect.ownKeys(c).length,
              JSON.stringify(c), Object.getOwnPropertySymbols(c).length, C.a(c), C.a(new (class {})())].join('|')"
        ),
        "12,24,lu,statique,1,true,false|0|false|0|{}|0|true|false"
    );
    // Chaque classe a ses propres clés : un nom identique ne donne pas accès.
    assert!(
        eval("class A { #x = 1; static lire(o) { return o.#x; } } class B { #x = 2; } A.lire(new B())").contains("TypeError")
    );
    assert!(
        eval("class A { #x; static ecrire(o) { o.#x = 1; } } A.ecrire({})").contains("TypeError")
    );
    assert!(eval("class A { m() { return #x; } }").contains("SyntaxError"));
    // Une classe interne voit les noms privés de la classe englobante.
    assert_eq!(
        eval(
            "class Ext { #v = 7; interne() { const self = this; return new (class { lire() { return self.#v; } })().lire(); } } new Ext().interne()"
        ),
        "7"
    );
    // Les champs sont définis, sans passer par un mutateur hérité.
    assert_eq!(
        eval(
            "let appels = 0; class P { set x(v) { appels++; } } class E extends P { x = 1; f = () => 2; } const e = new E(); [appels, e.x, e.f.name, Object.hasOwn(e, 'x')].join()"
        ),
        "0,1,f,true"
    );
    // Identifiants écrits avec des échappements Unicode.
    assert_eq!(
        eval(
            "var \\u0061b = 2; var \\u{63}d = 3; ab + cd + (() => { let cl\\u0065 = 1; return cle; })()"
        ),
        "6"
    );
    assert_eq!(
        eval(
            "class U { #\\u{6F} = 4; static l(u) { return u.#o; } } U.l(new U()) + ({ \\u0078: 1 }).x"
        ),
        "5"
    );
    assert_eq!(eval("var ℘ = 1, a\u{200c}b = 2; ℘ + a\u{200c}b"), "3");
    assert!(eval("var \\u0031a = 1").contains("SyntaxError"));
    assert!(eval("var a\\x41 = 1").contains("SyntaxError"));
    assert_eq!(eval("#!/usr/bin/env rutilium\n1 + 1"), "2");
}

#[test]
fn early_errors() {
    // Chaque source est une erreur de syntaxe, signalée avant toute exécution.
    let rejected = [
        // Redéclarations.
        "let a; let a;",
        "let a; var a;",
        "{ let b; { var b; } }",
        "a => { let a; }",
        "switch (0) { case 1: let a; case 2: let a; }",
        "try {} catch (e) { let e; }",
        "{ function f() {} var f; }",
        // Mode strict.
        "'use strict'; 010",
        "'use strict'; '\\1'",
        "'use strict'; var eval;",
        "'use strict'; arguments = 1;",
        "'use strict'; eval++;",
        "'use strict'; delete x;",
        "'use strict'; var static;",
        "'use strict'; if (1) function f() {}",
        "function f() { 'use strict'; var yield; }",
        "function f(a, a) { 'use strict'; }",
        "function eval() { 'use strict'; }",
        "function f(a = 1) { 'use strict'; }",
        "'\\01'; 'use strict';",
        "class C { m() { var let; } }",
        // Mots réservés selon le contexte.
        "function* g() { var yield; }",
        "async function f() { var await; }",
        "function* g(x = yield) {}",
        "(function* yield() {})",
        "let let = 1",
        "v\\u0061r x = 1",
        "var x = tru\\u0065",
        "cl\\u0061ss C {}",
        // Noms privés.
        "class C { #a; #a; }",
        "class C { get #a() {} get #a() {} }",
        "class C { m() { this.#b } }",
        "this.#x",
        "class C { #constructor }",
        "class C { #a; m() { delete this.#a } }",
        // `super`, `new.target`, classes.
        "super.x",
        "function f() { super.x }",
        "class C { constructor() { super(); } }",
        "new.target",
        "class C { get constructor() {} }",
        "class C { static prototype() {} }",
        "class C { constructor() {} constructor() {} }",
        "class C { x = arguments; }",
        "class C { static { return; } }",
        "class C { static { await; } }",
        "class C { static { var arguments; } }",
        // Instructions et étiquettes.
        "x: x: 1",
        "if (1) class C {}",
        "while (1) function f() {}",
        "if (1) let x;",
        "for (;;) const a = 1;",
        // Littéraux.
        "({ a = 1 })",
        "f({ a = 1 })",
        "({ __proto__: 1, __proto__: 2 })",
        "({ get a(x) {} })",
        "({ set a() {} })",
        "1_000_",
        "1__0",
        "0x_1",
        "0_1",
        "`\\07`",
        "/(?<a>.)(?<a>.)/",
        "/a**/",
        "(a, a) => 1",
        "-a ** 2",
    ];
    for source in rejected {
        assert!(
            eval(source).contains("SyntaxError"),
            "devrait être refusé : {source}"
        );
    }
    // Ce qui y ressemble mais reste valide.
    assert_eq!(
        eval("var a; var a; function f(a, a) { return a } f(1, 2)"),
        "2"
    );
    assert_eq!(eval("010 + 1 + '\\101' + 08"), "9A8");
    assert_eq!(eval("if (1) function f() { return 1 } 1"), "1");
    assert_eq!(
        eval("({ a = 1 } = {}); [{ b = 2 }] = [{}]; for ({ c = 3 } of [{}]) ; [a, b, c].join()"),
        "1,2,3"
    );
    assert_eq!(
        eval(
            "var p, q; ({ __proto__: p, __proto__: q } = { __proto__: { v: 5 } }); q.v + ({ __proto__: 1 }).toString.name"
        ),
        "5toString"
    );
    assert_eq!(
        eval("var yield = 1, await = 2, let = 3, static = 4; yield + await + let + static"),
        "10"
    );
    assert_eq!(
        eval("function f() { return new.target } String(f())"),
        "undefined"
    );
    assert_eq!(eval("l: for (;;) { break l; } m: 1; m: 2"), "2");
    assert_eq!(eval("try {} catch (e) { var e; } 1"), "1");
    assert_eq!(eval("1_000.5_5e1_0"), "10005500000000");
    assert_eq!(
        eval("var o = { eval: 1, static: 2, v\\u0061r: 3 }; o.eval + o.static + o.var"),
        "6"
    );
    assert_eq!(
        eval(
            "class A { #a = 1; get #b() { return this.#a } set #b(v) {} static #b2; static t(o) { return o.#b } } A.t(new A)"
        ),
        "1"
    );
    assert_eq!(
        eval(
            "class B extends Object { constructor() { super(); this.x = () => super.toString; } } typeof new B().x"
        ),
        "function"
    );
    assert_eq!(
        eval("function g() { 'use strict' } function h(a, a) {} 0o17"),
        "15"
    );
    assert_eq!(eval("(-2) ** 2 + 2 ** -1"), "4.5");
    // Membres statiques : générateurs, blocs, ordre d'évaluation et `this`.
    assert_eq!(
        eval(
            "class C { static *g() { yield 1 } static async *h() {} static x = this.name + 1;
               static { C.y = this.x + '!'; } static z = C.y; static f = function () {}; static a = () => this }
             [C.g().next().value, C.x, C.y, C.z, C.f.name, C.a() === C].join()"
        ),
        "1,C1,C1!,C1!,f,true"
    );
    assert_eq!(
        eval(
            "var log = []; class D { static a = log.push('a'); m() {} static { log.push('b') }
               static [(log.push('k'), 'c')] = log.push('c'); static #p = 5; static r() { return D.#p } }
             log.join() + D.c + D.r()"
        ),
        "k,a,b,c45"
    );
    assert_eq!(eval("let\nx = 1; if (0) let\nx; x"), "1");
}

#[test]
fn iterators_are_closed() {
    // Quitter un itérateur avant son épuisement appelle `return()`.
    assert_eq!(
        eval(
            "var log = [];
             function it() { var i = 0; return { [Symbol.iterator]() { return this; },
                 next() { return { value: i++, done: i > 5 }; }, return() { log.push('ret'); return {}; } }; }
             for (var x of it()) { if (x == 1) break; }
             log.push('|'); var [a, b] = it();
             log.push('|'); try { for (var y of it()) throw 1; } catch (e) { log.push('c' + e); }
             log.push('|'); for (var z of it()) {}
             log.push('|'); (function () { for (var q of it()) return q; })();
             log.push('|'); dehors: for (var m of [1, 2]) { for (var n of it()) continue dehors; }
             log.push('|'); var [...tout] = it();
             log.join('')"
        ),
        "ret|ret|retc1||ret|retret|"
    );
    // Une exception pendant la déstructuration ferme aussi l'itérateur.
    assert_eq!(
        eval(
            "var ferme = 0; var source = { [Symbol.iterator]() { return { next() { return { value: 1, done: false }; }, return() { ferme++; return {}; } }; } };
             try { var [u = (() => { throw 2; })()] = { [Symbol.iterator]() { return { next() { return { done: false }; }, return() { ferme++; return {}; } }; } }; } catch (e) {}
             try { [{}.x.y] = source; } catch (e) {} ferme"
        ),
        "2"
    );
    // `Symbol.iterator` redéfini est respecté, même pour un tableau.
    assert_eq!(
        eval(
            "var a = [1, 2]; a[Symbol.iterator] = function* () { yield 9; }; var [x] = a; var r = [x, [...a].join()];
             delete Array.prototype[Symbol.iterator]; try { var [y] = [1]; } catch (e) { r.push(e.name); } r.join()"
        ),
        "9,9,TypeError"
    );
    // `return()` d'un générateur exécute ses blocs `finally`.
    assert_eq!(
        eval(
            "var log = []; function* g() { try { yield 1; yield 2; } finally { log.push('fin'); } }
             var it = g(); it.next(); log.push(JSON.stringify(it.return(5)), JSON.stringify(it.next()));
             for (var x of g()) break; var [k] = g();
             function* h() { try { yield 1; } finally { yield 7; } }
             var j = h(); j.next(); log.push(JSON.stringify(j.return(5)), JSON.stringify(j.next()));
             function* interne() { try { yield 1; } finally { log.push('i'); } }
             function* externe() { try { yield* interne(); } finally { log.push('o'); } }
             var e = externe(); e.next(); e.return(); log.join(' ')"
        ),
        "fin {\"value\":5,\"done\":true} {\"done\":true} fin fin {\"value\":7,\"done\":false} {\"value\":5,\"done\":true} i o"
    );
}

#[test]
fn iterator_helpers_and_set_operations() {
    assert_eq!(
        eval(
            "function* nombres() { let i = 1; while (true) yield i++; }
             var r = [];
             r.push(nombres().filter(n => n % 2).map((n, i) => n * 10 + i).drop(1).take(3).toArray().join('|'));
             r.push(nombres().take(4).reduce((a, b) => a + b), nombres().take(3).reduce((a, b) => a + b, 10));
             r.push(nombres().some(n => n > 3), nombres().take(3).every(n => n < 3), nombres().find(n => n * n > 20));
             r.push([1, 2].values().flatMap(n => [n, n * 2]).toArray().join('|'));
             var vus = []; [7, 8].values().forEach((v, i) => vus.push(i + ':' + v)); r.push(vus.join('|'));
             r.push(Iterator.concat([1], new Set([2]), ['a']).toArray().join('|'));
             r.push(Iterator.from({ next() { return { done: true }; } }) instanceof Iterator, typeof Iterator.prototype.map);
             r.push(Object.prototype.toString.call(nombres().map(x => x)), nombres() instanceof Iterator);
             r.join()"
        ),
        "31|52|73,10,16,true,false,5,1|2|2|4,0:7|1:8,1|2|a,true,function,[object Iterator Helper],true"
    );
    // Abandonner une aide ferme l'itérateur sous-jacent ; `Iterator` est abstrait.
    assert_eq!(
        eval(
            "var ferme = 0; var source = { __proto__: Iterator.prototype, next() { return { value: 1, done: false }; }, return() { ferme++; return {}; } };
             var aide = source.map(x => x); aide.next(); aide.return(); aide.return();
             source.find(x => true); try { source.map(1); } catch (e) { ferme += e.name; }
             class Mien extends Iterator {} var erreur; try { new Iterator(); } catch (e) { erreur = e.name; }
             [ferme, JSON.stringify(aide.next()), new Mien() instanceof Iterator, erreur].join()"
        ),
        "3TypeError,{\"done\":true},true,TypeError"
    );
    assert!(eval("[1].values().take(-1)").contains("RangeError"));
    assert!(
        eval("[1].values().reduce((a, b) => a).x; [].values().reduce((a, b) => a)")
            .contains("TypeError")
    );
    // Opérations ensemblistes.
    assert_eq!(
        eval(
            "var a = new Set([1, 2, 3]), b = new Set([3, 4]);
             var comme = { size: 2, has(v) { return v === 1 || v === 9; }, keys() { return [1, 9].values(); } };
             [[...a.union(b)].join(''), [...a.intersection(b)].join(''), [...a.difference(b)].join(''),
              [...a.symmetricDifference(b)].join(''), new Set([3]).isSubsetOf(a), a.isSupersetOf(b), a.isDisjointFrom(new Set([7])),
              [...a.union(comme)].join(''), [...a.intersection(comme)].join(''), a.isDisjointFrom(comme)].join()"
        ),
        "1234,3,12,124,true,false,true,1239,1,false"
    );
    assert!(eval("new Set().union([1])").contains("TypeError"));
    assert!(eval("new Set().union({ size: -1, has() {}, keys() {} })").contains("RangeError"));
    assert_eq!(
        eval("String(Symbol('a')) + String(Symbol.iterator)"),
        "Symbol(a)Symbol(Symbol.iterator)"
    );
    assert!(eval("'' + Symbol('a')").contains("TypeError"));
}

#[test]
fn generator_parameters_and_block_functions() {
    // Les paramètres d'un générateur sont liés à l'appel, le corps au premier `next()`.
    assert_eq!(
        eval(
            "var log = []; function* g(a = log.push('param')) { log.push('corps'); yield 1; }
             var it = g(); log.push('appel'); it.next();
             function* h([x]) {} var erreur; try { h(null); } catch (e) { erreur = e.name; }
             var tot = g(); [log.join('|'), erreur, JSON.stringify(tot.return(4)), JSON.stringify(tot.next())].join()"
        ),
        "param|appel|corps|param,TypeError,{\"value\":4,\"done\":true},{\"done\":true}"
    );
    assert!(
        eval("async function* ag(a = (() => { throw new RangeError('p'); })()) {} ag()")
            .contains("RangeError")
    );
    // Annexe B.3.3 : hors mode strict, une fonction déclarée dans un bloc
    // devient aussi une variable de la fonction englobante, une fois le bloc exécuté.
    assert_eq!(
        eval(
            "var r = [typeof f]; { function f() { return 1; } } r.push(typeof f, f());
             if (true) function g() { return 2; } r.push(g());
             (function () { r.push(typeof h); { function h() {} } r.push(typeof h); })();
             { let k; { function k() {} } } r.push(typeof k);
             try { throw {}; } catch ({ m }) { { function m() {} } } r.push(typeof m);
             switch (1) { case 1: function sw() { return 7; } } r.push(sw());
             r.join()"
        ),
        "undefined,function,1,2,undefined,function,undefined,undefined,7"
    );
    assert_eq!(
        eval("'use strict'; { function s() {} } typeof s"),
        "undefined"
    );
}

#[test]
fn regexp_symbol_methods() {
    // Les méthodes de String délèguent aux méthodes symboles de l'argument.
    assert_eq!(
        eval(
            "var faux = { [Symbol.replace](s, r) { return s + '|' + r; }, [Symbol.split](s, l) { return ['découpé', l]; },
                          [Symbol.match](s) { return 'm:' + s; }, [Symbol.search](s) { return 42; } };
             ['abc'.replace(faux, 'z'), 'a,b'.split(faux, 3).join(), 'x'.match(faux), 'x'.search(faux)].join()"
        ),
        "abc|z,découpé,3,m:x,42"
    );
    // Une expression modifiée par le script passe par `exec` redéfini.
    assert_eq!(
        eval(
            "var appels = 0; var re = /a/g; re.exec = function (s) { appels++; return null; };
             class Mienne extends RegExp { exec(s) { appels += 10; return super.exec(s); } }
             ['aaa'.replace(re, 'b'), appels, 'a1b2'.replace(new Mienne('\\\\d', 'g'), '#'), appels].join()"
        ),
        "aaa,1,a#b#,31"
    );
    // Comportement ordinaire inchangé.
    assert_eq!(
        eval(
            "['a-b_c'.split(/[-_]/).join(), 'abc'.search(/c/), 'aXbX'.replace(/x/gi, '$&$&'), 'abc'.match(/(?<l>b)/).groups.l,
              [...'a1b22'.matchAll(/\\d+/g)].map(m => m[0] + '@' + m.index).join('|'), 'aaa'.replaceAll('a', 'b'),
              Object.prototype.toString.call('a'.matchAll(/a/g)), /a/gi.flags, RegExp.prototype.source, RegExp[Symbol.species] === RegExp,
              'a1'.replace(/(?<n>\\d)/, '<$<n>>'), 'abc'.split('').length].join()"
        ),
        "a,b,c,2,aXXbXX,b,1@1|22@3,bbb,[object RegExp String Iterator],gi,(?:),true,a<1>,3"
    );
    for source in [
        "'a'.matchAll(/a/)",
        "'a'.replaceAll(/a/, 'b')",
        "var r = /a/y; Object.defineProperty(r, 'lastIndex', { writable: false }); r.exec('b')",
        "RegExp.prototype[Symbol.match].call(1, 'a')",
    ] {
        assert!(eval(source).contains("TypeError"), "{source}");
    }
}

#[test]
fn direct_eval_and_global_lexicals() {
    // `eval(…)` voit et modifie les variables de l'appelant ; ses `var` et
    // ses fonctions deviennent des variables de la fonction appelante.
    assert_eq!(
        eval(
            "function f(a) { var b = 2; let c = 3; eval('a = a + b + c; var d = 10; b = d; function g() { return 5; }');
                             return [a, b, d, g()].join(); }
             var x = 1;
             function portee() { var x = 2; return eval('x') + ':' + (0, eval)('x') + ':' + eval?.('x'); }
             function ceci() { return eval('this === globalThis') + ':' + eval('arguments.length'); }
             function flechee(v) { return (() => eval('v * 2'))(); }
             class C { #p = 7; m() { return eval('this.#p'); } }
             [f(1), portee(), ceci(1, 2), flechee(21), new C().m(), (function () { return eval('1; if (true) { 2 }'); })()].join('|')"
        ),
        "6,10,10,5|2:1:1|true:2|42|7|2"
    );
    // En mode strict, les `var` du code évalué lui restent locaux.
    assert_eq!(
        eval(
            "function strict() { 'use strict'; eval('var s = 1'); return typeof s; }
             function masque() { var s = 0; function g() { 'use strict'; eval('var s = 1'); return s; } return g(); }
             [strict(), masque(), eval('var haut = 5; haut'), typeof haut].join()"
        ),
        "undefined,0,5,number"
    );
    assert!(eval("eval('new.target')").contains("SyntaxError"));
    // Le nom d'une expression de fonction est immuable, et masqué par ses paramètres.
    assert_eq!(
        eval(
            "[(function B() { B = 1; return typeof B; })(), (function f(f) { return f; })(3), (function g() { var g = 4; return g; })(),
              (function S() { 'use strict'; try { S = 1; } catch (e) { return e.name; } })()].join()"
        ),
        "function,3,4,TypeError"
    );
    // `let`, `const` et `class` de premier niveau ne sont pas des propriétés
    // de l'objet global, mais restent visibles des scripts suivants.
    assert_eq!(
        eval(
            "let a = 1; const b = 2; class K {} var v = 3; var r = [];
             try { tot; } catch (e) { r.push(e.name); } let tot = 1;
             try { b = 5; } catch (e) { r.push(e.name); }
             try { (0, eval)('let a = 9'); r.push('local'); } catch (e) { r.push(e.name); }
             [typeof globalThis.a, typeof globalThis.K, typeof globalThis.v, a + b, typeof K, r.join('|')].join()"
        ),
        "undefined,undefined,number,3,function,ReferenceError|TypeError|local"
    );
    let mut vm = Vm::new();
    vm.eval("let partage = 1; var declare = 2;")
        .expect("premier script");
    assert_eq!(
        vm.eval("partage + declare").expect("second script"),
        Value::Number(3.0)
    );
    for source in ["let partage = 2;", "var partage;", "let declare;"] {
        assert!(vm.eval(source).is_err(), "{source}");
    }
}

#[test]
fn property_descriptors() {
    // Un descripteur partiel ne touche que les attributs qu'il nomme.
    assert_eq!(
        eval(
            "var o = { x: 1 }; Object.defineProperty(o, 'x', { enumerable: false });
             var d = Object.getOwnPropertyDescriptor(o, 'x');
             Object.defineProperty(o, 'y', { value: 2 }); o.y = 3;
             var e = Object.getOwnPropertyDescriptor(o, 'y');
             [d.value, d.writable, d.enumerable, d.configurable, o.y, e.writable, e.enumerable, e.configurable, Object.keys(o).length].join()"
        ),
        "1,true,false,true,2,false,false,false,0"
    );
    // Une propriété non configurable refuse d'être redéfinie autrement.
    assert!(
        eval("var o = {}; Object.defineProperty(o, 'x', { value: 1 }); Object.defineProperty(o, 'x', { value: 2 })")
            .contains("TypeError")
    );
    assert_eq!(
        eval(
            "var o = {}; Object.defineProperty(o, 'x', { value: 1 }); [Reflect.defineProperty(o, 'x', { value: 1 }), Reflect.defineProperty(o, 'x', { get() {} }), Reflect.set(o, 'x', 5), delete o.x].join()"
        ),
        "true,false,false,false"
    );
    assert!(eval("Object.defineProperty({}, 'x', { get() {}, value: 1 })").contains("TypeError"));
    // Tableaux : accesseur sur un index, longueur, gel.
    assert_eq!(
        eval(
            "var a = [1, 2, 3]; Object.defineProperty(a, 1, { get() { return 9 } }); a[1] = 5; a.length = 2;
             var b = Object.freeze([1, 2]); b[0] = 5; b[5] = 1;
             var c = [1, 2, 3]; Object.defineProperty(c, 1, { configurable: false }); c.length = 0;
             [a.join(), a.length, Object.keys(a).join('|'), b.join(), b.length, Object.isFrozen(b), c.length, Object.getOwnPropertyDescriptor(b, 'length').writable].join()"
        ),
        "1,9,2,0|1,1,2,2,true,2,false"
    );
    assert!(eval("[].length = -1").contains("RangeError"));
    // Intégrité, extensibilité, Object.is.
    assert_eq!(
        eval(
            "var s = Object.seal({ a: 1 }); s.a = 2; s.b = 3; delete s.a;
             var p = Object.preventExtensions({}); p.x = 1;
             [s.a, s.b, Object.isSealed(s), Object.isFrozen(s), Object.isExtensible(p), p.x, Object.is(NaN, NaN), Object.is(0, -0),
              Object.keys(Object.getOwnPropertyDescriptors({ a: 1, get b() { return 1 } })).join('|')].join()"
        ),
        "2,,true,false,false,,true,false,a|b"
    );
    // `name` et `length` d'une fonction : figés mais supprimables.
    assert_eq!(
        eval(
            "function f(a, b) {} f.name = 'x'; var avant = [f.name, f.length, Reflect.ownKeys(f).join('|')].join();
             delete f.name; delete f.length; [avant, f.name, f.length, f.hasOwnProperty('name'), Reflect.ownKeys(f).join('|')].join()"
        ),
        "f,2,length|name|prototype,,0,false,prototype"
    );
    // Une propriété propre non énumérable masque celle du prototype dans for…in.
    assert_eq!(
        eval(
            "var proto = { a: 1, b: 2 }; var o = Object.create(proto, { a: { value: 3, enumerable: false } }); o.c = 4;
             var seen = []; for (var k in o) seen.push(k); seen.join()"
        ),
        "c,b"
    );
    assert_eq!(
        eval(
            "class A { static [Symbol.hasInstance](v) { return v === 1 } } [1 instanceof A, 2 instanceof A].join()"
        ),
        "true,false"
    );
    assert_eq!(
        eval(
            "var o = {}; o.__defineGetter__('x', function () { return 7 }); [o.x, typeof o.__lookupGetter__('x'), o.__lookupSetter__('x')].join()"
        ),
        "7,function,"
    );
}

#[test]
fn proxies() {
    assert_eq!(
        eval(
            "var journal = [];
             var p = new Proxy({ a: 1 }, {
                 get(t, k, r) { journal.push('get ' + String(k)); return k === 'b' ? 42 : Reflect.get(t, k, r); },
                 set(t, k, v, r) { journal.push('set ' + k); return Reflect.set(t, k, v * 2, r); },
                 has(t, k) { return k === 'z' || k in t; },
                 deleteProperty(t, k) { journal.push('delete ' + k); return delete t[k]; },
                 ownKeys(t) { return [...Reflect.ownKeys(t), 'q']; },
                 getOwnPropertyDescriptor(t, k) { return k === 'q' ? { value: 1, enumerable: true, configurable: true } : Reflect.getOwnPropertyDescriptor(t, k); },
                 defineProperty(t, k, d) { journal.push('define ' + k); return Reflect.defineProperty(t, k, d); },
             });
             p.c = 5; delete p.a; Object.defineProperty(p, 'd', { value: 1, configurable: true });
             [p.b, p.c, 'z' in p, 'a' in p, Object.keys(p).join('|'), typeof p, journal.join('|')].join()"
        ),
        "42,10,true,false,c|q,object,set c|define c|delete a|define d|get b|get c"
    );
    // Sans trappe, tout va à la cible ; un proxy de tableau reste un tableau.
    assert_eq!(
        eval(
            "var t = [1, 2]; var p = new Proxy(t, {}); p.push(3);
             [t.length, Array.isArray(p), Object.prototype.toString.call(p), JSON.stringify(Object.getOwnPropertyNames(p)), p instanceof Array].join()"
        ),
        "3,true,[object Array],[\"0\",\"1\",\"2\",\"length\"],true"
    );
    // Appel et construction.
    assert_eq!(
        eval(
            "var f = new Proxy(function (a) { return a * 2; }, {
                 apply(t, self, args) { return t(...args) + 1; },
                 construct(t, args, nt) { return { v: args[0], nt: nt === f }; },
             });
             var g = new Proxy(class { constructor(x) { this.x = x; } }, {});
             [f(2), new f(7).v, new f(7).nt, typeof f, new g(3).x, typeof new Proxy({}, {})].join()"
        ),
        "5,7,true,function,3,object"
    );
    // Prototype, extensibilité, for…in et affectation à travers un prototype.
    assert_eq!(
        eval(
            "var proto = { h: 1 };
             var p = new Proxy({}, { getPrototypeOf() { return proto; }, isExtensible(t) { return Reflect.isExtensible(t); } });
             var enfant = Object.create(new Proxy({}, { set(t, k, v, r) { return Reflect.defineProperty(r, 'vu', { value: k, enumerable: true, configurable: true }); }, ownKeys() { return ['m']; },
                 getOwnPropertyDescriptor() { return { value: 1, enumerable: true, configurable: true }; } }));
             enfant.x = 1; var cles = []; for (var k in enfant) cles.push(k);
             [Object.getPrototypeOf(p) === proto, p instanceof Object, Object.isExtensible(p), enfant.vu, 'x' in enfant, cles.join('|')].join()"
        ),
        "true,true,true,x,false,vu|m"
    );
    // Invariants : une trappe ne peut pas mentir sur une propriété figée.
    for source in [
        "var t = {}; Object.defineProperty(t, 'x', { value: 1 }); new Proxy(t, { get() { return 2; } }).x",
        "var t = {}; Object.defineProperty(t, 'x', { value: 1 }); 'x' in new Proxy(t, { has() { return false; } })",
        "var t = Object.preventExtensions({ a: 1 }); Object.keys(new Proxy(t, { ownKeys() { return []; } }))",
        "var t = {}; Object.defineProperty(t, 'x', { value: 1 }); delete new Proxy(t, { deleteProperty() { return true; } }).x",
        "Object.getPrototypeOf(new Proxy({}, { getPrototypeOf() { return 1; } }))",
        "new Proxy({}, { get: 1 }).x",
        "Proxy({}, {})",
        "new Proxy(1, {})",
        "new (new Proxy(() => {}, {}))()",
    ] {
        assert!(eval(source).contains("TypeError"), "{source}");
    }
    // Révocation.
    assert_eq!(
        eval(
            "var r = Proxy.revocable({ a: 1 }, {}); var avant = r.proxy.a; r.revoke(); r.revoke();
             var apres; try { r.proxy.a; } catch (e) { apres = e.name; } [avant, apres, typeof r.proxy].join()"
        ),
        "1,TypeError,object"
    );
}

#[test]
fn strict_mode_at_runtime() {
    // Hors mode strict, une écriture refusée est silencieuse.
    assert_eq!(
        eval(
            "var o = Object.freeze({ a: 1 }); o.a = 2; o.b = 3; var g = { get x() { return 1; } }; g.x = 2;
             non_declaree = 5; [o.a, o.b, g.x, delete o.a, non_declaree, (function () { return this === globalThis; })(),
              (function () { return typeof this; }).call(1)].join()"
        ),
        "1,,1,false,5,true,object"
    );
    // En mode strict, chacune lève une erreur et `this` n'est pas converti.
    for (source, expected) in [
        ("'use strict'; Object.freeze({ a: 1 }).a = 2", "TypeError"),
        (
            "'use strict'; Object.preventExtensions({}).b = 1",
            "TypeError",
        ),
        (
            "'use strict'; ({ get x() { return 1; } }).x = 2",
            "TypeError",
        ),
        (
            "'use strict'; delete Object.freeze({ a: 1 }).a",
            "TypeError",
        ),
        (
            "'use strict'; var a = Object.freeze([1]); a[0] = 2",
            "TypeError",
        ),
        ("'use strict'; 'abc'.length = 1", "TypeError"),
        ("'use strict'; non_declaree = 5", "ReferenceError"),
        (
            "function f() { 'use strict'; undefined_ici = 1; } f()",
            "ReferenceError",
        ),
        (
            "class C { m() { Object.freeze(this).x = 1; } } new C().m()",
            "TypeError",
        ),
    ] {
        assert!(
            eval(source).contains(expected),
            "{source} → {}",
            eval(source)
        );
    }
    assert_eq!(
        eval(
            "'use strict'; [(function () { return this; })() === undefined, (function () { return typeof this; }).call(1),
              (() => this === globalThis)(), typeof (function () { return this; }).call('a')].join()"
        ),
        "true,number,true,string"
    );
    // Le mode est celui de la fonction, pas de l'appelant.
    assert_eq!(
        eval(
            "function laxiste() { return this === globalThis; } (function () { 'use strict'; return laxiste(); })()"
        ),
        "true"
    );
}

#[test]
fn garbage_collection_reclaims_memory() {
    let mut vm = Vm::new();
    let before = vm.live_objects();
    vm.eval("let keep = []; for (let i = 0; i < 20000; i++) { const tmp = {i, a: [i]}; if (i % 5000 === 0) keep.push(tmp); }")
        .expect("script valide");
    assert!(
        vm.collections() > 0,
        "le ramasse-miettes doit avoir tourné pendant la boucle"
    );
    vm.collect_garbage();
    let after = vm.live_objects();
    assert!(
        after < before + 200,
        "les objets temporaires sont libérés : {before} → {after}"
    );
    // Ce qui est encore atteignable a survécu et reste utilisable.
    let kept = vm
        .eval("keep.map(o => o.a[0]).join()")
        .expect("script valide");
    assert_eq!(vm.display(&kept), "0,5000,10000,15000");
    // Les fermetures gardent leurs variables capturées en vie.
    vm.eval("function counter() { let n = {v: 0}; return () => ++n.v; } var c = counter();")
        .expect("script valide");
    vm.collect_garbage();
    let value = vm.eval("c(); c()").expect("script valide");
    assert_eq!(value, Value::Number(2.0));
}

/// The fast loop answers what the general one would: each of these cases is
/// one that it must leave to it, or one that a shortcut could get wrong.
#[test]
fn literals_and_descriptors_keep_the_rules_of_the_language() {
    let cases = [
        // Properties keep their order past the change from a list to a table.
        (
            "const o = {}; for (let i = 0; i < 12; i++) o['k' + i] = i; delete o.k3; o.k3 = 'z'; \
             o.k0 = 'a'; Object.keys(o).join() + Object.values(o).join('')",
            "k0,k1,k2,k4,k5,k6,k7,k8,k9,k10,k11,k3a124567891011z",
        ),
        (
            "const o = { b: 1, a: 2, 2: 3, 1: 4, b: 5 }; JSON.stringify(o)",
            r#"{"1":4,"2":3,"b":5,"a":2}"#,
        ),
        (
            "const p = { x: 1 }; const o = { __proto__: p, get y() { return 2; } }; \
             [o.x, o.y, Object.keys(o)].join()",
            "1,2,y",
        ),
        // Text built by pieces is stored whole.
        (
            "let t = ''; for (const c of 'abc') t += c; const o = { t, l: [t, t + 'd'] }; t += 'e'; \
             JSON.stringify(o)",
            r#"{"t":"abc","l":["abc","abcd"]}"#,
        ),
        // Objects made without leaving the fast loop are collected, and those
        // in use are not.
        (
            "let kept = []; for (let i = 0; i < 200000; i++) { const o = { i, l: [i] }; \
             if (i % 50000 === 0) kept.push(o); } kept.map(o => o.i + o.l[0]).join()",
            "0,100000,200000,300000",
        ),
        // Descriptors: inherited fields, getters, explicit `undefined`.
        (
            "const d = Object.create({ value: 4, enumerable: 1 }); \
             JSON.stringify(Object.getOwnPropertyDescriptor(Object.defineProperty({}, 'x', d), 'x'))",
            r#"{"value":4,"writable":false,"enumerable":true,"configurable":false}"#,
        ),
        (
            "const seen = []; const d = {}; for (const k of ['set', 'get', 'configurable', 'enumerable']) \
             Object.defineProperty(d, k, { get() { seen.push(k); } }); \
             Object.defineProperty({}, 'x', d); seen.join()",
            "enumerable,configurable,get,set",
        ),
        (
            "const o = Object.defineProperty({}, 'x', { value: undefined }); \
             String('x' in o) + Object.getOwnPropertyDescriptor(o, 'x').writable",
            "truefalse",
        ),
        (
            "let r; try { Object.defineProperty({}, 'x', { get: undefined, value: 1 }); } \
             catch (e) { r = e instanceof TypeError; } r",
            "true",
        ),
        (
            "const seen = []; const d = new Proxy({ value: 1 }, { has(t, k) { seen.push(k); return k in t; } }); \
             Object.defineProperty({}, 'x', d); seen.length",
            "6",
        ),
        (
            "Object.prototype.writable = true; const o = Object.defineProperty({}, 'x', { value: 1 }); \
             delete Object.prototype.writable; o.x = 2; o.x",
            "2",
        ),
        // More collections in use at once than the first bound of their logs.
        (
            "const all = []; for (let i = 0; i < 3000; i++) all.push(new Set([i])); let s = 0; \
             for (let r = 0; r < 2; r++) for (const one of all) for (const v of one) s += v; s",
            "8997000",
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(eval(source), expected, "{source}");
    }
}

#[test]
fn fast_reads_and_calls_keep_the_rules_of_the_language() {
    let cases = [
        // Getters: receiver, inheritance, primitives, exceptions, depth.
        (
            "class A { get me() { return this.n; } } class B extends A { n = 7 } new B().me",
            "7",
        ),
        (
            "const o = { get x() { throw 5; } }; let r; try { o.x; } catch (e) { r = e; } r",
            "5",
        ),
        (
            "const o = { get x() { return this.x; } }; let r; \
             try { o.x; } catch (e) { r = e instanceof RangeError; } r",
            "true",
        ),
        (
            "function f() { let s = 0; for (let i = 0; i < 3; i++) s += this.v; return s; } \
             f.call({ k: 2, get v() { return this.k; } })",
            "6",
        ),
        (
            "Object.defineProperty(String.prototype, 'me', \
               { get() { 'use strict'; return typeof this; } }); 'a'.me",
            "string",
        ),
        ("const o = { set x(v) {} }; String(o.x)", "undefined"),
        // Names that an exotic object computes.
        ("[1, 2, 3].length + 'abc'.length + Math.max.length", "8"),
        ("function f(a, b) {} delete f.length; f.length", "0"),
        ("'ab'[1] + String('ab'['7']) + 'ab'.at(-1)", "bundefinedb"),
        ("Array.prototype[1] = 'p'; const a = [0]; a['1']", "p"),
        // Global variables.
        (
            "let r; try { later; } catch (e) { r = e.name; } let later = 1; r",
            "ReferenceError",
        ),
        (
            "Object.defineProperty(globalThis, 'g', { get() { return 9; }, configurable: true }); g",
            "9",
        ),
        ("globalThis.h = 1; let h = 2; h + globalThis.h", "3"),
        // `push`: what can refuse or see the new elements.
        (
            "let r; try { Object.freeze([1]).push(2); } catch (e) { r = e.name; } r",
            "TypeError",
        ),
        (
            "let seen; Object.defineProperty(Array.prototype, '1', \
               { set(v) { seen = v; }, configurable: true }); const a = [0]; a.push('x'); \
             seen + a.length",
            "x2",
        ),
        ("const a = []; a.push(1, 2, 3); a.push(); a.length", "3"),
        // `apply`: the elements, not the iterator of the array.
        (
            "const a = [1, 2]; a[Symbol.iterator] = () => { throw 1; }; Math.max.apply(null, a)",
            "2",
        ),
        (
            "(function () { return arguments.length; }).apply(null, [1, , 3])",
            "3",
        ),
        // Handlers of a `try` left by a jump or by `return`.
        (
            "let n = 0; for (const i of [1, 2, 3]) { try { if (i < 3) continue; throw i; } \
             catch (e) { n += e; } } n",
            "3",
        ),
        (
            "function f() { try { return 1; } finally { n++; } } var n = 0; f(); \
             let r; try { throw 4; } catch (e) { r = e + n; } r",
            "5",
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(eval(source), expected, "{source}");
    }
}

/// A script called by a native function frees what it made, and nothing that
/// the functions waiting for it still hold.
#[test]
fn garbage_collection_runs_under_native_functions() {
    fn live(vm: &mut Vm, _: &Value, _: &[Value]) -> crate::vm::JsResult {
        Ok(Value::Number(f64::from(
            u32::try_from(vm.live_objects()).unwrap_or(u32::MAX),
        )))
    }
    let mut vm = Vm::new();
    let live = vm.new_function("live", 0, live);
    let global = vm.global();
    vm.define_hidden(global, "live", Value::Object(live));
    let run = |vm: &mut Vm, source: &str| {
        let value = vm.eval(source).expect("valid script");
        vm.display(&value)
    };
    // In one long callback, closures and their variables included.
    let most = run(
        &mut vm,
        "var most = 0;
         [0].forEach(() => {
             for (let i = 0; i < 100000; i++) {
                 const o = { i, a: [i] }; const f = () => o; f();
                 if (i % 1000 === 0) most = Math.max(most, live());
             }
         });
         most < 40000",
    );
    assert_eq!(most, "true", "{}", run(&mut vm, "most"));
    // What is made under a function belongs to the function around it.
    let source = "
        const burn = n => { for (let i = 0; i < n; i++) ({ i, a: [i] }); };
        // Results of earlier calls, held by `map`, `from` and `reduce`.
        const a = [1, 2, 3].map(i => { const o = { v: [i] }; burn(20000); return o; });
        const b = Array.from({ length: 3 }, (_, i) => { burn(20000); return { v: [i] }; });
        const c = [1, 2, 3].reduce((all, i) => { burn(20000); return { all, v: [i] }; }, null);
        // Objects that only a waiting function knows, changed meanwhile.
        const d = [{ v: 1 }, { v: 2 }].sort((x, y) => { x.w = { s: 'x' }; burn(20000); return y.v - x.v; });
        let hidden = [{ v: 1 }, { v: 2 }];
        const e = []; hidden.forEach((o, i, all) => {
            all.length = 0; hidden = null; o.deep = { i }; burn(20000); e.push(o.deep.i);
        });
        // A cell of an older closure filled with a new object.
        let cell = null; const read = () => cell;
        [0].forEach(() => { cell = { v: [7] }; burn(20000); });
        // Generators and accessors run under native functions too.
        const g = [...(function* () { for (let i = 0; i < 3; i++) { const o = { i }; burn(20000); yield o; } })()];
        const h = JSON.stringify({ get x() { const o = { y: [1] }; burn(20000); return o; }, toJSON() { burn(20000); return { z: this.x }; } });
        const s = 'aXbX'.replace(/X/g, () => { const o = { t: '-' }; burn(20000); return o.t; });
        [a.map(o => o.v[0]), b.map(o => o.v[0]), c.v[0] + c.all.v[0] + c.all.all.v[0],
         d.map(o => o.v + (o.w ? o.w.s : '')), e, read().v[0], g.map(o => o.i), h, s].join('|')";
    assert_eq!(
        run(&mut vm, source),
        "1,2,3|0,1,2|6|2,1x|0|7|0,1,2|{\"z\":{\"y\":[1]}}|a-b-"
    );
    vm.collect_garbage();
    assert_eq!(run(&mut vm, "read().v[0] + a[0].v[0]"), "8");
}

#[test]
fn a_call_through_call_gives_receiver_and_arguments() {
    let mut vm = Vm::new();
    for (source, expected) in [
        (
            "function f(a, b) { 'use strict'; return [this, a, b, arguments.length].join(); } [f.call(), f.call(1), f.call(1, 2), f.call(1, 2, 3, 4)].join('|')",
            ",,,0|1,,,0|1,2,,1|1,2,3,3",
        ),
        (
            "const g = (a, b) => a + '-' + b; [g.call(0, 1), g.call(0, 1, 2)].join('|')",
            "1-undefined|1-2",
        ),
        (
            "const has = Object.prototype.hasOwnProperty; [has.call({ a: 1 }, 'a'), has.call([], 'a'), Math.max.call(null, 1, 5, 3)].join()",
            "true,false,5",
        ),
        (
            "const call = Function.prototype.call; [call.call(String, null, 7), call.call(call, String, null, 8), typeof call.call(function () { return this; }, 'x')].join()",
            "7,8,object",
        ),
        (
            "try { Function.prototype.call.call({}, 1); } catch (e) { e.name }",
            "TypeError",
        ),
        (
            "Function.prototype.call = function () { return 'mine'; }; (() => 1).call(2)",
            "mine",
        ),
    ] {
        let value = vm.eval(&format!("{{ {source} }}")).expect("valid script");
        assert_eq!(vm.display(&value), expected, "{source}");
    }
}

/// Functions that only pass a call on do not hold the collector back, even
/// one inside the other and when what is to be freed is older than the
/// innermost one.
#[test]
fn garbage_collection_runs_under_forwarded_calls() {
    fn live(vm: &mut Vm, _: &Value, _: &[Value]) -> crate::vm::JsResult {
        Ok(Value::Number(f64::from(
            u32::try_from(vm.live_objects()).unwrap_or(u32::MAX),
        )))
    }
    let mut vm = Vm::new();
    let live = vm.new_function("live", 0, live);
    let global = vm.global();
    vm.define_hidden(global, "live", Value::Object(live));
    let run = |vm: &mut Vm, source: &str| {
        let value = vm.eval(source).expect("valid script");
        vm.display(&value)
    };
    // Each level makes too little garbage for a collection of its own.
    for (pass, inside) in [
        ("f.call(null)", 0),
        ("f.apply(null, [])", 0),
        ("f.apply(null, arguments)", 0),
        ("f.bind(null)()", 0),
        ("f.call.call(f, null)", 0),
        ("new Promise(f)", 0),
        ("new Promise(f)", 1),
    ] {
        let source = format!(
            "var most = 0, depth = 0;
             function f() {{
                 for (let i = 0; i < 3000; i++) ({{ i, a: [i] }});
                 most = Math.max(most, live());
                 if (++depth < 40) {pass};
             }}
             if ({inside}) [0].map(f); else f();
             depth + ' ' + (most < 40000)"
        );
        vm.collect_garbage();
        let result = run(&mut vm, &source);
        assert_eq!(result, "40 true", "{pass} {}", run(&mut vm, "most"));
    }
    // Each turn of a loop makes too little garbage for a collection of its
    // own, but the next ones free it.
    for (source, kept) in [
        ("list.forEach(turn)", 0),
        ("list.reduce((all, i) => turn(i), null).v[0]", 39),
        ("list.some(i => void turn(i))", 0),
        ("list.forEach(turn.bind(null))", 0),
        ("list.map(turn).filter((o, i) => o.v[0] === i).length", 40),
        ("[...[{}].map(() => list.map(turn))[0]].filter(o => o.v).length", 40),
        ("new Map(list.map(i => [i, i])).forEach(i => turn(i))", 0),
        ("new Set(list).forEach(i => turn(i))", 0),
        // Elements that exist nowhere but in the loop.
        (
            "const from = { length: 40, seen: 0 };
             for (const i of list) Object.defineProperty(from, i, { get: () => ({ v: [i] }) });
             Array.prototype.filter.call(from, function (o) { 'use strict'; o = null; return turn(0); })
                 .filter((o, i) => o.v[0] === i).length",
            40,
        ),
    ] {
        let source = format!(
            "{{ most = 0;
             const list = Array.from({{ length: 40 }}, (_, i) => i);
             const turn = n => {{
                 const o = {{ v: [n] }};
                 for (let i = 0; i < 3000; i++) ({{ i, a: [i] }});
                 most = Math.max(most, live());
                 return o;
             }};
             globalThis.result = (() => {{ {} }})() || 0; }}
             result + ' ' + (most < 40000)",
            match source.rsplit_once(";\n") {
                Some((first, last)) => format!("{first}; return {last}"),
                None => format!("return {source}"),
            }
        );
        let wanted = format!("{kept} true");
        vm.collect_garbage();
        let result = run(&mut vm, &source);
        assert_eq!(result, wanted, "{source} {}", run(&mut vm, "most"));
    }
    // What the waiting calls give, keep or throw is untouched.
    let source = "
        const burn = n => { for (let i = 0; i < n; i++) ({ i, a: [i] }); };
        function g(a) { const o = { v: [a.w] }; burn(20000); return [this.t, o.v[0], arguments.length]; }
        const r = [g.call({ t: 1 }, { w: 2 }), g.apply({ t: 3 }, [{ w: 4 }, 0]), g.bind({ t: 5 }, { w: 6 })(7, 8)];
        const p = new Promise(ok => { burn(20000); ok({ v: [9] }); });
        const q = new Promise(() => { burn(20000); throw { v: [10] }; });
        const k = new Promise((ok, no) => { new Promise(() => burn(20000)); no({ v: [11] }); });
        let out = [];
        p.then(x => out.push(x.v[0])); q.catch(x => out.push(x.v[0])); k.catch(x => out.push(x.v[0]));
        const errors = [() => g.call.call(1), () => new Promise(1), () => (class {}).call({}),
            () => { const a = [Function.prototype.apply]; a[1] = a; a[0].apply(a[0], a); },
            () => { (function h() { h.call(); })(); }, () => { (function h() { new Promise(h); return h; })().x.y; }]
            .map(f => { try { f(); return 'none'; } catch (e) { return e.name; } });
        r.join('|') + ' ' + errors";
    assert_eq!(
        run(&mut vm, source),
        "1,2,1|3,4,2|5,6,3 TypeError,TypeError,TypeError,RangeError,RangeError,TypeError"
    );
    vm.run_microtasks();
    assert_eq!(run(&mut vm, "out.sort((a, b) => a - b).join()"), "9,10,11");
}

#[test]
fn runaway_scripts_are_interrupted() {
    let mut vm = Vm::new();
    vm.set_budget(Some(100_000));
    let result = vm.eval("try { while (true) {} } catch (e) { 'rattrapé' }");
    assert!(
        matches!(result, Err(EvalError::Thrown { .. })),
        "l'interruption ne se rattrape pas"
    );
    assert!(vm.was_interrupted());
    vm.set_budget(None);
    assert_eq!(
        vm.eval("1 + 1"),
        Ok(Value::Number(2.0)),
        "la machine reste utilisable"
    );
}

#[test]
fn nested_parentheses_that_are_not_parameters_are_read_once() {
    // Each level reads as parameters up to the member access, then again as
    // an expression: 2^60 readings when nothing is remembered.
    let nest = |open: &str, close: &str| {
        let depth = 60;
        format!(
            "var a = 0, o = {{ p: 1 }}; var async = (x, y) => y; {}7{}",
            open.repeat(depth),
            close.repeat(depth)
        )
    };
    assert_eq!(eval(&nest("(a = ", ", o.p)")), "1");
    assert_eq!(eval(&nest("async(a = ", ", o.p)")), "1");
    assert_eq!(eval(&nest("(a = () => { ", " }, o.p)")), "1");
    // A failure in one context says nothing of another: `await` is a name
    // in the parameters of the first attempt and an operator afterwards.
    assert_eq!(
        eval("var await = 2, o = { p: 1 }; (a = (b = await) => b, o.p), a()"),
        "2"
    );
    assert_eq!(
        eval("var r = ''; (async () => { r += (x = (y = (() => 3)()) => y, x()) })(); r"),
        "3"
    );
}

#[test]
fn a_spent_budget_is_extended_for_a_while() {
    use std::time::Duration;
    let long = "var n = 0; for (var i = 0; i < 100000; i++) n++; n";
    let run = |vm: &mut Vm, source: &str, extension: u64, time: Duration| {
        vm.set_budget(Some(1_000));
        vm.allow_extension(extension, time);
        let result = vm.eval(source);
        (result.ok(), vm.was_interrupted())
    };
    let mut vm = Vm::new();
    let minute = Duration::from_secs(60);
    let done = (Some(Value::Number(100_000.0)), false);
    assert_eq!(run(&mut vm, long, 10_000_000, minute), done);
    // Too few instructions, or no time left.
    assert_eq!(run(&mut vm, long, 10_000, minute), (None, true));
    assert_eq!(run(&mut vm, long, 10_000_000, Duration::ZERO), (None, true));
    // Native loops draw on it too, and nothing revives a stopped script.
    let native = "[].indexOf.call({ length: 200000 }, 1)";
    let absent = (Some(Value::Number(-1.0)), false);
    assert_eq!(run(&mut vm, native, 10_000_000, minute), absent);
    assert_eq!(run(&mut vm, native, 10_000, minute), (None, true));
    assert!(vm.eval("for (;;) {}").is_err());
    // A new budget does not inherit the extension.
    vm.set_budget(Some(1_000));
    assert!(vm.eval(long).is_err());
}

#[test]
fn native_calls_nest_deeper_than_the_fixed_bound_on_a_script_thread() {
    // 1 000 levels of script → native → script: fine on the large stack.
    let source = "function g(n) { return n === 0 ? 0 : [n].map(() => g(n - 1))[0] + 1; } g(1000)";
    let deep = with_large_stack(|| Vm::new().eval(source));
    assert_eq!(deep, Ok(Value::Number(1000.0)));
    // On a thread of unknown stack size the fixed bound still stands.
    let shallow = std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || {
            let mut vm = Vm::new();
            let caught = format!("try {{ {source} }} catch (e) {{ e.name }}");
            vm.eval(&caught).map(|v| vm.display(&v))
        })
        .expect("thread")
        .join()
        .expect("no panic");
    assert_eq!(shallow.as_deref(), Ok("RangeError"));
}

#[test]
fn a_chain_of_bound_functions_has_an_end() {
    let outcome = with_large_stack(|| {
        let mut vm = Vm::new();
        // A few hundred levels are fine and still call through.
        let deep = vm.eval(
            "var f = function (a) { return a + 1; }; \
             for (var i = 0; i < 500; i++) f = f.bind(null); f(1)",
        );
        // An endless chain is refused instead of exhausting memory.
        let endless = vm.eval(
            "var g = function () {}; var n = 0; \
             try { for (; n < 100000; n++) g = g.bind(null); 'none' } \
             catch (e) { e.name + ' ' + (n < 5000) }",
        );
        (deep, endless.map(|v| vm.display(&v)))
    });
    assert_eq!(outcome.0, Ok(Value::Number(2.0)));
    assert_eq!(outcome.1.as_deref(), Ok("RangeError true"));
}

#[test]
fn deep_recursion_is_a_catchable_error() {
    let outcome = with_large_stack(|| {
        let mut vm = Vm::new();
        let a = vm.eval(
            "function f(n) { return f(n + 1); } try { f(0) } catch (e) { e instanceof RangeError }",
        );
        let b = vm.eval("const big = [1]; function g(n) { return big.map(() => g(n + 1)); } try { g(0) } catch (e) { e.name }");
        let c = vm.eval("1 + 1");
        (a, b.map(|v| vm.display(&v)), c)
    });
    assert_eq!(outcome.0, Ok(Value::Bool(true)));
    assert_eq!(outcome.1.as_deref(), Ok("RangeError"));
    assert_eq!(outcome.2, Ok(Value::Number(2.0)));
}

#[test]
fn console_and_unsupported_features() {
    let mut vm = Vm::new();
    vm.eval("console.log('a', 1, {b: [2]}); console.error(new Error('x'))")
        .expect("script valide");
    let messages = vm.take_console();
    assert_eq!(messages.len(), 2);
    assert_eq!(
        (messages[0].level, messages[0].text.as_str()),
        ("log", "a 1 { b: [2] }")
    );
    assert_eq!(
        (messages[1].level, messages[1].text.as_str()),
        ("error", "Error: x")
    );
    assert!(vm.take_console().is_empty());

    assert!(matches!(vm.eval("`\\u{`"), Err(EvalError::Syntax(_))));
    // Gabarits étiquetés : morceaux interprétés et bruts, objet figé et
    // unique par gabarit, échappement invalide permis.
    assert_eq!(
        eval(
            "function tag(s, ...v) { return s.join('|') + '/' + s.raw.join('|') + '/' + v.join(); }
             function site() { return (s => s)`x`; }
             var o = { m(s) { return this === o; } };
             [tag`a${1}b\\n${2}`, site() === site(), Object.isFrozen(site()), Object.isFrozen(site().raw), o.m`x`,
              (s => s[0] === undefined && s.raw[0] === '\\\\u{')`\\u{`, String.raw`a\\n${1}b`, String.raw({ raw: ['x', 'y'] }, 0, 1)].join()"
        ),
        "a|b\n|/a|b\\n|/1,2,true,true,true,true,true,a\\n1b,x0y"
    );
    // `with` : l'objet fournit les variables, sauf celles que masque
    // `Symbol.unscopables` ; une fonction trouvée sur lui le reçoit pour `this`.
    assert_eq!(
        eval(
            "var o = { a: 1, f() { return this === o; }, [Symbol.unscopables]: { cache: true }, cache: 0 };
             var a = 5, b = 2, cache = 'dehors', r = [];
             with (o) { r.push(a, b, f(), cache, typeof a, typeof inconnu); a = 7; b = 9; var g = function () { return a + b; }; }
             r.push(o.a, a, b, g()); r.join()"
        ),
        "1,2,true,dehors,number,undefined,7,5,9,16"
    );
    assert!(eval("with (null) {}").contains("TypeError"));
    assert!(eval("'use strict'; with ({}) {}").contains("SyntaxError"));
    assert!(eval("/(/.test('aa')").contains("SyntaxError"));
    assert_eq!(eval("new Function('a', 'b', 'return a + b')(2, 3)"), "5");
    assert!(eval("return 1").contains("SyntaxError"));
}

#[test]
fn never_panics_on_arbitrary_programs() {
    // Programmes valides ou non, tous sémantiquement douteux.
    let programs = [
        "null.x.y",
        "(void 0)()",
        "new 1",
        "new (() => 1)",
        "({}) instanceof 1",
        "1 in 2",
        "x = x",
        "[...1]",
        "for (const a of 1) {}",
        "class A extends 1 {}",
        "class A extends null { constructor() { super() } } new A",
        "({}).x.y.z = 1",
        "Object.defineProperty(1, 'a', {})",
        "Object.setPrototypeOf(Object.prototype, {})",
        "const o = {}; Object.setPrototypeOf(o, o)",
        "'a'.repeat(1e10)",
        "'a'.padEnd(1e12)",
        "new Array(1e12)",
        "[].concat(...Array(10).fill([1]))",
        "JSON.parse('['.repeat(10000))",
        "let a = []; a.length = -1",
        "Function.prototype.call.call(1)",
        "[1, 2].sort(1)",
        "({}).toString.call(null)",
        "Math.max({valueOf() { throw 1 }})",
        "String(Object.create(null))",
        "`${{toString() { return {} }}}`",
        "var o = {get a() { return o.a }}; o.a",
        "throw undefined",
        "delete null.x",
        "super.x",
        "break",
        "a: a: 1",
        "let let = 1",
        "0++",
    ];
    with_large_stack(|| {
        for program in programs {
            let mut vm = Vm::new();
            vm.set_budget(Some(2_000_000));
            let _ = vm.eval(program);
        }
    });
}

#[test]
fn uint8_array_reads_and_writes_base64_and_hex() {
    assert_eq!(eval("Uint8Array.fromBase64('Zm9v').join()"), "102,111,111");
    assert_eq!(eval("new Uint8Array([102, 111]).toBase64()"), "Zm8=");
    assert_eq!(
        eval("new Uint8Array([255, 239]).toBase64({ alphabet: 'base64url', omitPadding: true })"),
        "_-8"
    );
    assert_eq!(eval("Uint8Array.fromHex('00ff10').toHex()"), "00ff10");
    assert_eq!(
        eval(
            "var a = new Uint8Array(4); var r = a.setFromBase64('Zm9vYmFy'); \
             [r.read, r.written, a.join()].join(' ')"
        ),
        "4 3 102,111,111,0"
    );
    assert!(eval("Uint8Array.fromBase64('Zm9v*')").contains("SyntaxError"));
}

#[test]
fn immutable_array_buffers_refuse_writes() {
    let setup = "var source = new Uint8Array([1, 2, 3]).buffer; \
                 var frozen = source.transferToImmutable(); var view = new Uint8Array(frozen); ";
    let run = |probe: &str| eval(&format!("{setup}{probe}"));
    assert_eq!(
        run("[frozen.immutable, source.detached, view.join()].join(' ')"),
        "true true 1,2,3"
    );
    assert_eq!(run("view[0] = 9; view[0]"), "1");
    assert!(run("(function () { 'use strict'; view[0] = 9; })()").contains("TypeError"));
    assert!(run("view.fill(0)").contains("TypeError"));
    assert!(run("new DataView(frozen).setUint8(0, 1)").contains("TypeError"));
    assert!(run("frozen.transfer()").contains("TypeError"));
    assert_eq!(
        run("Object.getOwnPropertyDescriptor(view, '0').writable"),
        "false"
    );
    assert_eq!(
        run("new Uint8Array(frozen.sliceToImmutable(1)).join()"),
        "2,3"
    );
    assert_eq!(
        run("new Uint8Array(frozen.slice(0, 2)).fill(7).join()"),
        "7,7"
    );
}

#[test]
fn default_prototype_comes_from_the_realm_of_new_target() {
    let mut vm = Vm::new();
    let other = vm.create_realm().and_then(|realm| vm.realm_global(realm));
    let global = Value::Object(vm.global());
    let other = other.map_or(Value::Undefined, Value::Object);
    assert!(vm.set(&global, "other", other).is_ok());
    let mut run = |source: &str| match vm.eval(source) {
        Ok(value) => vm.display(&value),
        Err(error) => format!("ERREUR {error}"),
    };
    // Sans `prototype` objet, le prototype par défaut est celui du royaume du
    // constructeur désigné par `new.target`.
    assert_eq!(
        run("var F = new other.Function(); F.prototype = null; \
             var proto = (C, args) => Object.getPrototypeOf(Reflect.construct(C, args, F)); \
             [proto(Map, []) === other.Map.prototype, \
              proto(Uint8Array, [0]) === other.Uint8Array.prototype, \
              proto(TypeError, []) === other.TypeError.prototype, \
              proto(function () {}, []) === other.Object.prototype].join()"),
        "true,true,true,true"
    );
    assert_eq!(
        run("function G() {} G.prototype = 1; \
             Object.getPrototypeOf(Reflect.construct(Date, [], G)) === Date.prototype"),
        "true"
    );
}

#[test]
fn atomics_wait_async_settles_between_tasks() {
    let mut vm = Vm::new();
    let run = |vm: &mut Vm, source: &str| match vm.eval(source) {
        Ok(value) => vm.display(&value),
        Err(error) => format!("ERREUR {error}"),
    };
    // Réponses immédiates : valeur différente, ou délai nul.
    assert_eq!(
        run(
            &mut vm,
            "var cells = new Int32Array(new SharedArrayBuffer(16)); var seen = []; \
             var a = Atomics.waitAsync(cells, 0, 1), b = Atomics.waitAsync(cells, 0, 0, 0); \
             [a.async, a.value, b.async, b.value].join()"
        ),
        "false,not-equal,false,timed-out"
    );
    // Réveil par `notify` : la promesse se règle à la fin de la tâche.
    assert_eq!(
        run(
            &mut vm,
            "var woken = Atomics.waitAsync(cells, 0, 0); \
             woken.value.then(outcome => seen.push(outcome)); \
             [woken.async, Atomics.notify(cells, 0), Atomics.notify(cells, 0)].join()"
        ),
        "true,1,0"
    );
    assert_eq!(run(&mut vm, "seen.join()"), "ok");
    assert_eq!(vm.pending_async_waits(), 0);
    // Délai : rien avant son terme, `timed-out` après. L'instant de départ est
    // pris avant que le délai ne commence à courir.
    let started = std::time::Instant::now();
    assert_eq!(
        run(
            &mut vm,
            "Atomics.waitAsync(cells, 1, 0, 20).value.then(outcome => seen.push(outcome)); \
             seen.join()"
        ),
        "ok"
    );
    assert_eq!(vm.pending_async_waits(), 1);
    while vm.pending_async_waits() > 0 && started.elapsed() < std::time::Duration::from_secs(5) {
        vm.park_for_async_waits(std::time::Duration::from_millis(50));
        vm.run_microtasks();
    }
    assert!(started.elapsed() >= std::time::Duration::from_millis(20));
    assert_eq!(
        run(&mut vm, "[seen.join(), Atomics.notify(cells, 1)].join(' ')"),
        "ok,timed-out 0"
    );
}

#[test]
fn regexp_escape_compile_indices_and_legacy_statics() {
    // `RegExp.escape` : le texte se lit littéralement, où qu'on l'insère.
    assert_eq!(eval(r#"RegExp.escape("a.b*c")"#), r"\x61\.b\*c");
    assert_eq!(
        eval(r#"RegExp.escape("1 + 1, ok-_")"#),
        r"\x31\x20\+\x201\x2c\x20ok\x2d_"
    );
    assert_eq!(
        eval(r#"new RegExp(RegExp.escape("(a|b)?")).test("x(a|b)?y")"#),
        "true"
    );
    assert!(eval("RegExp.escape(1)").contains("TypeError"));
    // Drapeau `d` : bornes de la correspondance et des groupes.
    assert_eq!(
        eval(
            r#"var m = /a(?<mid>b+)?(c)/d.exec("xxabbc");
               [m.indices[0], m.indices[1], m.indices.groups.mid, m.indices.length].join(" ")"#
        ),
        "2,6 3,5 3,5 3"
    );
    assert_eq!(eval(r#"/a(b)?/d.exec("a").indices[1]"#), "undefined");
    // `compile` recompile sur place et remet `lastIndex` à zéro.
    assert_eq!(
        eval(
            r#"var r = /a/g; r.lastIndex = 3; var same = r.compile("b+", "i") === r;
               [same, r.source, r.flags, r.lastIndex, r.test("ABB")].join()"#
        ),
        "true,b+,i,0,true"
    );
    assert!(eval("class R extends RegExp {} new R('a').compile('b')").contains("TypeError"));
    // Propriétés statiques héritées.
    assert_eq!(
        eval(
            r#"/(b)(c)?/.exec("abd");
               [RegExp.$1, RegExp.$2, RegExp.lastMatch, RegExp["$&"], RegExp.lastParen,
                RegExp.leftContext, RegExp.rightContext, RegExp.input, RegExp.$_].join("|")"#
        ),
        "b||b|b||a|d|abd|abd"
    );
    assert_eq!(
        eval(r#"RegExp.input = 12; RegExp.input + typeof RegExp.input"#),
        "12string"
    );
    assert!(eval("class R extends RegExp {} R.$1").contains("TypeError"));
    assert!(
        eval(r#"class R extends RegExp {} new R("a").exec("a"); RegExp.lastMatch"#)
            .contains("TypeError")
    );
    assert_eq!(
        eval(r#"class R extends RegExp {} new R("a").exec("a"); /b/.exec("b"); RegExp.lastMatch"#),
        "b"
    );
    // Le constructeur lit `source` et `flags` d'un objet qui se dit expression.
    assert_eq!(
        eval(
            r#"var like = { source: "a+", flags: "g", [Symbol.match]: true };
               var r = new RegExp(like); [r.source, r.flags, RegExp(/x/) === RegExp(/x/)].join()"#
        ),
        "a+,g,false"
    );
    assert_eq!(eval("var r = /x/; RegExp(r) === r"), "true");
}

#[test]
fn iterator_chunks_windows_zip_includes_join() {
    let show = |source: &str| eval(&format!("JSON.stringify({source})"));
    assert_eq!(
        show("[1, 2, 3, 4, 5].values().chunks(2).toArray()"),
        "[[1,2],[3,4],[5]]"
    );
    assert_eq!(
        show("[1, 2, 3, 4].values().windows(3).toArray()"),
        "[[1,2,3],[2,3,4]]"
    );
    assert_eq!(show("[1, 2].values().windows(3).toArray()"), "[]");
    assert_eq!(
        show("[1, 2].values().windows(3, 'allow-partial').toArray()"),
        "[[1,2]]"
    );
    assert!(eval("[].values().chunks(0)").contains("RangeError"));
    assert!(eval("[].values().chunks('2')").contains("TypeError"));
    assert!(eval("[].values().windows(2, 'partial')").contains("TypeError"));
    // `includes` : comparaison SameValueZero, éléments sautés, fermeture.
    assert_eq!(
        eval(
            "[[1, NaN].values().includes(NaN), [1, 2].values().includes(1, 1), \
              [0].values().includes(-0)].join()"
        ),
        "true,false,true"
    );
    assert_eq!(
        eval(
            "var closed = 0; var it = { __proto__: Iterator.prototype, i: 0, \
              next() { return { done: false, value: this.i++ }; }, \
              return() { closed++; return {}; } }; [it.includes(3), closed, it.i].join()"
        ),
        "true,1,4"
    );
    assert!(eval("[].values().includes(1, -1)").contains("RangeError"));
    assert_eq!(
        eval("['a', null, 'b', undefined].values().join('-')"),
        "a--b-"
    );
    assert_eq!(eval("[1, 2, 3].values().join()"), "1,2,3");
    // `zip` : les trois modes, le remplissage, et `zipKeyed`.
    assert_eq!(
        show("Iterator.zip([[1, 2, 3], 'ab'.split('')]).toArray()"),
        r#"[[1,"a"],[2,"b"]]"#
    );
    assert_eq!(
        show("Iterator.zip([[1, 2, 3], ['a']], { mode: 'longest', padding: [0, '?'] }).toArray()"),
        r#"[[1,"a"],[2,"?"],[3,"?"]]"#
    );
    assert_eq!(
        show("Iterator.zip([[1], [2]], { mode: 'strict' }).toArray()"),
        "[[1,2]]"
    );
    assert!(
        eval("Iterator.zip([[1], [2, 3]], { mode: 'strict' }).toArray()").contains("TypeError")
    );
    assert!(eval("Iterator.zip([[1]], { mode: 'other' })").contains("TypeError"));
    assert_eq!(
        show("Iterator.zipKeyed({ n: [1, 2], s: ['a', 'b', 'c'], skip: undefined }).toArray()"),
        r#"[{"n":1,"s":"a"},{"n":2,"s":"b"}]"#
    );
    assert_eq!(
        eval("Object.getPrototypeOf(Iterator.zipKeyed({ a: [1] }).next().value) === null"),
        "true"
    );
    // Un arrêt prématuré ferme les itérateurs ouverts, du dernier au premier.
    assert_eq!(
        eval(
            "var log = []; var make = name => ({ __proto__: Iterator.prototype, \
              next() { return { done: false, value: name }; }, \
              return() { log.push(name); return {}; } }); \
              var zipped = Iterator.zip([make('a'), make('b')]); zipped.next(); zipped.return(); \
              log.join()"
        ),
        "b,a"
    );
}

#[test]
fn disposable_stacks() {
    // Libération dans l'ordre inverse, une seule fois.
    assert_eq!(
        eval(
            "var log = []; var stack = new DisposableStack(); \
             stack.use({ [Symbol.dispose]() { log.push('a'); } }); \
             stack.adopt('b', value => log.push(value)); \
             stack.defer(() => log.push('c')); stack.use(null); \
             stack.dispose(); stack.dispose(); [log.join(), stack.disposed].join(' ')"
        ),
        "c,b,a true"
    );
    // Les erreurs de libération s'empilent dans des SuppressedError.
    assert_eq!(
        eval(
            "var stack = new DisposableStack(); \
             stack.defer(() => { throw new Error('premier'); }); \
             stack.defer(() => { throw new Error('second'); }); \
             try { stack.dispose(); } catch (e) { \
               [e instanceof SuppressedError, e.error.message, e.suppressed.message].join() }"
        ),
        "true,premier,second"
    );
    // `move` transfère les ressources ; la pile d'origine est libérée.
    assert_eq!(
        eval(
            "var log = []; var stack = new DisposableStack(); stack.defer(() => log.push(1)); \
             var moved = stack.move(); \
             [stack.disposed, moved.disposed, log.length, (moved.dispose(), log.length)].join()"
        ),
        "true,false,0,1"
    );
    assert!(eval("new DisposableStack().use({})").contains("TypeError"));
    assert!(
        eval("var s = new DisposableStack(); s.dispose(); s.use(null)").contains("ReferenceError")
    );
    assert!(eval("DisposableStack.prototype.use.call({}, null)").contains("TypeError"));
    assert!(eval("DisposableStack()").contains("TypeError"));
    assert_eq!(
        eval(
            "[DisposableStack.prototype[Symbol.dispose] === DisposableStack.prototype.dispose, \
              Object.prototype.toString.call(new AsyncDisposableStack()), \
              DisposableStack.prototype.use.toString().includes('native code'), \
              Iterator.prototype[Symbol.dispose].name].join()"
        ),
        "true,[object AsyncDisposableStack],true,[Symbol.dispose]"
    );
    // Version asynchrone : les libérations sont attendues l'une après l'autre.
    let mut vm = Vm::new();
    let run = |vm: &mut Vm, source: &str| match vm.eval(source) {
        Ok(value) => vm.display(&value),
        Err(error) => format!("ERREUR {error}"),
    };
    assert_eq!(
        run(
            &mut vm,
            "var log = []; var stack = new AsyncDisposableStack(); \
             stack.use({ async [Symbol.asyncDispose]() { await null; log.push('a'); } }); \
             stack.use({ [Symbol.dispose]() { log.push('b'); } }); \
             stack.defer(async () => { log.push('c'); }); \
             var done = stack.disposeAsync().then(() => log.push('fin')); \
             [done instanceof Promise, stack.disposed, log.join()].join(' ')"
        ),
        "true true c"
    );
    assert_eq!(run(&mut vm, "log.join()"), "c,b,a,fin");
    assert_eq!(
        run(
            &mut vm,
            "var outcome; AsyncDisposableStack.prototype.disposeAsync.call({}) \
               .catch(e => { outcome = e instanceof TypeError; }); typeof outcome"
        ),
        "undefined"
    );
    assert_eq!(run(&mut vm, "outcome"), "true");
    // Un nom redéfini puis supprimé ne reparaît pas.
    assert_eq!(
        eval(
            "var f = { [Symbol.iterator]() {} }[Symbol.iterator]; \
              [f.name, delete f.name, Object.hasOwn(f, 'name')].join()"
        ),
        "[Symbol.iterator],true,false"
    );
}

#[test]
fn using_declarations() {
    let prelude = "var log = []; \
        function res(name) { return { [Symbol.dispose]() { log.push(name); } }; } ";
    let run = |body: &str| eval(&format!("{prelude}{body}"));
    // Libération en sortie de bloc, dans l'ordre inverse des déclarations.
    assert_eq!(
        run("{ using a = res('a'), b = res('b'); using c = null; log.push('corps'); } log.join()"),
        "corps,b,a"
    );
    // À la sortie par `return`, `break` ou `continue`, et par exception.
    assert_eq!(
        run("function f() { using a = res('a'); return log.length; } [f(), log.join()].join(' ')"),
        "0 a"
    );
    assert_eq!(
        run(
            "for (var i = 0; i < 3; i++) { using a = res(i); if (i == 1) continue; \
             if (i == 2) break; log.push('x'); } log.join()"
        ),
        "x,0,1,2"
    );
    assert_eq!(
        run("try { using a = res('a'); throw new Error('boum'); } \
             catch (e) { log.push(e.message); } log.join()"),
        "a,boum"
    );
    // Une libération qui lève enveloppe l'exception en cours.
    assert_eq!(
        run(
            "try { using a = { [Symbol.dispose]() { throw new Error('fin'); } }; \
             throw new Error('corps'); } \
             catch (e) { [e.name, e.error.message, e.suppressed.message].join() }"
        ),
        "SuppressedError,fin,corps"
    );
    // Boucles : ressource de la boucle entière, ou d'un tour.
    assert_eq!(
        run("for (using a = res('a'), n = null; log.length < 2;) log.push('tour'); log.join()"),
        "tour,tour,a"
    );
    assert_eq!(
        run("for (using a of [res(1), res(2)]) log.push('tour'); log.join()"),
        "tour,1,tour,2"
    );
    // Liaison constante, en zone morte avant son initialisation.
    assert!(run("{ using a = res('a'); a = 1; }").contains("TypeError"));
    assert!(run("{ a; using a = res('a'); }").contains("ReferenceError"));
    assert!(run("{ using a = 1; }").contains("TypeError"));
    assert!(run("{ using a = {}; }").contains("TypeError"));
    // Syntaxe : ni au premier niveau d'un script, ni dans une clause de
    // `switch`, ni sans initialisation, ni avec un motif.
    for source in [
        "using a = null;",
        "switch (1) { case 1: using a = null; }",
        "{ using a; }",
        "{ using {a} = null; }",
        "if (1) using a = null;",
        "for (using a in {}) ;",
        "function f() { await using a = null; }",
    ] {
        assert!(eval(source).contains("SyntaxError"), "{source}");
    }
    // `using` reste un identifiant ordinaire.
    assert_eq!(eval("var using = 2; using\n* 3"), "6");
    assert_eq!(
        eval("var using = [7]; var x = 0; for (using of [5]) ; using"),
        "5"
    );
    // `await using` : la libération asynchrone est attendue.
    let mut vm = Vm::new();
    let step = |vm: &mut Vm, source: &str| match vm.eval(source) {
        Ok(value) => vm.display(&value),
        Err(error) => format!("ERREUR {error}"),
    };
    assert_eq!(
        step(
            &mut vm,
            "var log = []; \
             (async function () { \
               { await using a = { async [Symbol.asyncDispose]() { await null; log.push('a'); } }; \
                 using b = { [Symbol.dispose]() { log.push('b'); } }; \
                 log.push('corps'); } \
               log.push('suite'); \
               for await (using c of [{ [Symbol.dispose]() { log.push('c'); } }]) log.push('tour'); \
             })().then(() => log.push('fin')); log.join()"
        ),
        "corps,b"
    );
    assert_eq!(step(&mut vm, "log.join()"), "corps,b,a,suite,tour,c,fin");
}

#[test]
fn shadow_realm_boundary() {
    // Les primitives passent ; les objets sont refusés ; le royaume a ses
    // propres intrinsèques et son propre objet global.
    assert_eq!(
        eval(
            "var realm = new ShadowRealm(); globalThis.marque = 1; \
             [realm.evaluate('1 + 1'), realm.evaluate('typeof marque'), \
              realm.evaluate('Array.prototype.ajout = 1; 2'), [].ajout].join()"
        ),
        "2,undefined,2,"
    );
    assert!(eval("new ShadowRealm().evaluate('({})')").contains("TypeError"));
    assert!(eval("new ShadowRealm().evaluate('throw new RangeError()')").contains("TypeError"));
    assert!(eval("new ShadowRealm().evaluate('1 +')").contains("SyntaxError"));
    assert!(eval("new ShadowRealm().evaluate(1)").contains("TypeError"));
    assert!(eval("ShadowRealm()").contains("TypeError"));
    assert!(eval("ShadowRealm.prototype.evaluate.call({}, '1')").contains("TypeError"));
    // Une fonction est enveloppée : arguments et résultat traversent la
    // frontière, les fonctions dans les deux sens.
    assert_eq!(
        eval(
            "var realm = new ShadowRealm(); \
             var add = realm.evaluate('(function add(a, b) { return a + b; })'); \
             var apply = realm.evaluate('(f, x) => f(x) * 2'); \
             [add(2, 3), add.name, add.length, typeof add.prototype, \
              apply(x => x + 1, 4), add instanceof Function, \
              Object.getPrototypeOf(add) === Function.prototype].join()"
        ),
        "5,add,2,undefined,10,true,true"
    );
    assert!(
        eval("new ShadowRealm().evaluate('(f) => f()')(() => { throw 1; })").contains("TypeError")
    );
    assert!(eval("new ShadowRealm().evaluate('(x) => x')({})").contains("TypeError"));
    assert_eq!(
        eval("Object.prototype.toString.call(new ShadowRealm())"),
        "[object ShadowRealm]"
    );
}

#[test]
fn import_attributes() {
    // Modules JSON et texte : un seul export, `default`.
    assert_eq!(
        eval_modules(
            &[
                (
                    "main",
                    r#"import config from './config' with { type: 'json' };
                       import * as ns from './config' with { "type": "json" };
                       import texte from './config' with { type: 'text' };
                       globalThis.out = [config.nom, config.liste.length, ns.default === config,
                         Object.keys(ns).join(), typeof texte, texte.length].join();"#
                ),
                (
                    "config",
                    r#"{ "nom": "oxyde", "liste": [1, 2, 3], "__proto__": 1 }"#
                ),
            ],
            "out"
        ),
        "oxyde,3,true,default,string,54"
    );
    // Un JSON invalide est une erreur de syntaxe ; un type inconnu est refusé.
    assert!(
        eval_modules(
            &[
                ("main", "import x from './data' with { type: 'json' };"),
                ("data", "{ nom: 1 }")
            ],
            "1"
        )
        .contains("SyntaxError")
    );
    assert!(
        eval_modules(
            &[
                ("main", "import x from './data' with { type: 'css' };"),
                ("data", "a {}")
            ],
            "1"
        )
        .contains("TypeError")
    );
    // Seul `type` est reconnu, et un attribut ne se répète pas.
    for source in [
        "import x from './data' with { mode: 'x' };",
        "import x from './data' with { type: 'json', type: 'json' };",
        "import x from './data' with { type: json };",
    ] {
        assert!(
            eval_modules(&[("main", source), ("data", "1")], "1").contains("SyntaxError"),
            "{source}"
        );
    }
    // `import()` : le second argument porte les attributs.
    assert_eq!(
        eval_modules(
            &[
                (
                    "main",
                    r#"globalThis.out = [];
                       import('./data', { with: { type: 'json' } }).then(ns => out.push(ns.default.n));
                       import('./data', 1).catch(e => out.push(e.name));
                       import('./data', { with: { type: 1 } }).catch(e => out.push(e.name));
                       import('./data', { with: { autre: 'x' } }).catch(e => out.push(e.name));"#
                ),
                ("data", r#"{ "n": 7 }"#),
            ],
            "out.sort().join()"
        ),
        "7,TypeError,TypeError,TypeError"
    );
}

#[test]
fn import_defer() {
    // Le module différé n'est évalué qu'au premier usage d'une de ses
    // propriétés ; ni un symbole ni `then` ne le déclenchent.
    assert_eq!(
        eval_modules(
            &[
                (
                    "main",
                    "import defer * as lent from './lent';
                     import './vif';
                     globalThis.out = [globalThis.journal.join()];
                     out.push(Object.prototype.toString.call(lent), lent.then, typeof lent[Symbol.iterator]);
                     out.push(globalThis.journal.join());
                     out.push(lent.valeur, globalThis.journal.join(), 'absent' in lent);"
                ),
                (
                    "lent",
                    "(globalThis.journal ??= []).push('lent'); export const valeur = 7; export const then = 1;"
                ),
                ("vif", "(globalThis.journal ??= []).push('vif');"),
            ],
            "out.join(' ')"
        ),
        "vif [object Deferred Module]  undefined vif 7 vif,lent false"
    );
    // Importé aussi sans `defer`, il est évalué normalement ; les deux
    // espaces de noms sont des objets distincts.
    assert_eq!(
        eval_modules(
            &[
                (
                    "main",
                    "import defer * as a from './dep'; import * as b from './dep';
                     globalThis.out = [globalThis.vu, a === b, a.x === b.x].join();"
                ),
                ("dep", "globalThis.vu = 1; export const x = {};"),
            ],
            "out"
        ),
        "1,false,true"
    );
    // `import source` : un module JavaScript n'a pas de source à fournir.
    assert!(
        eval_modules(
            &[
                ("main", "import source s from './dep';"),
                ("dep", "export {};")
            ],
            "1"
        )
        .contains("SyntaxError")
    );
    assert!(
        eval_modules(
            &[
                ("main", "import defer x from './dep';"),
                ("dep", "export default 1;")
            ],
            "1"
        )
        .contains("SyntaxError")
    );
}

#[test]
fn temporal_basics() {
    // `Temporal` se construit au premier usage et reste le même objet.
    assert_eq!(
        eval("[typeof Temporal, Temporal === globalThis.Temporal].join()"),
        "object,true"
    );
    assert_eq!(
        eval(
            "[new Temporal.PlainDate(2024, 2, 29).add({ years: 1 }), \
              Temporal.PlainDate.from('2024-01-31').until('2024-03-01', { largestUnit: 'months' }), \
              Temporal.PlainTime.from('23:59:59.5').round('second'), \
              Temporal.PlainYearMonth.from('2024-02').daysInMonth, \
              Temporal.PlainMonthDay.from('02-29').toPlainDate({ year: 2023 })].join()"
        ),
        "2025-02-28,P1M1D,00:00:00,29,2023-02-28"
    );
    // Durées : arrondi relatif à une date, total exact, comparaison.
    assert_eq!(
        eval(
            "var d = Temporal.Duration.from('P1Y2M3DT4H5.5S'); \
             [d.round({ largestUnit: 'hours', relativeTo: '2020-01-01' }), \
              Temporal.Duration.from({ months: 1, hours: 10 }).total({ unit: 'months', relativeTo: '2020-01-31' }), \
              Temporal.Duration.compare('PT36H', 'P1D')].join()"
        ),
        "PT10276H5.5S,1.0134408602150538,1"
    );
    // Instants et dates avec fuseau (décalage fixe).
    assert_eq!(
        eval(
            "var z = Temporal.ZonedDateTime.from('2020-03-08T01:30+02:00[+02:00]'); \
             [z.add({ hours: 25 }), z.toInstant(), z.epochNanoseconds, \
              new Date(0).toTemporalInstant(), Temporal.Instant.from('1970-01-01T00:00Z').epochMilliseconds].join()"
        ),
        "2020-03-09T02:30:00+02:00[+02:00],2020-03-07T23:30:00Z,1583623800000000000,1970-01-01T00:00:00Z,0"
    );
    // Erreurs : hors limites, marque interne, conversion en primitive.
    assert!(eval("new Temporal.PlainDate(275760, 9, 14)").contains("RangeError"));
    assert!(eval("Temporal.PlainDate.prototype.toString.call({})").contains("TypeError"));
    assert!(eval("+Temporal.Now.instant()").contains("TypeError"));
    assert!(
        eval("Temporal.ZonedDateTime.from('2020-01-01T00:00[Europe/Paris]')")
            .contains("RangeError")
    );
    // Un membre privé ne passe par aucune trappe de Proxy.
    assert_eq!(
        eval(
            "var seen = []; class A { #x = 1; static has(o) { return #x in o; } } \
             var p = new Proxy({}, { has(t, k) { seen.push(k); return true; } }); \
             [A.has(p), seen.length].join()"
        ),
        "false,0"
    );
}

#[test]
fn nested_parentheses_parse_in_linear_time() {
    // `e=(e=(e=(…` : chaque parenthèse est d'abord essayée comme paramètres
    // d'une fonction fléchée ; sans mémoire des échecs, le temps double à
    // chaque niveau et 40 niveaux ne finiraient jamais.
    let depth = 40;
    let mut source = String::from("var e = 'a'; e = ");
    for _ in 0..depth {
        source.push_str("(e = ");
    }
    source.push('e');
    for _ in 0..depth {
        source.push_str(".concat('b'))");
    }
    source.push_str("; e.length");
    assert_eq!(eval(&source), "41");
    // Les fonctions fléchées imbriquées dans des valeurs par défaut restent lues.
    assert_eq!(
        eval("var f = (a = (b = (c = 2) => c * 2) => b() + 1) => a() + 1; f()"),
        "6"
    );
    assert_eq!(eval("var g = (a = (1 + 2)) => a; (g)() + (g(4))"), "7");
}

#[test]
fn long_strings_are_indexed_in_linear_time() {
    // `length`, `charCodeAt` et `s[i]` sur une longue chaîne non ASCII : un
    // repère garde la position atteinte, sans quoi la boucle coûterait le
    // carré de la longueur (200 000 caractères ne finiraient pas).
    assert_eq!(
        eval(
            "var s = 'é😀a'.repeat(70000); var n = 0;
             for (var i = 0; i < s.length; i++) n += s.charCodeAt(i) === 97 ? 1 : 0;
             [s.length, n, s.charCodeAt(0), s.charCodeAt(1), s.charCodeAt(2), s.charCodeAt(3),
              s[3], s.charAt(279999), s[280000], s.charCodeAt(280000),
              // Retour en arrière, puis saut en avant.
              s.charCodeAt(139999), s.charCodeAt(4), s.charCodeAt(279996)].join()"
        ),
        "280000,70000,233,55357,56832,97,a,a,,NaN,97,233,233"
    );
    // Deux chaînes lues en alternance, et une chaîne courte.
    assert_eq!(
        eval(
            "var a = 'x'.repeat(50) + 'é', b = 'y'.repeat(60) + 'ü', out = [];
             for (var i = 48; i < 52; i++) out.push(a.charCodeAt(i), b.charCodeAt(i + 9));
             out.join() + '|' + 'aé'.charCodeAt(1) + '|' + 'aé'.length"
        ),
        "120,121,120,121,233,121,NaN,252|233|2"
    );
}

#[test]
fn captured_variables_survive_calls_and_generators() {
    // Les cellules ouvertes sont rangées par registre : les retours de
    // fonctions n'en ferment que la fin, les générateurs en rouvrent au milieu.
    assert_eq!(
        eval(
            "function f() {
               var a = 1, b = 2, c = 3;
               var lire = () => [a, b, c].join('');
               function* g() { var x = 10; var h = () => x + a; yield h(); a = 5; x = 20; yield h(); }
               var it = g(); var premier = it.next().value;
               var interne = (function () { var d = 4; return () => d + c; })();
               b = 7;
               return [premier, it.next().value, interne(), lire()].join();
             }
             f()"
        ),
        "11,25,7,573"
    );
}

#[test]
fn simple_instructions_keep_their_semantics() {
    // Le chemin rapide de l'interpréteur ne couvre que les cas sans effet de
    // bord ; les autres retombent sur le chemin général.
    assert_eq!(
        eval(
            "var o = { a: 1, get b() { return 2; } }, p = Object.create(o), t = [1, , 3];
             var r = [p.a, p.b, p.absent, t[0], t[1], t[2], t[5], 7 & 3, -1 >>> 28, 1 << 33, 5 % 3,
                      '2' * 3, 1 / 0, NaN === NaN, null === null, 'a' === 'a', 0 === -0];
             var n = 0; for (var i = 0; i < 1000; i++) { if (i % 3 === 0) continue; n += i; }
             r.join() + '|' + n"
        ),
        "1,2,,1,,3,,3,15,2,2,6,Infinity,false,true,true,true|332667"
    );
    assert!(eval("let x = 1; { x; let y = y + 1; }").contains("ReferenceError"));
}

#[test]
fn maps_and_sets_are_iterated_live() {
    // Les entrées ajoutées pendant le parcours sont visitées, celles
    // retirées ne le sont pas ; un retrait avant la position ne fait rien
    // sauter.
    assert_eq!(
        eval(
            "var out = [];
             var s = new Set([1, 2, 3]);
             for (var x of s) { out.push(x); if (x === 1) { s.delete(2); s.add(4); } }
             var m = new Map([['a', 1], ['b', 2], ['c', 3]]);
             for (var [k] of m) { out.push(k); if (k === 'b') { m.delete('a'); m.set('d', 4); } }
             var t = new Set([1, 2]);
             t.forEach(function (v) { out.push('f' + v); if (v < 4) t.add(v + 2); });
             var it = new Set([1]).values(); it.next(); out.push(it.next().done);
             var u = new Set([1, 2, 3]), seen = [];
             for (var y of u) { seen.push(y); if (y === 2) { u.clear(); u.add(9); } }
             out.push(seen.join('-'), Object.prototype.toString.call(new Map().keys()),
                      Object.prototype.toString.call(new Set().values()), Set.prototype.keys === Set.prototype.values);
             out.join()"
        ),
        "1,3,4,a,b,c,d,f1,f2,f3,f4,f5,true,1-2-9,[object Map Iterator],[object Set Iterator],true"
    );
}

#[test]
fn super_references_follow_the_standard_order() {
    assert_eq!(
        eval(
            "var out = [];
             // Sans prototype, `super.x` est une erreur de type.
             var o = { m() { try { return super.x; } catch (e) { return e.name; } } };
             Object.setPrototypeOf(o, null);
             out.push(o.m());
             // La base est lue avant que la clé ne soit convertie.
             var p1 = { p: 'bon' }, p2 = { p: 'mauvais' };
             var q = { __proto__: p1, m() { return super[key]; } };
             var key = { toString() { Object.setPrototypeOf(q, p2); return 'p'; } };
             out.push(q.m());
             // `this` doit être lié avant `super[…]`.
             class A {}
             class B extends A { constructor() { try { super[super()]; } catch (e) { out.push(e.name); } } }
             try { new B(); } catch (e) {}
             // Le constructeur parent est lu au moment de l'appel.
             class C extends Object { constructor() { try { super(); } catch (e) { out.push(e.name); } } }
             Object.setPrototypeOf(C, parseInt);
             try { new C(); } catch (e) {}
             // Un appel pris pour cible n'échoue qu'à l'exécution, après l'appel.
             var called = 0; function f() { called++; }
             try { f() = 1; } catch (e) { out.push(e.name, called); }
             out.push(Object.fromEntries(new Map([['a', 1]])).a, Math.sumPrecise([1e308, 1e308, -1e308]),
                      Math.sumPrecise([0.1, 0.2, -0.3]) === 0.1 + 0.2 - 0.3);
             out.join()"
        ),
        "TypeError,bon,ReferenceError,TypeError,ReferenceError,1,1,1e+308,false"
    );
}

#[test]
fn wrappers_completions_and_eval_follow_the_standard() {
    assert_eq!(
        eval(
            "var out = [];
             // Une enveloppe passe par son `valueOf`, même redéfini.
             var n = new Number(42); n.valueOf = function () { return 2; };
             out.push(+n, n + 1, JSON.stringify([n]));
             // Un paramètre nommé `arguments` prend la place de l'objet.
             out.push((function (arguments) { return arguments; })(7));
             // Un `finally` qui se termine normalement ne change pas la valeur d'achèvement.
             out.push(eval('1; try { 3; } finally { 5; }'), eval('1; do { try { 3; } finally { 5; break; } } while (false);'));
             // Un `var` évalué ne redéclare pas un `let` de la fonction, sauf le paramètre d'un `catch`.
             out.push((function () { let x; try { eval('var x;'); return 'permis'; } catch (e) { return e.name; } })());
             out.push((function () { try { throw 1; } catch (e) { eval('var e = 2;'); return e; } })());
             // `eval(...liste)` reste direct.
             out.push((function () { var local = 'vu'; return eval(...['local']); })());
             // `await` reste un identifiant dans une fonction fléchée d'un bloc `static`.
             class C { static { out.push((() => { var await = 'nom'; return await; })()); } }
             out.join()"
        ),
        "2,3,[2],7,3,5,SyntaxError,2,vu,nom"
    );
}

#[test]
fn string_slices_and_searches_use_utf16_positions() {
    assert_eq!(
        eval(
            "var s = 'aé😀b'.repeat(20000), out = [];
             // Tranches successives, comme le fait un analyseur de texte.
             var n = 0; for (var i = 0; i < s.length; i += 5) n += s.slice(i, i + 5).length;
             out.push(n, s.slice(0, 5), s.substring(5, 7), s.substr(99995, 5), s.slice(-1), s.slice(3, 4).length,
                      s.indexOf('b'), s.indexOf('b', 5), s.indexOf('😀', 99990), s.lastIndexOf('a'),
                      s.includes('éa'), s.startsWith('😀b', 2), s.endsWith('b'), s.at(-2).length,
                      s.codePointAt(2), s.codePointAt(3));
             out.join()"
        ),
        "100000,aé😀b,aé,aé😀b,b,1,4,9,99992,99995,false,true,true,1,128512,56832"
    );
}

#[test]
fn arrows_share_this_new_target_and_super_with_their_constructor() {
    assert_eq!(
        eval(
            "var out = [];
             class A { constructor() { this.a = 1; } }
             // `super()` appelé depuis une fonction fléchée lie le `this` du constructeur.
             class B extends A { constructor() { (() => super())(); this.b = 2; } }
             var b = new B(); out.push(b.a, b.b, b instanceof B);
             // Une flèche créée avant `super()` voit `this` une fois lié, pas avant.
             class C extends A {
               constructor() {
                 var f = () => this, early;
                 try { f(); } catch (e) { early = e.name; }
                 super();
                 out.push(early, f() === this);
               }
             }
             new C();
             // `super()` ne lie `this` qu'une fois, d'où qu'il soit appelé.
             class D extends A { constructor() { var f = () => super(); f(); try { f(); } catch (e) { out.push(e.name); } } }
             new D();
             // `new.target` d'une flèche est celui de la fonction qui l'entoure.
             function F() { return (() => new.target)(); }
             out.push(F() === undefined, new F() === F);
             out.join()"
        ),
        "1,2,true,ReferenceError,true,ReferenceError,true,true"
    );
}

#[test]
fn test262_fifth_batch() {
    assert_eq!(
        eval(
            "var out = [];
             // `for…in` ne visite pas une clé supprimée en cours de route.
             var o = { a: 1, b: 2, c: 3 }, seen = '';
             for (var k in o) { delete o.b; seen += k; }
             out.push(seen);
             // L'opérande gauche de `>` et `<=` est converti le premier.
             var x = { valueOf() { throw 'x'; } }, y = { valueOf() { throw 'y'; } };
             try { x > y; } catch (e) { out.push(e); }
             try { x <= y; } catch (e) { out.push(e); }
             // `null[clé]` échoue sans convertir la clé.
             try { null[{ toString() { throw 'clé'; } }]; } catch (e) { out.push(e instanceof TypeError); }
             // `decodeURI` garde les caractères réservés, `decodeURIComponent` non.
             out.push(decodeURI('%3B%41%C3%A9'), decodeURIComponent('%3B%41%C3%A9'));
             for (var bad of ['%', '%4', '%C3', '%C3%41', '%ED%A0%80', '%80'])
               try { decodeURIComponent(bad); out.push('accepté'); } catch (e) { out.push(e.name === 'URIError'); }
             // Un `return()` pendant une déstructuration ferme l'itérateur.
             var closed = 0, it = { next() { return { done: false }; }, return() { closed++; return {}; } };
             var iterable = { [Symbol.iterator]() { return it; } };
             function* g() { var [v = yield] = iterable; }
             var gen = g(); gen.next(); gen.return(); out.push(closed);
             // Une classe dérivée d'`Object` ne rend pas l'objet reçu en argument.
             class O extends Object {}
             var arg = { p: 1 }, made = new O(arg);
             out.push(made === arg, Object.getPrototypeOf(arg) === Object.prototype, made instanceof O);
             out.push(Number.parseFloat === parseFloat, Number.parseInt === parseInt,
                      TypeError.prototype.hasOwnProperty('message'));
             out.join()"
        ),
        "ac,x,x,true,%3BAé,;Aé,true,true,true,true,true,true,1,false,true,true,true,true,true"
    );
}

#[test]
fn module_exports_resolution_and_namespace_object() {
    // Un nom fourni par deux `export *` avec des liaisons différentes est
    // ambigu : absent de l'espace de noms, et l'importer est une erreur.
    let ambiguous = [
        ("a", "export const x = 1, seul = 'a';"),
        ("b", "export const x = 2;"),
        ("les-deux", "export * from './a'; export * from './b';"),
    ];
    let mut modules = ambiguous.to_vec();
    modules.push((
        "main",
        "import * as ns from './les-deux'; globalThis.out = Object.keys(ns).join();",
    ));
    assert_eq!(eval_modules(&modules, "out"), "seul");
    let mut modules = ambiguous.to_vec();
    modules.push(("main", "import { x } from './les-deux';"));
    assert!(eval_modules(&modules, "1").starts_with("ERREUR SyntaxError"));
    // Le même nom atteint par deux chemins vers la même liaison ne l'est pas,
    // y compris par `import` puis `export`.
    assert_eq!(
        eval_modules(
            &[
                (
                    "main",
                    "import { x, ns } from './les-deux'; import * as direct from './a';
                          globalThis.out = [x, ns === direct].join();"
                ),
                ("a", "export const x = 1;"),
                (
                    "b",
                    "import { x } from './a'; import * as ns from './a'; export { x, ns };"
                ),
                ("c", "export { x } from './a'; export * as ns from './a';"),
                ("les-deux", "export * from './b'; export * from './c';"),
            ],
            "out"
        ),
        "1,true"
    );
    // L'espace de noms présente ses exports comme des données ; rien ne s'y
    // redéfinit, et un export non initialisé ne se lit pas.
    assert_eq!(
        eval_modules(
            &[
                ("main", "import * as ns from './main'; export let tard; export const fixe = 7; var out = [];
                          var d = Object.getOwnPropertyDescriptor(ns, 'fixe');
                          out.push(d.value, d.writable, d.enumerable, d.configurable, 'get' in d);
                          out.push(Reflect.defineProperty(ns, 'fixe', { value: 7 }), Reflect.defineProperty(ns, 'fixe', { value: 8 }),
                                   Reflect.defineProperty(ns, 'absent', { value: 1 }));
                          import * as autre from './autre';
                          out.push(autre.erreurs);
                          globalThis.out = out.join();"),
                ("autre", "import * as ns from './main'; var erreurs = [];
                           for (var essai of [() => Object.keys(ns), () => Object.prototype.hasOwnProperty.call(ns, 'tard'), () => Object.getOwnPropertyDescriptor(ns, 'fixe')])
                             try { essai(); erreurs.push('lu'); } catch (e) { erreurs.push(e.name); }
                           erreurs = erreurs.join('|'); export { erreurs };"),
            ],
            "out"
        ),
        "7,true,true,false,false,true,false,false,ReferenceError|ReferenceError|ReferenceError"
    );
}

#[test]
fn module_functions_exist_before_evaluation() {
    // Cycle d'importations : la dépendance, évaluée la première, appelle une
    // fonction du module qui l'importe ; l'export par défaut anonyme aussi.
    assert_eq!(
        eval_modules(
            &[
                ("main", "import './dep'; import anonyme from './main';
                          export function noter(nom) { (noter.liste ||= []).push(nom); }
                          export default function () { return 'défaut'; }
                          noter('main');
                          globalThis.out = [noter.liste.join('|'), anonyme(), anonyme.name].join();"),
                ("dep", "import defaut, { noter } from './main'; noter('dep'); noter(defaut());"),
            ],
            "out"
        ),
        "dep|défaut|main,défaut,default"
    );
    // Un `const` de premier niveau ne se réaffecte pas, même depuis une fonction.
    assert_eq!(
        eval_modules(
            &[(
                "main",
                "const c = 1; let l = 1; try { (() => { l = 2; c = 2; })(); } catch (e) { globalThis.out = [e.name, c, l].join(); }"
            )],
            "out"
        ),
        "TypeError,1,2"
    );
    // `import { eval }` lie un nom interdit.
    assert!(
        eval_modules(
            &[(
                "main",
                "var x; export { x as eval }; import { eval } from './main';"
            )],
            "1"
        )
        .starts_with("ERREUR SyntaxError")
    );
}

#[test]
fn for_await_closes_its_iterator() {
    let mut vm = Vm::new();
    let source = "var log = [];
        function make(name, ret) {
          return { [Symbol.asyncIterator]() { var i = 0; return {
            next() { if (name === 'next-lève') throw 'N'; return Promise.resolve({ value: i++, done: i > 3 }); },
            return() { log.push(name); return ret === undefined ? Promise.resolve({}) : ret; } }; } };
        }
        async function* gen() { try { yield 1; yield 2; } finally { log.push('finally'); } }
        (async function () {
          for await (var x of make('break')) { break; }
          // Épuisé, ou `next()` en échec : rien à fermer.
          for await (var x of make('épuisé')) { }
          try { for await (var x of make('next-lève')) { } } catch (e) { log.push('reçu ' + e); }
          try { for await (var x of make('throw')) { throw 'E'; } } catch (e) { log.push('reçu ' + e); }
          // `return()` doit rendre un objet.
          try { for await (var x of make('pas-objet', 5)) { break; } } catch (e) { log.push(e.name); }
          await (async function () { for await (var x of make('return')) { return 1; } })();
          externe: for (var k of [1, 2]) { for await (var x of make('continue' + k)) { continue externe; } }
          // Le `finally` d'un générateur asynchrone abandonné s'exécute.
          for await (var x of gen()) { break; }
          for await (var x of make('tour-suivant')) { continue; }
          globalThis.out = log.join();
        })().catch(e => { globalThis.out = 'ERREUR ' + e; });";
    assert!(vm.eval(source).is_ok());
    vm.run_microtasks();
    let out = vm.eval("out").map(|v| vm.display(&v)).unwrap_or_default();
    assert_eq!(
        out,
        "break,reçu N,throw,reçu E,pas-objet,TypeError,return,continue1,continue2,finally"
    );
}

#[test]
fn test262_seventh_batch() {
    assert_eq!(
        eval(
            "var out = [];
             // `Array.isArray` d'un mandataire révoqué est une erreur.
             var r = Proxy.revocable([], {}); r.revoke();
             try { Array.isArray(r.proxy); } catch (e) { out.push(e.name); }
             try { [].concat(r.proxy); } catch (e) { out.push(e.name); }
             out.push(Array.isArray(new Proxy([], {})));
             // Affecter un `let` capturé avant son initialisation est une erreur.
             { function f() { x = 1; } try { f(); } catch (e) { out.push(e.name); } let x; f(); out.push(x); }
             // `await` n'est pas permis dans les paramètres d'une flèche async.
             for (var source of ['async (await) => 1', 'async (a = await 1) => 1', 'async (a = (await) => 1) => 1', '/./gg', '/./z'])
               try { eval(source); out.push('accepté'); } catch (e) { out.push(e.name); }
             var await = 2, async = (n) => n + 1;
             out.push(async(await), typeof (async (a) => a));
             out.join()"
        ),
        "TypeError,TypeError,true,ReferenceError,1,SyntaxError,SyntaxError,SyntaxError,SyntaxError,SyntaxError,3,function"
    );
}

#[test]
fn modules_with_top_level_await_evaluate_in_order() {
    // Un module qui attend ne retient pas son voisin : `b` s'exécute avant
    // la reprise de `a`, et `main` après les deux.
    assert_eq!(
        eval_modules(
            &[
                (
                    "main",
                    "import './a'; import './b'; journal.push('main'); globalThis.out = journal.join();"
                ),
                (
                    "a",
                    "globalThis.journal = ['a1']; await 0; await 0; journal.push('a2');"
                ),
                ("b", "journal.push('b');"),
            ],
            "out"
        ),
        "a1,b,a2,main"
    );
    // Un `await` dans une fonction fléchée n'est pas celui du module, et la
    // dernière expression du module n'en retarde pas la fin.
    assert_eq!(
        eval_modules(
            &[(
                "main",
                "globalThis.n = (globalThis.n || 0) + 1;
                 import('./main').then(async (ns) => { await 0; globalThis.out = n + ':' + typeof ns; });"
            )],
            "out"
        ),
        "1:object"
    );
    // L'échec d'un module qui attendait atteint celui qui l'importe, et un
    // `import()` ultérieur du même module est rejeté par la même valeur.
    assert_eq!(
        eval_modules(
            &[
                (
                    "main",
                    "globalThis.out = [];
                     try { await import('./parent'); } catch (e) { out.push(e); }
                     try { await import('./enfant'); } catch (e) { out.push(e); }
                     out = out.join() + ',' + typeof parentFait;"
                ),
                ("parent", "import './enfant'; globalThis.parentFait = true;"),
                ("enfant", "await 0; throw 'raté';"),
            ],
            "out"
        ),
        "raté,raté,undefined"
    );
    // Importer dynamiquement un module encore en attente : la promesse suit
    // la fin de son évaluation.
    assert_eq!(
        eval_modules(
            &[
                (
                    "main",
                    "import { pret } from './lent';
                     globalThis.out = [pret, (await import('./lent')).pret].join();"
                ),
                (
                    "lent",
                    "export let pret = false; globalThis.tot = import('./lent').then((ns) => ns.pret);
                     await 0; pret = true;"
                ),
            ],
            "out + ',' + typeof tot"
        ),
        "true,true,object"
    );
    // Une erreur levée sans attendre est rendue par `eval_module`.
    assert!(
        eval_modules(
            &[
                ("main", "import './casse';"),
                ("casse", "throw new RangeError('non');")
            ],
            "1"
        )
        .starts_with("ERREUR")
    );
    assert!(
        eval_modules(&[("main", "await 0; throw new RangeError('non');")], "1")
            .starts_with("ERREUR")
    );
}

#[test]
fn long_string_concatenation_appends_in_place() {
    // Une chaîne bâtie par `+=` reste une chaîne pour tout ce qui la lit.
    assert_eq!(
        eval(
            "let s = ''; for (let i = 0; i < 2000; i++) s += 'ab';
             [typeof s, s.length, s.slice(-3), s === 'ab'.repeat(2000), s == 'ab'.repeat(2000),
              s ? 1 : 0, Object.prototype.toString.call(s), JSON.stringify(s).length, [s].join('').length,
              new Map([[s, 1]]).get('ab'.repeat(2000)), ({ [s]: 2 })['ab'.repeat(2000)]].join()"
        ),
        "string,4000,bab,true,true,1,[object String],4002,4000,1,2"
    );
    // Deux suites d'une même chaîne ne se marchent pas dessus.
    assert_eq!(
        eval(
            "let base = 'x'.repeat(300); let a = base + 'A'; let b = base + 'B';
             let c = a + '1'; let d = a + '2'; a += '!';
             [a.slice(-2), b.slice(-2), c.slice(-3), d.slice(-3), base.length].join()"
        ),
        "A!,xB,xA1,xA2,300"
    );
    // Variable capturée, nombres et autres primitives ajoutés, objets convertis.
    assert_eq!(
        eval(
            "let s = 'é'.repeat(200); const add = (x) => { s += x; };
             add(1); add(true); add(null); add(undefined); add({ toString() { return 'o'; } }); add([1, 2]); add(1.5);
             const lire = () => s; [lire().length, lire().slice(200)].join()"
        ),
        "225,1truenullundefinedo1,21.5"
    );
    // Passée en argument, rendue, levée, gardée dans un objet ou un générateur.
    assert_eq!(
        eval(
            "function f(x) { return x; }
             function* g() { let s = 'y'.repeat(300); s += 'a'; yield s; s += 'b'; yield s; }
             let s = 'z'.repeat(300); s += 'q';
             const o = { p: s }; let pris; try { throw s; } catch (e) { pris = e; }
             [typeof f(s), o.p.length, pris === s, [...g()].map((v) => v.slice(-2)).join('|'),
              s + 1 === 'z'.repeat(300) + 'q1', 1 + s === '1' + 'z'.repeat(300) + 'q'].join()"
        ),
        "string,301,true,ya|ab,true,true"
    );
    assert!(eval("let s = 'x'.repeat(300); s += 'y'; s += Symbol()").contains("TypeError"));
    assert_eq!(
        eval("let s = 'x'.repeat(300); s += 'y'; (s + 10n).slice(-3)"),
        "y10"
    );
}

#[test]
fn int32_conversion_wraps_like_the_specification() {
    assert_eq!(
        eval(
            "[-1 >>> 0, 4294967296 | 0, 4294967297 | 0, -4294967297 | 0, 2147483648 | 0, -2147483649 | 0,
              1.9 | 0, -1.9 | 0, 2 ** 53 | 0, (2 ** 53 + 2) | 0, 2 ** 64 | 0, -(2 ** 63) | 0, 1e21 | 0,
              NaN | 0, Infinity | 0, -0.5 >>> 0, 9007199254740991 >>> 0, -9007199254740991 | 0,
              (2 ** 32 + 5) >>> 0, 1 << 33, 0xffffffff & 0xff00].join()"
        ),
        "4294967295,0,1,-1,-2147483648,2147483647,1,-1,0,2,0,0,-559939584,0,0,0,4294967295,1,5,2,65280"
    );
}
#[test]
fn remainder_matches_the_specification() {
    assert_eq!(
        eval(
            "const z = (v) => Object.is(v, -0) ? '-0' : String(v);
             [7 % 3, -7 % 3, 7 % -3, -7 % -3, -4 % 2, 4 % -2, 0 % 5, -0 % 5, 5 % 0, 0 % 0, 5.5 % 2, -5.5 % 2,
              5 % 2.5, 5 % Infinity, -5 % Infinity, Infinity % 5, NaN % 5, 5 % NaN, 2 ** 53 % 3, 2 ** 64 % 7,
              -(2 ** 63) % -1, 9007199254740991 % 10, 1e300 % 7, '7' % 3, 7n % 3n, 1 % 1e-7].map(z).join()"
        ),
        "1,-1,1,-1,-0,0,0,-0,NaN,NaN,1.5,-1.5,0,5,-5,NaN,NaN,NaN,2,2,-0,1,1,1,1,4.525188817411374e-17"
    );
}

#[test]
fn calls_pass_arguments_without_a_list_when_unused() {
    // Trop ou trop peu d'arguments, `arguments`, reste et `eval` direct.
    assert_eq!(
        eval(
            "function deux(a, b) { return [a, b].join('/'); }
             function tous() { return arguments.length; }
             function reste(a, ...r) { return a + ':' + r.join('+'); }
             function parEval(a) { return eval('arguments.length + a'); }
             const fleche = (a, b = 5) => a + b;
             function interne() { const f = () => arguments[1]; return f(); }
             let long = 'x'.repeat(300); long += 'y';
             [deux(1), deux(1, 2, 3), tous(1, 2, 3), reste(1, 2, 3), parEval(4, 0, 0), fleche(1), fleche(1, 2),
              interne(7, 8), deux(long, 1).length, typeof ((s) => s)(long)].join()"
        ),
        "1/,1/2,3,1:2+3,7,6,3,8,303,string"
    );
    // Une valeur qui ne sert pas n'est pas gardée, mais les effets restent.
    assert_eq!(
        eval(
            "(() => { let n = 0, journal = []; const o = { get v() { journal.push('lu'); return 1; }, set v(x) { journal.push('écrit ' + x); } };
               let i = 5; i++; i--; i++; for (let k = 0; k < 3; k++) n += k; o.v++; o.v += 2; let t = '3'; t++; let b = 1n; b++;
               let a; a = i++; const c = (i++, i);
               return [i, n, journal.join('|'), t, typeof t, b, a, c].join(); })()"
        ),
        "8,3,lu|écrit 2|lu|écrit 3,4,number,2,6,8"
    );
}

#[test]
fn local_updates_in_place_keep_their_semantics() {
    assert_eq!(
        eval(
            "(() => {
               let s = 1; s += (s = 10, 5);            // l'ancienne valeur est lue d'abord
               let t = 1; const g = () => { t = 100; return 2; }; t += g();
               let u = '5'; u++; let v = { valueOf() { return 7n; } }; v++;
               let w = { valueOf() { return 2; } }; w--; let x = 'a'; x += 1; x += x;
               function p(a) { a++; a += 2; return arguments[0] + ':' + a; }
               const lus = []; for (let i = 0; i < 3; i++) lus.push(() => i);
               let c = 0; try { const k = 1; k++; } catch (e) { c = e.name; }
               let d; try { z++; let z = 1; } catch (e) { d = e.name; }
               return [s, t, u, typeof u, v, typeof v, w, x, p(1), lus.map((f) => f()).join(''), c, d].join();
             })()"
        ),
        "6,3,6,number,8,bigint,1,a1a1,4:4,012,TypeError,ReferenceError"
    );
}

#[test]
fn host_weak_references_and_conditional_roots() {
    let mut vm = Vm::new();
    // Un objet sans référence est collecté ; sa référence faible le dit, même
    // quand un autre objet a repris son emplacement.
    let lost = vm.new_object();
    let weak = vm.downgrade(lost);
    assert_eq!(vm.upgrade(weak), Some(lost));
    vm.collect_garbage();
    assert_eq!(vm.upgrade(weak), None);
    let reused = vm.new_object();
    assert_eq!(reused, lost, "l'emplacement libéré est repris");
    assert_eq!(vm.upgrade(weak), None);
    assert_eq!(vm.upgrade(vm.downgrade(reused)), Some(reused));

    // Une référence depuis un script garde l'objet en vie.
    let kept = vm.new_object();
    let weak_kept = vm.downgrade(kept);
    let global = Value::Object(vm.global());
    vm.set(&global, "garde", Value::Object(kept))
        .expect("opération valide");
    vm.collect_garbage();
    assert_eq!(vm.upgrade(weak_kept), Some(kept));
    vm.eval("delete globalThis.garde")
        .expect("opération valide");
    vm.collect_garbage();
    assert_eq!(vm.upgrade(weak_kept), None);

    // Enveloppe de l'hôte : collectable telle quelle, gardée dès qu'un script
    // y range quelque chose, de nouveau collectable s'il le retire.
    let plain = vm.new_object();
    vm.set(&Value::Object(plain), "natif", Value::Number(1.0))
        .expect("opération valide");
    vm.root_while_modified(plain);
    let weak_plain = vm.downgrade(plain);
    let marked = vm.new_object();
    vm.root_while_modified(marked);
    let weak_marked = vm.downgrade(marked);
    vm.set(&global, "e", Value::Object(marked))
        .expect("opération valide");
    vm.eval("e.expando = { v: 42 }; delete globalThis.e")
        .expect("opération valide");
    vm.collect_garbage();
    assert_eq!(vm.upgrade(weak_plain), None);
    assert_eq!(vm.upgrade(weak_marked), Some(marked));
    let expando = vm
        .get(&Value::Object(marked), "expando")
        .expect("opération valide");
    assert_eq!(
        vm.get(&expando, "v").expect("opération valide"),
        Value::Number(42.0)
    );
    vm.set(&global, "e", Value::Object(marked))
        .expect("opération valide");
    vm.eval("delete e.expando; delete globalThis.e")
        .expect("opération valide");
    vm.collect_garbage();
    assert_eq!(vm.upgrade(weak_marked), None);

    // Prototype changé ou extension interdite : gardée aussi.
    for change in [
        "Object.setPrototypeOf(e, null)",
        "Object.preventExtensions(e)",
    ] {
        let wrapper = vm.new_object();
        vm.root_while_modified(wrapper);
        let weak = vm.downgrade(wrapper);
        vm.set(&global, "e", Value::Object(wrapper))
            .expect("opération valide");
        vm.eval(&format!("{change}; delete globalThis.e"))
            .expect("opération valide");
        vm.collect_garbage();
        assert_eq!(vm.upgrade(weak), Some(wrapper), "{change}");
    }
}

/// Code run by a direct `eval` can itself call `eval`: the inner one still
/// sees the variables of the functions around the outer call.
#[test]
fn nested_direct_eval_sees_the_enclosing_functions() {
    let run = "var f = function () {
                 var seven = function () { return 7; };
                 let three = 3;
                 return function (code) {
                   return (function (inner) { return eval(inner); })(code);
                 };
               }();";
    assert_eq!(
        eval(&format!(
            "{run} f(\"(function () {{ return eval('seven() + three'); }})()\")"
        )),
        "10"
    );
    assert_eq!(
        eval(&format!("{run} f(\"eval('eval(\\\\'seven()\\\\')')\")")),
        "7"
    );
}

/// A scope large enough to be searched through its name table resolves
/// names like a small one: the last declaration of a name wins.
#[test]
fn a_function_with_many_variables_resolves_its_names() {
    let declarations: String = (0..200).map(|i| format!("var v{i} = {i};")).collect();
    assert_eq!(
        eval(&format!(
            "(function () {{ {declarations} var v7 = 'again'; \
             function v9() {{}} var inner = () => v150 + v199; \
             return [v0, v7, typeof v9, inner(), eval('v42')].join(); }})()"
        )),
        "0,again,number,349,42"
    );
}

/// Code run by a direct `eval` inside a `with` statement resolves names
/// like the code around the call: the object hides the bindings declared
/// outside the statement, and yields to those declared inside it.
#[test]
fn direct_eval_inside_with_looks_in_the_object_first() {
    let run = |body: &str| {
        eval(&format!(
            "(function () {{ var v = 1; var o = {{ v: 100 }}; {body} }})()"
        ))
    };
    assert_eq!(run("with (o) { return eval('v'); }"), "100");
    assert_eq!(
        run("with (o) { eval('var v = 5'); } return [v, o.v].join();"),
        "1,5"
    );
    assert_eq!(run("with (o) { let v = 7; return eval('v'); }"), "7");
    assert_eq!(
        run("with ({}) { eval('var fresh = 4'); return [eval('v'), fresh].join(); }"),
        "1,4"
    );
}

#[test]
fn an_undetectable_object_reads_as_undefined() {
    let mut vm = Vm::new();
    let object = vm.new_object();
    vm.mark_undetectable(object);
    let global = vm.global();
    vm.define_hidden(global, "all", Value::Object(object));
    let mut shown = |source: &str| match vm.eval(source) {
        Ok(value) => vm.display(&value),
        Err(error) => format!("ERROR {error}"),
    };
    assert_eq!(
        shown(
            "[typeof all, !all, all ? 1 : 2, all && 1, all || 3, Boolean(all)].slice(0, 3).join()"
        ),
        "undefined,true,2"
    );
    assert_eq!(shown("all || 3"), "3");
    assert_eq!(shown("Boolean(all)"), "false");
    assert_eq!(
        shown("[all == null, undefined == all, all === undefined, all == 0, {} == null].join()"),
        "true,true,false,false,false"
    );
    // The operators that look for a missing value do find an object.
    assert_eq!(shown("(all ?? 3) === all"), "true");
    assert_eq!(shown("let n = 0; while (all) n++; if (all) n = 9; n"), "0");
}

/// The quick way of `instanceof` gives up on all that can run a script or
/// that answers for another object.
#[test]
fn instanceof_follows_what_scripts_change() {
    assert_eq!(
        eval(
            "function F() {} const f = new F(); const old = F.prototype;
             const before = f instanceof F; F.prototype = {}; const moved = f instanceof F;
             F.prototype = old; const back = f instanceof F;
             Object.setPrototypeOf(f, null); [before, moved, back, f instanceof F].join()"
        ),
        "true,false,true,false"
    );
    assert_eq!(
        eval(
            "class Even { static [Symbol.hasInstance](n) { return n % 2 === 0; } } class Two extends Even {}
             function G() {} const g = new G();
             Object.defineProperty(G, Symbol.hasInstance, { value: () => 0 });
             const asked = []; class K { static get [Symbol.hasInstance]() { asked.push(1); return undefined; } }
             [2 instanceof Even, 3 instanceof Even, 4 instanceof Two, g instanceof G,
              new K() instanceof K, asked.length].join()"
        ),
        "true,false,true,false,true,1"
    );
    assert_eq!(
        eval(
            "function F() {} const f = new F(); const B = F.bind(null);
             const seen = [];
             const P = new Proxy(F, { get(t, k, r) { seen.push(typeof k); return Reflect.get(t, k, r); } });
             const p = new Proxy({}, { getPrototypeOf() { seen.push('proto'); return F.prototype; } });
             [f instanceof B, f instanceof P, p instanceof F, Object.create(p) instanceof F, seen.join('-')].join()"
        ),
        "true,true,true,true,symbol-string-proto-proto"
    );
    assert_eq!(
        eval(
            "const fails = (code) => { try { return String(eval(code)); } catch (e) { return e.name; } };
             const arrow = () => {}; function N() {} N.prototype = 3; const o = {};
             ['o instanceof arrow', '1 instanceof arrow', 'o instanceof N', '1 instanceof N', 'o instanceof {}',
              'o instanceof 1', 'null instanceof Object', 'Object.create(null) instanceof Object',
              'Object instanceof Function', 'Function instanceof Object'].map(fails).join()"
        ),
        "TypeError,false,TypeError,false,TypeError,TypeError,false,false,true,true"
    );
    assert_eq!(
        eval(
            "function F() {} let deep = new F(); for (let i = 0; i < 300; i++) deep = Object.create(deep);
             let G = F; for (let i = 0; i < 300; i++) { const H = function () {}; Object.setPrototypeOf(H, G); G = H; }
             [deep instanceof F, deep instanceof G, new G() instanceof G].join()"
        ),
        "true,false,true"
    );
    assert_eq!(
        eval(
            "const own = Object.getOwnPropertyDescriptor(Function.prototype, Symbol.hasInstance);
             function F() {} Object.setPrototypeOf(F, { [Symbol.hasInstance]: () => 'yes' });
             [own.writable, own.configurable, 1 instanceof F].join()"
        ),
        "false,false,true"
    );
}

#[test]
fn a_collection_limited_to_a_call_keeps_what_older_objects_lead_to() {
    // Inside the callbacks of a native function, only what was made since the
    // call may be freed. Each object made here hangs on one older than the
    // call, changed in one of the ways a script has.
    let mut vm = Vm::new();
    let kept = vm
        .eval(
            "const made = (n) => ({ n, more: [n, { n }] });
             const holder = {}, list = [], map = new Map(), set = new Set();
             const symbol = Symbol(), bag = { inner: { deep: null } };
             class Cell { #value = null; set(v) { this.#value = v; } get() { return this.#value; } }
             const cell = new Cell();
             const [write, read] = (() => { let captured = null; return [(v) => { captured = v; }, () => captured]; })();
             function* pausing() { let held = null; while (true) { const next = yield held; if (next) held = next; } }
             const paused = pausing(); paused.next();
             const proto = Object.create(null);
             const turn = (i) => {
               holder['k' + i % 7] = made(i);
               list[i % 5] = made(i);
               map.set(i % 3, made(i));
               if (set.size < 4) set.add(made(i));
               bag.inner.deep = made(i);
               bag[symbol] = made(i);
               cell.set(made(i));
               write(made(i));
               paused.next(made(i));
               Object.setPrototypeOf(holder, Object.assign(Object.create(proto), { above: made(i) }));
               for (let j = 0; j < 40; j++) made(j);
             };
             const indices = Array.from({ length: 60 }, (_, i) => i);
             const ok = (o, n) => o.n === n && o.more[0] === n && o.more[1].n === n;
             const seen = [];
             [0].forEach(() => {
               for (let round = 0; round < 20; round++) {
                 indices.forEach((i) => [i].map(turn));
                 seen.push(
                   Object.keys(holder).every((k) => ok(holder[k], holder[k].n)) && ok(holder.above, 59),
                   list.every((o) => ok(o, o.n)), [...map.values()].every((o) => ok(o, o.n)),
                   [...set].every((o, at) => ok(o, at)), ok(bag.inner.deep, 59), ok(bag[symbol], 59),
                   ok(cell.get(), 59), ok(read(), 59), ok(paused.next(null).value, 59));
               }
             });
             seen.length + ' ' + seen.every(Boolean)",
        )
        .expect("a valid script");
    assert_eq!(vm.display(&kept), "180 true");
    assert!(vm.collections() > 3, "{} collections", vm.collections());
    assert!(vm.live_objects() < 200_000, "{} objects", vm.live_objects());
}

#[test]
fn names_taken_out_of_an_array_follow_its_iterator() {
    assert_eq!(
        eval(
            "const [a, , b, c] = [1, 2, 3]; let [d] = [[4]]; var [e] = [5, 6];
             const f = ([x, y]) => x + '-' + y;
             const hole = (() => { Array.prototype[1] = 'up'; const [, h] = [1, , 3]; delete Array.prototype[1]; return h; })();
             [a, b, c, d[0], e, f([7]), f('xy'), f(new Set([8, 9])), hole].join()"
        ),
        "1,3,,4,5,7-undefined,x-y,8-9,up"
    );
    assert_eq!(
        eval(
            "const log = [];
             const mine = [1, 2]; mine[Symbol.iterator] = function* () { try { yield 'own'; yield 2; } finally { log.push('closed'); } };
             const [a] = mine;
             const next = Object.getPrototypeOf([][Symbol.iterator]());
             const original = next.next;
             next.next = function () { log.push('next'); return original.call(this); };
             const [b, c] = [3, 4];
             next.next = original;
             const all = Array.prototype[Symbol.iterator];
             Array.prototype[Symbol.iterator] = function* () { yield 'all'; };
             const [d, e] = [5, 6];
             Array.prototype[Symbol.iterator] = all;
             class Sub extends Array { *[Symbol.iterator]() { yield 'sub'; } }
             const [f] = Sub.of(1);
             let failed = '';
             try { const [g] = {}; } catch (error) { failed = error.name; }
             try { const [g] = null; } catch (error) { failed += error.name; }
             [a, b, c, d, e, f, failed, log].join()"
        ),
        "own,3,4,all,,sub,TypeErrorTypeError,closed,next,next"
    );
    // A name used before its element is read, and one captured.
    assert_eq!(
        eval(
            "let out = []; try { const [x] = [x]; } catch (e) { out.push(e.name); }
             const fs = []; for (const [i, j] of [[1, 2], [3, 4]]) fs.push(() => i + j);
             out.push(fs.map((f) => f())); out.join()"
        ),
        "ReferenceError,3,7"
    );
}

#[test]
fn properties_written_by_name_meet_what_stands_in_the_way() {
    assert_eq!(
        eval(
            "'use strict'; const log = [];
             const fails = (f) => { try { f(); log.push('no'); } catch (e) { log.push(e.name); } };
             const key = 'k';
             const withSetter = { set k(v) { log.push('set' + v); } };
             Object.create(withSetter)[key] = 1; withSetter.k = 2;
             fails(() => { Object.create(Object.freeze({ k: 1 }))[key] = 1; });
             fails(() => { Object.freeze({})[key] = 1; });
             fails(() => { Object.freeze({ k: 1 }).k = 2; });
             fails(() => { ({ get k() { return 1; } }).k = 2; });
             const proxied = Object.create(new Proxy({}, { set(t, k, v) { log.push('trap' + String(k) + v); return true; } }));
             proxied[key] = 3;
             const plain = Object.create({ k: 'under' }); plain[key] = 4; log.push(plain.k, Object.keys(plain).length);
             const o = {}; o['__proto__'] = { inherited: 5 }; log.push(o.inherited, Object.keys(o).length);
             const list = [1, 2]; list['0'] = 6; list[1] = 7; list['length'] = 1; log.push(list.join('+'), list[key]);
             const same = {}; same.b = 1; same[2] = 1; same.a = 1; same[1] = 1; log.push(Object.keys(same).join(''));
             log.join()"
        ),
        "set1,set2,TypeError,TypeError,TypeError,TypeError,trapk3,4,1,5,0,6,,12ba"
    );
}

#[test]
fn entries_and_copies_of_ordinary_objects() {
    assert_eq!(
        eval(
            "const o = { b: 1, 3: 2, a: 3, 1: 4 }; Object.defineProperty(o, 'hidden', { value: 5 });
             const text = (x) => JSON.stringify(x);
             const log = [text(Object.entries(o)), text(Object.values(o)), text({ ...o, c: 1 }),
               text(Object.assign({ a: 0, z: 0 }, o)), text(Object.fromEntries(Object.entries(o)))];
             const seen = [];
             const reader = { get x() { seen.push('get'); delete this.y; return 1; }, y: 2 };
             log.push(text(Object.entries(reader)), seen.join());
             const target = { set b(v) { seen.push('b' + v); } };
             Object.assign(target, o); log.push(seen.join(), text(Object.keys(target)));
             try { Object.assign(Object.freeze({}), o); } catch (e) { log.push(e.name); }
             const own = Object.fromEntries([['__proto__', 1], ['k', 1], ['k', 2], [1, 2], 'xy'.split('')]);
             log.push(Object.keys(own).join(), own.k);
             const s = Symbol('s'); log.push(Object.assign({}, { [s]: 7 })[s], { ...{ [s]: 8 } }[s]);
             log.join('|')"
        ),
        concat!(
            r#"[["1",4],["3",2],["b",1],["a",3]]|[4,2,1,3]|{"1":4,"3":2,"b":1,"a":3,"c":1}|"#,
            r#"{"1":4,"3":2,"a":3,"z":0,"b":1}|{"1":4,"3":2,"b":1,"a":3}|[["x",1]]|get|"#,
            r#"get,b1|["1","3","b","a"]|TypeError|1,__proto__,k,x|2|7|8"#
        )
    );
}

#[test]
fn an_arrow_function_reads_what_surrounds_it_at_any_depth() {
    assert_eq!(
        eval(
            r#"
        class Base { name() { return 'base'; } }
        class Point extends Base {
            field = (() => () => typeof this)()();
            constructor() {
                const early = () => () => this;
                const done = (() => () => super())();
                done();
                this.same = early()() === this;
            }
            name() { return (() => () => super.name() + this.field)()(); }
        }
        function target() { return (() => () => new.target === target)()(); }
        function evaluated() { return (() => () => eval('this.x'))()(); }
        function loose() { return [1].map(n => n + this.x).concat([2].map(n => typeof n))  }
        const p = new Point();
        [p.same, p.name(), !!new (function () { this.t = target(); })().t,
            evaluated.call({ x: 5 }), loose.call({ x: 2 }),
            (() => typeof this).call(3), Reflect.construct(function () {
                this.ok = (() => () => new.target === Date)()();
            }, [], Date).ok].join('|')
        "#
        ),
        "true|baseobject|false|5|3,number|object|true"
    );
}

#[test]
fn an_object_takes_no_more_room_than_expected() {
    // A page has up to a million of them.
    assert!(size_of::<crate::heap::Object>() <= 80);
    assert!(size_of::<crate::heap::Property>() <= 24);
    assert!(size_of::<Value>() <= 16);
    assert!(size_of::<Option<crate::heap::Object>>() <= 80);
}

#[test]
fn a_script_keeps_what_older_objects_lead_to() {
    let mut vm = Vm::new();
    let result = vm
        .eval(
            "const kept = []; for (let i = 0; i < 30000; i++) kept.push({ i, next: null });
             const calls = []; const byKey = new Map();
             for (let i = 0; i < 200000; i++) {
               const made = { i, list: [{ i }] };
               if (i % 7 === 0) {
                 kept[i % 30000].next = made;
                 byKey.set(i % 30000, { made });
                 const last = { i }; calls[i % 1000] = () => last.i;
               }
             }
             let wrong = 0;
             for (const { i, next } of kept)
               if (next && (next.i % 30000 !== i || next.list[0].i !== next.i
                 || byKey.get(i).made !== next)) wrong++;
             calls.forEach((call, i) => { if (call() % 1000 !== i) wrong++; });
             wrong + ' ' + kept.filter((o) => o.next).length",
        )
        .expect("the script runs");
    assert!(vm.collections() > 5, "{} collections", vm.collections());
    assert_eq!(vm.display(&result), "0 28572");
}

#[test]
fn a_large_heap_does_not_keep_as_much_garbage_as_objects() {
    let mut vm = Vm::new();
    vm.eval(
        "const kept = []; for (let i = 0; i < 150000; i++) kept.push({});
         for (let i = 0; i < 200000; i++) ({});",
    )
    .expect("the script runs");
    let live = vm.live_objects();
    assert!((150_000..240_000).contains(&live), "{live} objects");
}

/// Functions of every form that read what is around them, as `name: call`.
const FUNCTIONS: &str = "
    'use strict';
    globalThis.top = 1;
    let script = 2;
    class Base { greet() { return 'base'; } get size() { return 7; } static make() { return 's'; } }
    const calls = (function (a, { b }, ...c) {
        let n = 0;
        const fixed = 'k';
        var self = function named(x) { return x ? named(x - 1) + 1 : typeof named; };
        function declared(x = n, [y] = [fixed]) { return x + y + a + b + c.length; }
        class Derived extends Base {
            #secret = 5;
            static #count = 3;
            field = () => this.#secret + n;
            constructor() { super(); this.inside = () => new.target.name + this.#secret; }
            greet() { return super.greet() + this.#secret; }
            get size() { return super.size + 1; }
            set size(value) { this.#secret = value; }
            static make() { return super.make() + Derived.#count; }
            async later() { return super.greet(); }
            *each() { yield this.#secret; yield* [n, fixed]; }
            #hidden() { return 'h' + n; }
            reveal() { return this.#hidden() + (#secret in this); }
            ['com' + 'puted']() { return 'c' + n; }
        }
        const object = {
            get accessor() { return n; }, set accessor(value) { n = value; },
            method(x) { return super.toString === Object.prototype.toString && arguments.length; },
            'quoted name'() { return 'q'; }, 12() { return 12; }, __proto__: Base.prototype,
        };
        const d = new Derived();
        const loops = [];
        for (let i = 0; i < 3; i++) loops.push(() => i++ + n);
        return {
            count: () => ++n, named: () => self(3), declared: () => declared(), field: d.field,
            inside: d.inside, greet: () => d.greet(), size: () => { d.size = d.size; return d.size; },
            make: () => Derived.make(), each: () => [...d.each()].join(), reveal: () => d.reveal(),
            computed: () => d.computed(), accessor: () => (object.accessor += 2, object.accessor),
            method: () => object.method(1, 2), quoted: () => object['quoted name']() + object[12](),
            loops: () => loops.map(f => f()).join(), args: function () { return (() => arguments.length)(); },
            regexp: () => /a\\/(b)/.exec('xa/b')[1], template: () => `${n}\\u00e9`,
            constant: () => { try { fixed = 1; } catch (error) { return error.name; } },
            globals: () => top + script, dead: () => { try { return late; } catch (error) { return error.name; } },
            tagged: () => { const t = s => s; const g = () => t`x`; return g() === g(); },
            text: () => declared.toString().length + '' + (() => 1),
            nested: () => (x => y => x + y + n)(1)(2), chain: () => d?.missing?.() ?? [1, ...'ab'].length,
            error: () => { try { null.x; } catch { return 'caught'; } finally { n++; } },
            label: () => { out: for (const x of [1, 2]) for (;;) { if (x > 1) break out; continue out; } return 'l'; },
        };
        let late;
    })(1, { b: 2 }, 3, 4);
    globalThis.all = () => Object.keys(calls).map(key => key + '=' + calls[key](1, 2)).join(' ');
";

#[test]
fn a_function_whose_code_was_given_back_runs_the_same() {
    let run = |drop: bool| {
        let mut vm = Vm::new();
        vm.heap.period = std::time::Duration::ZERO;
        vm.eval(FUNCTIONS).expect("the script runs");
        let mut said = Vec::new();
        for _ in 0..3 {
            if drop {
                // Longer each time: a function called after all stays longer.
                (0..40).for_each(|_| vm.collect(false));
            }
            let value = vm.eval("all()").expect("the functions run");
            said.push(vm.display(&value));
        }
        (said, vm.compiled_again)
    };
    let (kept, first) = run(false);
    let (dropped, again) = run(true);
    let expected = "count=1 named=function111 declared=1k122 field=6 inside=Derived5 greet=base5 \
         size=8 make=s3 each=8,1,k reveal=h1true computed=c1 accessor=3 \
         method=2 quoted=q12 loops=3,4,5 args=2 regexp=b template=3é constant=TypeError \
         globals=3 dead=ReferenceError tagged=true text=76() \
         => 1 nested=6 chain=3 error=caught label=l";
    assert_eq!(kept.first().map(String::as_str), Some(expected));
    assert_eq!(kept, dropped);
    assert_eq!(first, 0);
    assert!(again > 50, "{again} functions compiled again");
}

#[test]
fn closures_of_one_function_share_the_code_compiled_again() {
    let mut vm = Vm::new();
    vm.heap.period = std::time::Duration::ZERO;
    vm.eval(
        "var made = []; for (let i = 0; i < 10; i++) made.push(() => i);
         async function wait() { await 1; seen = made.length; }
         function* walk() { yield* made.map(f => f()); }
         var seen;",
    )
    .expect("the script runs");
    (0..4).for_each(|_| vm.collect(false));
    vm.compiled_again = 0;
    let sum = vm
        .eval("wait(); [...walk()].join()")
        .expect("the functions run");
    assert_eq!(vm.display(&sum), "0,1,2,3,4,5,6,7,8,9");
    // `walk`, `wait` and the one made ten times; `f => f()` came with `walk`.
    assert_eq!(vm.compiled_again, 3);
}
