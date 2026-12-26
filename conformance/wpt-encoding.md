# Web Platform Tests

Produced by `cargo run --release -p rutilium-wpt -- --publier encoding`, on the
`web-platform-tests/wpt` suite placed in `vendor/wpt`. Only the `testharness.js` tests
meant for a window are run; a file is "fully passing" when the harness
completes and all its subtests pass.

**Subtests passed: 88371 / 247547 (35.7%)** — fully passing files: 44 / 153 (28.8%).

The subtest rate overestimates conformance: a file that crashes or that the harness
gives up on reports no subtest, so it makes none fail. The file rate is the more
honest of the two.

| Directory | Files passing | Subtests passed |
|---|---:|---:|
| `encoding` | 19 / 36 | 11516 / 12009 (95.9%) |
| `encoding/legacy-mb-japanese/euc-jp` | 1 / 14 | 11 / 36441 (0.0%) |
| `encoding/legacy-mb-japanese/iso-2022-jp` | 3 / 13 | 14666 / 43642 (33.6%) |
| `encoding/legacy-mb-japanese/shift_jis` | 9 / 24 | 59154 / 132551 (44.6%) |
| `encoding/legacy-mb-korean/euc-kr` | 1 / 26 | 8 / 6246 (0.1%) |
| `encoding/legacy-mb-schinese/gb18030` | 1 / 2 | 276 / 529 (52.2%) |
| `encoding/legacy-mb-schinese/gbk` | 1 / 2 | 83 / 131 (63.4%) |
| `encoding/legacy-mb-tchinese/big5` | 3 / 23 | 2603 / 15874 (16.4%) |
| `encoding/streams` | 6 / 13 | 54 / 124 (43.5%) |

## Files not fully passing

| File | Subtests | Cause |
|---|---:|---|
| `encoding/big5-encoder.html` | 1 / 13 |  |
| `encoding/encodeInto-tail-unmodified.any.js` | 1 / 1 | harness: harness timeout exceeded |
| `encoding/encodeInto.any.js` | 43 / 111 |  |
| `encoding/idlharness.any.js` | 0 / 1 |  |
| `encoding/iso-2022-jp-encoder.html` | 1 / 12 |  |
| `encoding/json-document-utf8.html` | 0 / 5 |  |
| `encoding/legacy-mb-japanese/euc-jp/eucjp-decode-cseucpkdfmtjapanese.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-japanese/euc-jp/eucjp-decode-x-euc-jp.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-japanese/euc-jp/eucjp-decode.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-japanese/euc-jp/eucjp-encode-form-cseucpkdfmtjapanese.html` | 0 / 7392 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/euc-jp/eucjp-encode-form-errors-han.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-japanese/euc-jp/eucjp-encode-form-errors-hangul.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-japanese/euc-jp/eucjp-encode-form-errors-misc.html` | 0 / 3431 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/euc-jp/eucjp-encode-form-x-euc-jp.html` | 0 / 7392 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/euc-jp/eucjp-encode-form.html` | 0 / 7392 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/euc-jp/eucjp-encode-href-errors-han.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-japanese/euc-jp/eucjp-encode-href-errors-hangul.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-japanese/euc-jp/eucjp-encode-href-errors-misc.html` | 0 / 3431 |  |
| `encoding/legacy-mb-japanese/euc-jp/eucjp-encode-href.html` | 0 / 7392 |  |
| `encoding/legacy-mb-japanese/iso-2022-jp/iso2022jp-encode-form-csiso2022jp.html` | 0 / 7329 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/iso-2022-jp/iso2022jp-encode-form-errors-han.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-japanese/iso-2022-jp/iso2022jp-encode-form-errors-hangul.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-japanese/iso-2022-jp/iso2022jp-encode-form-errors-misc.html` | 0 / 3431 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/iso-2022-jp/iso2022jp-encode-form-errors-stateful.html` | 0 / 1 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/iso-2022-jp/iso2022jp-encode-form.html` | 0 / 7392 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/iso-2022-jp/iso2022jp-encode-href-errors-han.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-japanese/iso-2022-jp/iso2022jp-encode-href-errors-hangul.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-japanese/iso-2022-jp/iso2022jp-encode-href-errors-misc.html` | 0 / 3431 |  |
| `encoding/legacy-mb-japanese/iso-2022-jp/iso2022jp-encode-href.html` | 0 / 7392 |  |
| `encoding/legacy-mb-japanese/shift_jis/sjis-encode-form-csshiftjis.html` | 0 / 7393 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/shift_jis/sjis-encode-form-errors-han.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-japanese/shift_jis/sjis-encode-form-errors-hangul.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-japanese/shift_jis/sjis-encode-form-errors-misc.html` | 0 / 3430 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/shift_jis/sjis-encode-form-ms932.html` | 0 / 7393 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/shift_jis/sjis-encode-form-ms_kanji.html` | 0 / 7393 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/shift_jis/sjis-encode-form-shift-jis.html` | 0 / 7393 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/shift_jis/sjis-encode-form-sjis.html` | 0 / 7393 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/shift_jis/sjis-encode-form-windows-31j.html` | 0 / 7393 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/shift_jis/sjis-encode-form-x-sjis.html` | 0 / 7393 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/shift_jis/sjis-encode-form.html` | 0 / 7393 | harness: harness timeout exceeded |
| `encoding/legacy-mb-japanese/shift_jis/sjis-encode-href-errors-han.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-japanese/shift_jis/sjis-encode-href-errors-hangul.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-japanese/shift_jis/sjis-encode-href-errors-misc.html` | 0 / 3430 |  |
| `encoding/legacy-mb-japanese/shift_jis/sjis-encode-href.html` | 0 / 7393 |  |
| `encoding/legacy-mb-korean/euc-kr/euckr-decode-cseuckr.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-decode-csksc56011987.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-decode-iso-ir-149.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-decode-korean.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-decode-ks_c_5601-1987.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-decode-ks_c_5601-1989.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-decode-ksc5601.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-decode-ksc_5601.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-decode-windows-949.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-decode.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-encode-form-cseuckr.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-encode-form-csksc56011987.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-encode-form-errors-han.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-encode-form-errors-misc.html` | 0 / 3119 | harness: harness timeout exceeded |
| `encoding/legacy-mb-korean/euc-kr/euckr-encode-form-iso-ir-149.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-encode-form-korean.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-encode-form-ks_c_5601-1987.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-encode-form-ks_c_5601-1989.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-encode-form-ksc5601.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-encode-form-ksc_5601.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-encode-form-windows-949.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-encode-form.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-encode-href-errors-han.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-korean/euc-kr/euckr-encode-href-errors-misc.html` | 0 / 3119 |  |
| `encoding/legacy-mb-korean/euc-kr/euckr-encode-href.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-schinese/gb18030/gb18030-encoder.html` | 1 / 254 |  |
| `encoding/legacy-mb-schinese/gbk/gbk-encoder.html` | 1 / 49 |  |
| `encoding/legacy-mb-tchinese/big5/big5-decode-big5-hkscs.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-decode-cn-big5.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-decode-csbig5.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-decode-x-x-big5.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-decode.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-encode-form-big5-hkscs.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-encode-form-cn-big5.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-encode-form-csbig5.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-encode-form-errors-extBa.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-encode-form-errors-extBb.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-encode-form-errors-han.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-encode-form-errors-hangul.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-encode-form-errors-misc.html` | 0 / 3436 | harness: harness timeout exceeded |
| `encoding/legacy-mb-tchinese/big5/big5-encode-form-errors-pua.html` | 0 / 6399 | harness: harness timeout exceeded |
| `encoding/legacy-mb-tchinese/big5/big5-encode-form-x-x-big5.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-encode-form.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-encode-href-errors-han.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-encode-href-errors-hangul.html` | 0 / 0 | the harness did not finish |
| `encoding/legacy-mb-tchinese/big5/big5-encode-href-errors-misc.html` | 0 / 3436 |  |
| `encoding/legacy-mb-tchinese/big5/big5-encode-href.html` | 0 / 0 | the harness did not finish |
| `encoding/replacement-encodings.any.js` | 0 / 12 |  |
| `encoding/single-byte-decoder-iframe.window.js` | 0 / 168 |  |
| `encoding/single-byte-decoder.any.js` | 168 / 336 | harness: harness timeout exceeded |
| `encoding/sniffing.html` | 0 / 1 |  |
| `encoding/streams/backpressure.any.js` | 0 / 4 |  |
| `encoding/streams/decode-attributes.any.js` | 8 / 28 |  |
| `encoding/streams/decode-bad-chunks.any.js` | 0 / 5 | harness: harness timeout exceeded |
| `encoding/streams/decode-non-utf8.any.js` | 4 / 26 | harness: Unhandled rejection: TextDecoder : suite d'octets invalide en UTF-16BE |
| `encoding/streams/encode-bad-chunks.any.js` | 0 / 6 | harness: harness timeout exceeded |
| `encoding/streams/encode-utf8.any.js` | 6 / 19 |  |
| `encoding/streams/realms.window.js` | 0 / 0 | harness: harness timeout exceeded |
| `encoding/textdecoder-arguments.any.js` | 3 / 4 |  |
| `encoding/textdecoder-copy.any.js` | 1 / 2 |  |
| `encoding/textdecoder-mistakes.any.js` | 106 / 108 |  |
| `encoding/textdecoder-streaming.any.js` | 16 / 32 |  |
| `encoding/unsupported-encodings.any.js` | 0 / 14 |  |
| `encoding/utf-32-from-win1252.html` | 0 / 8 |  |
| `encoding/utf-32.html` | 3 / 8 |  |
