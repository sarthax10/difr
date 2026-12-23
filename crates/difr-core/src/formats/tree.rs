use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use serde_yaml_ng::Value as Yaml;

use crate::align::{Pair, align};
use crate::{Error, Format, Input};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TreeChange {
    /// Location in the new file, or in the old one for removals.
    pub path: String,
    #[serde(flatten)]
    pub kind: TreeChangeKind,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TreeChangeKind {
    Added { new: Value },
    Removed { old: Value },
    Changed { old: Value, new: Value },
}

pub fn parse(input: &Input, format: Format) -> Result<Value, Error> {
    let bytes = input
        .bytes
        .strip_prefix(b"\xEF\xBB\xBF")
        .unwrap_or(input.bytes);
    match format {
        Format::Yaml => parse_yaml(bytes).map_err(|err| Error::parse(input.name, format, err)),
        _ => serde_json::from_slice(bytes).map_err(|err| Error::parse(input.name, format, err)),
    }
}

/// Files with several documents become an array of them.
fn parse_yaml(bytes: &[u8]) -> Result<Value, serde_yaml_ng::Error> {
    let mut documents = serde_yaml_ng::Deserializer::from_slice(bytes)
        .map(|document| {
            let mut value = Yaml::deserialize(document)?;
            value.apply_merge()?;
            yaml_to_json(value)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(match documents.len() {
        0 => Value::Null,
        1 => documents.remove(0),
        _ => Value::Array(documents),
    })
}

fn yaml_to_json(value: Yaml) -> Result<Value, serde_yaml_ng::Error> {
    Ok(match value {
        Yaml::Null => Value::Null,
        Yaml::Bool(b) => Value::Bool(b),
        Yaml::Number(n) => {
            let number = if let Some(n) = n.as_i64() {
                Some(n.into())
            } else if let Some(n) = n.as_u64() {
                Some(n.into())
            } else {
                n.as_f64().and_then(Number::from_f64)
            };
            number.map_or_else(|| Value::String(n.to_string()), Value::Number)
        }
        Yaml::String(s) => Value::String(s),
        Yaml::Sequence(items) => Value::Array(
            items
                .into_iter()
                .map(yaml_to_json)
                .collect::<Result<_, _>>()?,
        ),
        Yaml::Mapping(entries) => {
            let mut map = Map::new();
            for (key, value) in entries {
                let key = match key {
                    Yaml::String(s) => s,
                    other => serde_yaml_ng::to_string(&other)?.trim_end().to_owned(),
                };
                map.insert(key, yaml_to_json(value)?);
            }
            Value::Object(map)
        }
        Yaml::Tagged(tagged) => {
            let mut map = Map::new();
            map.insert(tagged.tag.to_string(), yaml_to_json(tagged.value)?);
            Value::Object(map)
        }
    })
}

pub fn diff(old: &Value, new: &Value) -> Vec<TreeChange> {
    let mut changes = Vec::new();
    walk(old, new, "", &mut changes);
    changes
}

fn walk(old: &Value, new: &Value, path: &str, changes: &mut Vec<TreeChange>) {
    match (old, new) {
        _ if old == new => {}
        (Value::Object(old), Value::Object(new)) => {
            for (key, old_value) in old {
                let path = join_key(path, key);
                match new.get(key) {
                    Some(new_value) => walk(old_value, new_value, &path, changes),
                    None => changes.push(TreeChange {
                        path,
                        kind: TreeChangeKind::Removed {
                            old: old_value.clone(),
                        },
                    }),
                }
            }
            for (key, value) in new.iter().filter(|(key, _)| !old.contains_key(*key)) {
                changes.push(TreeChange {
                    path: join_key(path, key),
                    kind: TreeChangeKind::Added { new: value.clone() },
                });
            }
        }
        (Value::Array(old), Value::Array(new)) => {
            for pair in align(old, new, identity, |i, j| similarity(&old[i], &new[j])) {
                match pair {
                    Pair::Both(i, j) => walk(&old[i], &new[j], &format!("{path}[{j}]"), changes),
                    Pair::Old(i) => changes.push(TreeChange {
                        path: format!("{path}[{i}]"),
                        kind: TreeChangeKind::Removed {
                            old: old[i].clone(),
                        },
                    }),
                    Pair::New(j) => changes.push(TreeChange {
                        path: format!("{path}[{j}]"),
                        kind: TreeChangeKind::Added {
                            new: new[j].clone(),
                        },
                    }),
                }
            }
        }
        _ => changes.push(TreeChange {
            path: path.to_owned(),
            kind: TreeChangeKind::Changed {
                old: old.clone(),
                new: new.clone(),
            },
        }),
    }
}

/// The field most likely to identify an object in a list.
fn identity(value: &Value) -> Option<Value> {
    ["id", "key", "name"]
        .iter()
        .find_map(|field| value.get(field))
        .cloned()
}

fn similarity(old: &Value, new: &Value) -> f64 {
    match (old, new) {
        (Value::Object(a), Value::Object(b)) => {
            match (identity(old), identity(new)) {
                (Some(x), Some(y)) if x == y => return 1.0,
                (Some(_), Some(_)) => return 0.0,
                _ => {}
            }
            let same = a.iter().filter(|(key, value)| b.get(*key) == Some(value));
            same.count() as f64 / a.len().max(b.len()).max(1) as f64
        }
        _ => 0.0,
    }
}

fn join_key(path: &str, key: &str) -> String {
    let is_plain = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '$' | '/' | '@'));
    match (is_plain, path.is_empty()) {
        (true, true) => key.to_owned(),
        (true, false) => format!("{path}.{key}"),
        (false, _) => format!("{path}[{}]", Value::from(key)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn yaml(source: &str) -> Value {
        parse_yaml(source.as_bytes()).unwrap()
    }

    fn summary(old: Value, new: Value) -> Vec<String> {
        diff(&old, &new)
            .into_iter()
            .map(|change| match change.kind {
                TreeChangeKind::Added { new } => format!("+ {} {new}", change.path),
                TreeChangeKind::Removed { old } => format!("- {} {old}", change.path),
                TreeChangeKind::Changed { old, new } => format!("~ {} {old} {new}", change.path),
            })
            .collect()
    }

    #[test]
    fn key_order_is_ignored() {
        assert!(summary(json!({"a": 1, "b": 2}), json!({"b": 2, "a": 1})).is_empty());
    }

    #[test]
    fn nested_changes_have_paths() {
        assert_eq!(
            summary(
                json!({"server": {"ports": [80, 443], "a.b": 1}}),
                json!({"server": {"ports": [80, 8443], "a.b": 2}, "debug": true}),
            ),
            [
                "~ server.ports[1] 443 8443",
                r#"~ server["a.b"] 1 2"#,
                "+ debug true",
            ]
        );
    }

    #[test]
    fn list_insertion_is_one_change() {
        assert_eq!(
            summary(json!(["a", "b", "c"]), json!(["x", "a", "b", "c"])),
            [r#"+ [0] "x""#]
        );
    }

    #[test]
    fn list_items_are_matched_by_id() {
        assert_eq!(
            summary(
                json!([{"id": 1, "v": 1}, {"id": 2, "v": 1}]),
                json!([{"id": 9, "v": 1}, {"id": 1, "v": 5}, {"id": 2, "v": 6}]),
            ),
            [r#"+ [0] {"id":9,"v":1}"#, "~ [1].v 1 5", "~ [2].v 1 6",]
        );
    }

    #[test]
    fn large_numbers_keep_their_digits() {
        let old = serde_json::from_str("12345678901234567890123").unwrap();
        let new = serde_json::from_str("12345678901234567890124").unwrap();
        assert_eq!(diff(&old, &new).len(), 1);
    }

    #[test]
    fn yaml_features() {
        assert_eq!(yaml("a: 1\n---\nb: 2\n"), json!([{"a": 1}, {"b": 2}]));
        assert_eq!(yaml("80: http\n"), json!({"80": "http"}));
        assert_eq!(yaml("x: !Ref Bucket\n"), json!({"x": {"!Ref": "Bucket"}}));
        assert_eq!(
            yaml("base: &b {x: 1}\nc:\n  <<: *b\n  y: 2\n"),
            json!({"base": {"x": 1}, "c": {"x": 1, "y": 2}})
        );
    }
}
