//! Bytes and text, for the scripts of the engine: `TextEncoder`,
//! `TextDecoder`, `btoa`, `atob`, and the bodies that the network, the sockets
//! and the canvases exchange with them. A page converts megabytes this way: one
//! character at a time in JavaScript, that took seconds.
//!
//! A "binary string" holds one character, of code 0 to 255, per byte.

use anatase::{JsResult, Value, Vm};

use super::arg;

/// `bytesToText(bytes)`: binary string of an `ArrayBuffer` or of the part of
/// one that a view shows; `null` for any other value.
pub(super) fn bytes_to_text(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    Ok(vm
        .buffer_bytes(&arg(args, 0))
        .map_or(Value::Null, |bytes| Value::string(&binary_text(&bytes))))
}

/// `textToBytes(text)`: new `Uint8Array` of a binary string. Only the low byte
/// of a character is kept.
pub(super) fn text_to_bytes(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let text = vm.to_string(&arg(args, 0))?;
    let bytes: Vec<u8> = if text.is_ascii() {
        text.as_bytes().to_vec()
    } else {
        text.encode_utf16()
            .map(|unit| unit.to_le_bytes()[0])
            .collect()
    };
    vm.new_uint8_array(&bytes)
}

/// `utf8Bytes(text)`: new `Uint8Array` of the text in UTF-8.
pub(super) fn utf8_bytes(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let text = vm.to_string(&arg(args, 0))?;
    vm.new_uint8_array(text.as_bytes())
}

/// `base64Encode(binary)`, or `null` if a character is not a byte.
pub(super) fn base64_encode(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let text = vm.to_string(&arg(args, 0))?;
    let bytes: Result<Vec<u8>, _> = text.chars().map(|c| u8::try_from(u32::from(c))).collect();
    Ok(bytes.map_or(Value::Null, |bytes| Value::string(&to_base64(&bytes))))
}

/// `base64Decode(text)` as a binary string, or `null` if the text is not valid.
pub(super) fn base64_decode(vm: &mut Vm, _this: &Value, args: &[Value]) -> JsResult {
    let text = vm.to_string(&arg(args, 0))?;
    Ok(from_base64(&text).map_or(Value::Null, |bytes| Value::string(&binary_text(&bytes))))
}

fn binary_text(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn to_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let byte = |i: usize| chunk.get(i).copied().map_or(0, usize::from);
        let group = byte(0) << 16 | byte(1) << 8 | byte(2);
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                char::from(ALPHABET[group >> (18 - 6 * i) & 63])
            } else {
                '='
            });
        }
    }
    out
}

/// "Forgiving-base64 decode" (Infra Standard §8).
fn from_base64(text: &str) -> Option<Vec<u8>> {
    let mut digits: Vec<u8> = text
        .bytes()
        .filter(|b| !matches!(b, b'\t' | b'\n' | 0x0c | b'\r' | b' '))
        .collect();
    if digits.len().is_multiple_of(4) {
        for _ in 0..2 {
            if digits.last() == Some(&b'=') {
                digits.pop();
            }
        }
    }
    if digits.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(digits.len() / 4 * 3 + 2);
    let (mut buffer, mut bits) = (0u32, 0u32);
    for digit in digits {
        let value = match digit {
            b'A'..=b'Z' => digit - b'A',
            b'a'..=b'z' => digit - b'a' + 26,
            b'0'..=b'9' => digit - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6 | u32::from(value)) & 0xffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits).to_le_bytes()[0]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_follows_the_standard() {
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
        ] {
            assert_eq!(to_base64(plain.as_bytes()), coded);
            assert_eq!(from_base64(coded).as_deref(), Some(plain.as_bytes()));
        }
        assert_eq!(to_base64(&[0xfb, 0xff, 0xfe]), "+//+");
        assert_eq!(from_base64(" Zm\n8 ").as_deref(), Some(&b"fo"[..]));
        // The bits left over are dropped.
        assert_eq!(from_base64("Zh").as_deref(), Some(&b"f"[..]));
        for wrong in ["Z", "Zg=", "Zg===", "=", "Zm9v=", "Zm-v", "é"] {
            assert_eq!(from_base64(wrong), None, "{wrong}");
        }
    }
}
