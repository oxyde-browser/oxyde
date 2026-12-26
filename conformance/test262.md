# Résultats test262

Suite [tc39/test262](https://github.com/tc39/test262), révision `102924a26277`, dossiers `language`, `built-ins` et `annexB`. Généré par `cargo run -p anatase-test262 --release -- --publier`.

Un test n'est réussi que s'il passe dans tous ses modes (strict et non strict). Aucun test n'est écarté : ceux qui demandent une fonctionnalité absente échouent.

**Total : 48501 réussis sur 48795 (99.4 %).**

| Dossier | Tests | Réussis | Taux |
|---|---:|---:|---:|
| `annexB/built-ins` | 241 | 232 | 96.3 % |
| `annexB/language` | 845 | 827 | 97.9 % |
| `built-ins/AbstractModuleSource` | 8 | 0 | 0.0 % |
| `built-ins/AggregateError` | 25 | 25 | 100.0 % |
| `built-ins/Array` | 3083 | 3058 | 99.2 % |
| `built-ins/ArrayBuffer` | 221 | 221 | 100.0 % |
| `built-ins/ArrayIteratorPrototype` | 27 | 27 | 100.0 % |
| `built-ins/AsyncDisposableStack` | 104 | 104 | 100.0 % |
| `built-ins/AsyncFromSyncIteratorPrototype` | 38 | 34 | 89.5 % |
| `built-ins/AsyncFunction` | 18 | 18 | 100.0 % |
| `built-ins/AsyncGeneratorFunction` | 23 | 22 | 95.7 % |
| `built-ins/AsyncGeneratorPrototype` | 48 | 45 | 93.8 % |
| `built-ins/AsyncIteratorPrototype` | 13 | 13 | 100.0 % |
| `built-ins/Atomics` | 389 | 389 | 100.0 % |
| `built-ins/BigInt` | 77 | 77 | 100.0 % |
| `built-ins/Boolean` | 51 | 51 | 100.0 % |
| `built-ins/DataView` | 560 | 560 | 100.0 % |
| `built-ins/Date` | 610 | 610 | 100.0 % |
| `built-ins/DisposableStack` | 93 | 93 | 100.0 % |
| `built-ins/Error` | 93 | 93 | 100.0 % |
| `built-ins/FinalizationRegistry` | 47 | 47 | 100.0 % |
| `built-ins/Function` | 509 | 505 | 99.2 % |
| `built-ins/GeneratorFunction` | 23 | 22 | 95.7 % |
| `built-ins/GeneratorPrototype` | 61 | 61 | 100.0 % |
| `built-ins/Infinity` | 6 | 6 | 100.0 % |
| `built-ins/Iterator` | 684 | 681 | 99.6 % |
| `built-ins/JSON` | 166 | 165 | 99.4 % |
| `built-ins/Map` | 204 | 204 | 100.0 % |
| `built-ins/MapIteratorPrototype` | 11 | 11 | 100.0 % |
| `built-ins/Math` | 327 | 327 | 100.0 % |
| `built-ins/NaN` | 6 | 6 | 100.0 % |
| `built-ins/NativeErrors` | 94 | 94 | 100.0 % |
| `built-ins/Number` | 340 | 340 | 100.0 % |
| `built-ins/Object` | 3411 | 3401 | 99.7 % |
| `built-ins/Promise` | 732 | 732 | 100.0 % |
| `built-ins/Proxy` | 311 | 310 | 99.7 % |
| `built-ins/Reflect` | 153 | 153 | 100.0 % |
| `built-ins/RegExp` | 1879 | 1773 | 94.4 % |
| `built-ins/RegExpStringIteratorPrototype` | 17 | 17 | 100.0 % |
| `built-ins/Set` | 383 | 383 | 100.0 % |
| `built-ins/SetIteratorPrototype` | 11 | 11 | 100.0 % |
| `built-ins/ShadowRealm` | 64 | 64 | 100.0 % |
| `built-ins/SharedArrayBuffer` | 104 | 104 | 100.0 % |
| `built-ins/String` | 1223 | 1218 | 99.6 % |
| `built-ins/StringIteratorPrototype` | 7 | 6 | 85.7 % |
| `built-ins/SuppressedError` | 22 | 22 | 100.0 % |
| `built-ins/Symbol` | 98 | 98 | 100.0 % |
| `built-ins/Temporal` | 4614 | 4614 | 100.0 % |
| `built-ins/ThrowTypeError` | 14 | 14 | 100.0 % |
| `built-ins/TypedArray` | 1453 | 1453 | 100.0 % |
| `built-ins/TypedArrayConstructors` | 738 | 738 | 100.0 % |
| `built-ins/Uint8Array` | 70 | 70 | 100.0 % |
| `built-ins/WeakMap` | 141 | 141 | 100.0 % |
| `built-ins/WeakRef` | 29 | 29 | 100.0 % |
| `built-ins/WeakSet` | 85 | 85 | 100.0 % |
| `built-ins/decodeURI` | 55 | 54 | 98.2 % |
| `built-ins/decodeURIComponent` | 56 | 55 | 98.2 % |
| `built-ins/encodeURI` | 31 | 26 | 83.9 % |
| `built-ins/encodeURIComponent` | 31 | 26 | 83.9 % |
| `built-ins/eval` | 10 | 10 | 100.0 % |
| `built-ins/global` | 29 | 29 | 100.0 % |
| `built-ins/isFinite` | 15 | 15 | 100.0 % |
| `built-ins/isNaN` | 15 | 15 | 100.0 % |
| `built-ins/parseFloat` | 54 | 54 | 100.0 % |
| `built-ins/parseInt` | 55 | 55 | 100.0 % |
| `built-ins/undefined` | 8 | 8 | 100.0 % |
| `language/arguments-object` | 263 | 263 | 100.0 % |
| `language/asi` | 102 | 102 | 100.0 % |
| `language/block-scope` | 145 | 145 | 100.0 % |
| `language/comments` | 52 | 52 | 100.0 % |
| `language/computed-property-names` | 48 | 48 | 100.0 % |
| `language/destructuring` | 19 | 18 | 94.7 % |
| `language/directive-prologue` | 62 | 62 | 100.0 % |
| `language/eval-code` | 347 | 344 | 99.1 % |
| `language/export` | 3 | 3 | 100.0 % |
| `language/expressions` | 11156 | 11124 | 99.7 % |
| `language/function-code` | 217 | 217 | 100.0 % |
| `language/future-reserved-words` | 55 | 55 | 100.0 % |
| `language/global-code` | 42 | 42 | 100.0 % |
| `language/identifier-resolution` | 14 | 13 | 92.9 % |
| `language/identifiers` | 268 | 268 | 100.0 % |
| `language/import` | 129 | 123 | 95.3 % |
| `language/keywords` | 25 | 25 | 100.0 % |
| `language/line-terminators` | 41 | 41 | 100.0 % |
| `language/literals` | 536 | 536 | 100.0 % |
| `language/module-code` | 599 | 594 | 99.2 % |
| `language/punctuators` | 11 | 11 | 100.0 % |
| `language/reserved-words` | 27 | 27 | 100.0 % |
| `language/rest-parameters` | 11 | 11 | 100.0 % |
| `language/source-text` | 1 | 1 | 100.0 % |
| `language/statementList` | 80 | 80 | 100.0 % |
| `language/statements` | 9399 | 9365 | 99.6 % |
| `language/types` | 113 | 113 | 100.0 % |
| `language/white-space` | 67 | 67 | 100.0 % |
