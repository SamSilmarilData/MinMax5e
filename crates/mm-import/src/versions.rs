//! `_versions` resolution (research 08 §3.3, spec #150's pipeline): a record whose
//! `_versions` lists variants, such as XPHB's species lineages or Magic Initiate per class
//! list, becomes the base record and one ordinary record per variant, before anything else
//! reads it. Each variant then gets its own Content ID, key and hash like any record; the
//! base, which no character chooses, is then left out as it is gathered (`Gathered::add`).
//!
//! The two forms, as 5e.tools' `DataUtil.generic.getVersions` expands them
//! ([utils.js](https://github.com/5etools-mirror-3/5etools-src/blob/v2.41.3/js/utils.js)):
//!
//! - **A version**: an object with the variant's own keys, and `_mod` and `_preserve`.
//! - **A template**: `_abstract` and `_implementations`. Each implementation is the
//!   abstract with every `{{name}}` in its strings, its `_mod` included, replaced by the
//!   implementation's `_variables`, and then the implementation's other keys set over it.
//!
//! A version starts from the base without `_versions`, `hasToken`, `hasFluff` and
//! `hasFluffImages`: it inherits every key it does not set (with `_preserve` given, the
//! keys 5e.tools inherits only when preserved are left out unless it names them), a key
//! it sets to `null` is removed, and then its `_mod` is applied. The base keeps its own
//! keys, less `_versions`, so a change to a version does not change the base's hash.
//!
//! The `_mod` modes resolved are those versions use: `appendArr`, `insertArr`,
//! `replaceArr`, `removeArr`, and `"remove"` for a whole key. Any other mode, and the
//! `*` and `_` keys, are errors naming the version, as `_copy` and the remaining modes
//! are out of spec #150's scope.

use serde_json::{Map, Value};

use crate::ImportError;
use crate::derive::key_of;

/// The keys 5e.tools' copy inherits only when `_preserve` names them or `*`
/// (`_MERGE_REQUIRES_PRESERVE_BASE`, research 08 §3.3).
const PRESERVED_ONLY: [&str; 11] = [
    "page",
    "otherSources",
    "referenceSources",
    "srd",
    "srd52",
    "basicRules",
    "basicRules2024",
    "reprintedAs",
    "hasFluff",
    "hasFluffImages",
    "_versions",
];

/// The keys a version never inherits from its base.
const NOT_INHERITED: [&str; 4] = ["_versions", "hasToken", "hasFluff", "hasFluffImages"];

/// `record`, less its `_versions`, followed by each version it lists, resolved.
///
/// # Errors
/// If a version is malformed, or its `_mod` cannot be applied.
pub fn resolve(record: Value) -> Result<Vec<Value>, ImportError> {
    let Value::Object(mut base) = record else {
        return Ok(vec![record]);
    };
    let Some(versions) = base.remove("_versions") else {
        return Ok(vec![Value::Object(base)]);
    };
    let base_key = key_of(&Value::Object(base.clone()));
    let error = |key: &str, reason: String| ImportError::Record {
        key: key.to_owned(),
        reason,
    };
    let Value::Array(versions) = versions else {
        return Err(error(
            &base_key,
            "has a `_versions` that is not a list".into(),
        ));
    };
    let mut parent = base.clone();
    for key in NOT_INHERITED {
        parent.remove(key);
    }
    let mut resolved = vec![Value::Object(base)];
    for version in versions {
        for version in expand(version).map_err(|reason| error(&base_key, reason))? {
            let record = apply(&parent, version)?;
            if key_of(&record) == base_key {
                return Err(error(&base_key, "has a version keyed as itself".into()));
            }
            resolved.push(record);
        }
    }
    Ok(resolved)
}

/// One `_versions` entry as the versions it stands for: itself, or a template's
/// implementations.
fn expand(version: Value) -> Result<Vec<Map<String, Value>>, String> {
    let Value::Object(mut version) = version else {
        return Err("has a `_versions` entry that is not an object".into());
    };
    let Some(abstract_) = version.remove("_abstract") else {
        return Ok(vec![version]);
    };
    let Value::Object(abstract_) = abstract_ else {
        return Err("has an `_abstract` that is not an object".into());
    };
    let implementations = match version.remove("_implementations") {
        Some(Value::Array(implementations)) if !implementations.is_empty() => implementations,
        _ => return Err("has an `_abstract` without `_implementations`".into()),
    };
    let mut expanded = Vec::new();
    for implementation in implementations {
        let Value::Object(mut implementation) = implementation else {
            return Err("has an implementation that is not an object".into());
        };
        let variables = match implementation.remove("_variables") {
            None => Map::new(),
            Some(Value::Object(variables)) => variables,
            Some(_) => return Err("has `_variables` that are not an object".into()),
        };
        let mut template = (abstract_.clone().into_iter())
            .map(|(key, value)| Ok((key, substitute(value, &variables)?)))
            .collect::<Result<Map<_, _>, String>>()?;
        template.extend(implementation);
        expanded.push(template);
    }
    Ok(expanded)
}

/// `value` with every `{{name}}` in its strings replaced by the string `variables[name]`.
fn substitute(value: Value, variables: &Map<String, Value>) -> Result<Value, String> {
    Ok(match value {
        Value::String(text) => {
            let mut out = String::new();
            let mut rest = text.as_str();
            while let Some(start) = rest.find("{{") {
                let end =
                    (rest[start..].find("}}")).ok_or("has an unclosed `{{` in its `_abstract`")?;
                let name = &rest[start + 2..start + end];
                let variable = (variables.get(name).and_then(Value::as_str)).ok_or_else(|| {
                    format!("has no string variable `{name}` for its `_abstract`")
                })?;
                out.push_str(&rest[..start]);
                out.push_str(variable);
                rest = &rest[start + end + 2..];
            }
            out.push_str(rest);
            Value::String(out)
        }
        Value::Array(items) => Value::Array(
            (items.into_iter())
                .map(|item| substitute(item, variables))
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(map) => Value::Object(
            (map.into_iter())
                .map(|(key, item)| Ok((key, substitute(item, variables)?)))
                .collect::<Result<_, String>>()?,
        ),
        scalar => scalar,
    })
}

/// A version over its base `parent`: the keys it inherits, its own, then its `_mod`.
fn apply(
    parent: &Map<String, Value>,
    mut version: Map<String, Value>,
) -> Result<Value, ImportError> {
    let mods = version.remove("_mod");
    let preserve = version.remove("_preserve");
    let preserved = |key: &str| match &preserve {
        None => true,
        Some(preserve) => {
            !PRESERVED_ONLY.contains(&key)
                || preserve.get("*").is_some_and(|v| v == &Value::Bool(true))
                || preserve.get(key).is_some_and(|v| v == &Value::Bool(true))
        }
    };
    for (key, value) in parent {
        if !version.contains_key(key) && preserved(key) {
            version.insert(key.clone(), value.clone());
        }
    }
    version.retain(|_, value| !value.is_null());
    let key = key_of(&Value::Object(version.clone()));
    let error = |reason: String| ImportError::Record {
        key: key.clone(),
        reason,
    };
    match mods {
        None => {}
        Some(Value::Object(mods)) => {
            for (prop, modifications) in mods {
                modify(&mut version, &prop, modifications).map_err(error)?;
            }
        }
        Some(_) => return Err(error("has a `_mod` that is not an object".into())),
    }
    Ok(Value::Object(version))
}

/// Applies one key's `_mod`: `"remove"`, or one modification or a list of them.
fn modify(record: &mut Map<String, Value>, prop: &str, modifications: Value) -> Result<(), String> {
    if prop == "*" || prop == "_" {
        return Err(format!(
            "has a `_mod` on `{prop}`, which is not resolved yet"
        ));
    }
    match modifications {
        Value::String(remove) if remove == "remove" => {
            record.remove(prop);
            Ok(())
        }
        Value::Array(list) => (list.into_iter()).try_for_each(|m| modify_once(record, prop, &m)),
        modification => modify_once(record, prop, &modification),
    }
}

/// Applies one `{mode, …}` modification to the list `record[prop]`.
fn modify_once(
    record: &mut Map<String, Value>,
    prop: &str,
    modification: &Value,
) -> Result<(), String> {
    let mode = (modification.get("mode").and_then(Value::as_str))
        .ok_or_else(|| format!("has a `_mod` on `{prop}` without a `mode`"))?;
    let failed = |what: &str| format!("has a `{mode}` on `{prop}` {what}");
    let items =
        || (modification.get("items").map(one_or_many)).ok_or_else(|| failed("without `items`"));
    if mode == "appendArr" {
        let items = items()?;
        let list = record
            .entry(prop)
            .or_insert_with(|| Value::Array(Vec::new()));
        let list = list
            .as_array_mut()
            .ok_or_else(|| failed("on a key that is not a list"))?;
        list.extend(items);
        return Ok(());
    }
    let list = (record.get_mut(prop).and_then(Value::as_array_mut))
        .ok_or_else(|| failed("on a list the record does not have"))?;
    match mode {
        "insertArr" => {
            let index = (modification.get("index").and_then(Value::as_u64))
                .and_then(|i| usize::try_from(i).ok())
                .filter(|&i| i <= list.len())
                .ok_or_else(|| failed("without an `index` in the list"))?;
            let items = items()?;
            list.splice(index..index, items);
        }
        "replaceArr" => {
            let target = modification.get("replace");
            let index = match target {
                Some(Value::Object(at)) => (at.get("index").and_then(Value::as_u64))
                    .and_then(|i| usize::try_from(i).ok())
                    .filter(|&i| i < list.len()),
                Some(Value::String(name)) => list.iter().position(|item| named(item, name)),
                _ => None,
            }
            .ok_or_else(|| failed("whose target the list does not have"))?;
            let items = items()?;
            list.splice(index..=index, items);
        }
        "removeArr" => {
            // By `names`, each an entry's name or a string; else by `items`, each equal.
            let by_name = modification.get("names");
            let targets = match by_name {
                Some(names) => one_or_many(names),
                None => items()?,
            };
            for target in targets {
                let index = (list.iter())
                    .position(|item| match (by_name, &target) {
                        (Some(_), Value::String(name)) => named(item, name),
                        _ => item == &target,
                    })
                    .ok_or_else(|| failed("whose target the list does not have"))?;
                list.remove(index);
            }
        }
        _ => {
            return Err(format!(
                "has a `_mod` mode `{mode}`, which `_versions` resolution does not implement"
            ));
        }
    }
    Ok(())
}

/// A `_mod` field that is one value or a list of them, as a list.
fn one_or_many(value: &Value) -> Vec<Value> {
    match value {
        Value::Array(values) => values.clone(),
        value => vec![value.clone()],
    }
}

/// Whether a list item is the one 5e.tools' `_mod` names `name`: an entry of that `name`,
/// or that string.
fn named(item: &Value, name: &str) -> bool {
    match item {
        Value::String(text) => text == name,
        _ => item.get("name").and_then(Value::as_str) == Some(name),
    }
}

#[cfg(test)]
mod tests {
    //! The cases the synthetic corpus does not reach (`crates/mm-cli/tests/import.rs`
    //! covers `replaceArr`, `appendArr`, `removeArr` by name and both forms).

    use serde_json::json;

    use super::*;

    /// A base keyed `Base|TST`, with a page, `hasFluff` and a list, resolved with `version`.
    fn versions_of(version: Value) -> Result<Vec<Value>, ImportError> {
        let mut base = json!({
            "name": "Base", "source": "TST", "page": 1, "hasFluff": true, "list": ["a", "b"],
        });
        base["_versions"] = Value::Array(vec![version]);
        resolve(base)
    }

    fn reason(result: Result<Vec<Value>, ImportError>) -> String {
        match result {
            Err(ImportError::Record { key, reason }) => format!("{key} {reason}"),
            other => panic!("expected a record error, got {other:?}"),
        }
    }

    #[test]
    fn a_version_inherits_what_it_does_not_set_and_drops_what_it_sets_to_null() {
        let resolved = versions_of(json!({"name": "V", "page": null, "extra": 2})).unwrap();
        assert_eq!(
            resolved,
            [
                json!({"name": "Base", "source": "TST", "page": 1, "hasFluff": true,
                       "list": ["a", "b"]}),
                json!({"name": "V", "source": "TST", "extra": 2, "list": ["a", "b"]}),
            ]
        );
    }

    #[test]
    fn with_preserve_a_version_inherits_page_only_when_named() {
        let unnamed = versions_of(json!({"name": "V", "_preserve": {"x": true}})).unwrap();
        assert_eq!(unnamed[1].get("page"), None);
        let named = versions_of(json!({"name": "V", "_preserve": {"page": true}})).unwrap();
        assert_eq!(named[1].get("page"), Some(&json!(1)));
    }

    #[test]
    fn insert_arr_remove_arr_by_item_and_remove_apply_in_order() {
        let resolved = versions_of(json!({"name": "V", "_mod": {
            "list": [
                {"mode": "insertArr", "index": 1, "items": ["x", "y"]},
                {"mode": "removeArr", "items": "a"},
            ],
            "page": "remove",
        }}))
        .unwrap();
        assert_eq!(resolved[1].get("list"), Some(&json!(["x", "y", "b"])));
        assert_eq!(resolved[1].get("page"), None);
    }

    #[test]
    fn an_unimplemented_mode_is_an_error_naming_the_version_and_mode() {
        let result = versions_of(json!({"name": "V", "_mod": {
            "list": {"mode": "replaceTxt", "replace": "a", "with": "z"},
        }}));
        assert_eq!(
            reason(result),
            "V|TST has a `_mod` mode `replaceTxt`, which `_versions` resolution does not \
             implement"
        );
    }

    #[test]
    fn a_template_variable_without_a_value_is_an_error_naming_the_base() {
        let result = versions_of(json!({
            "_abstract": {"name": "Base; {{kind}}"},
            "_implementations": [{"_variables": {"colour": "Red"}}],
        }));
        assert_eq!(
            reason(result),
            "Base|TST has no string variable `kind` for its `_abstract`"
        );
    }

    #[test]
    fn a_version_keyed_as_its_base_is_an_error() {
        let result = versions_of(json!({"_mod": {"list": "remove"}}));
        assert_eq!(reason(result), "Base|TST has a version keyed as itself");
    }
}
