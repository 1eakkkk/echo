//! 确定性 JSON、SHA-256 和设备身份。

use rand_core::{OsRng, RngCore};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

/// 与 `serde_json` 的 Map 无关的递归键排序序列化（对象键按字节序升序）。
///
/// 同步槽的校验和、发布指纹都依赖同一份数据得到完全一致的字节，
/// 因此在写入任何 JSON 前都经过这里。
pub fn canonical_string(value: &Value) -> String {
    let mut out = String::new();
    write_canonical(value, &mut out);
    out
}

fn write_canonical(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(n) => {
            let _ = write!(out, "{n}");
        }
        Value::String(s) => {
            // serde_json 的字符串转义是确定的。
            out.push_str(&serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into()));
        }
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_unstable();
            out.push('{');
            for (i, key) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(
                    &serde_json::to_string(key.as_str()).unwrap_or_else(|_| "\"\"".into()),
                );
                out.push(':');
                if let Some(v) = map.get(key.as_str()) {
                    write_canonical(v, out);
                } else {
                    out.push_str("null");
                }
            }
            out.push('}');
        }
    }
}

/// 值相等（按键排序后比较，避免对象字段顺序影响）。
pub fn same_json(a: &Value, b: &Value) -> bool {
    a == b
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(out, "{b:02x}");
    }
    out
}

pub fn json_sha256(value: &Value) -> String {
    sha256_hex(canonical_string(value).as_bytes())
}

/// 设备身份和授权请求共用 128 位系统随机数。
pub fn new_id() -> String {
    let mut bytes = [0; 16];
    OsRng.fill_bytes(&mut bytes);
    format!("{:032x}", u128::from_le_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn canonical_sorts_nested_keys() {
        let a = json!({"b": 1, "a": {"z": true, "c": [1, {"y": "x", "d": null}]}});
        let b = json!({"a": {"c": [1, {"d": null, "y": "x"}], "z": true}, "b": 1});
        assert_eq!(canonical_string(&a), canonical_string(&b));
        assert_eq!(
            canonical_string(&a),
            r#"{"a":{"c":[1,{"d":null,"y":"x"}],"z":true},"b":1}"#
        );
        assert_ne!(json_sha256(&a), json_sha256(&json!({})));
    }

    #[test]
    fn ids_are_32_hex_and_unique() {
        let a = new_id();
        let b = new_id();
        assert_eq!(a.len(), 32);
        assert!(
            a.bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_ne!(a, b);
    }

    #[test]
    fn sha256_matches_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
