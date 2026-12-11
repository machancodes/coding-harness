use std::collections::HashMap;

use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Map, Value};

const REFERENCE_KEY: &str = "$ref";
const PATH_SEPARATOR: char = '.';
const OUTPUT_FIELD: &str = "output";
const LINES_FIELD: &str = "lines";

pub const REFERENCE_GUIDE: &str = "A {\"$ref\": \"call_id.path\"} is replaced by a value from \
the result of an earlier call. That result is {\"output\": the full text, \"lines\": the text \
split into lines}, so {\"$ref\": \"find_config.lines.0\"} is the first line of the output of \
call find_config. A $ref must be the whole value, not part of a string.";

pub type CallResults = HashMap<String, Value>;

pub struct Reference<'a> {
    pub call_id: &'a str,
    path: Vec<&'a str>,
}

impl<'a> Reference<'a> {
    pub fn parse(text: &'a str) -> Result<Self> {
        let mut segments = text.split(PATH_SEPARATOR);
        let call_id = segments.next().unwrap_or_default();
        let path: Vec<&str> = segments.collect();
        ensure!(
            !call_id.is_empty() && path.iter().all(|segment| !segment.is_empty()),
            "{REFERENCE_KEY} {text} must look like call_id.path"
        );
        Ok(Self { call_id, path })
    }

    fn lookup(&self, results: &CallResults) -> Result<Value> {
        let mut current = results.get(self.call_id).with_context(|| {
            format!(
                "call {} has no successful result to reference",
                self.call_id
            )
        })?;
        for segment in &self.path {
            current = step_into(current, segment)
                .with_context(|| format!("{} has nothing at {segment}", self.call_id))?;
        }
        Ok(current.clone())
    }
}

pub fn referenceable_result(output: &str) -> Value {
    json!({
        OUTPUT_FIELD: output,
        LINES_FIELD: output.lines().collect::<Vec<_>>(),
    })
}

pub fn references_in(value: &Value) -> Vec<&str> {
    if let Some(reference) = as_reference(value) {
        return vec![reference];
    }
    match value {
        Value::Object(fields) => fields.values().flat_map(references_in).collect(),
        Value::Array(items) => items.iter().flat_map(references_in).collect(),
        _ => Vec::new(),
    }
}

pub fn resolve_references(value: &Value, results: &CallResults) -> Result<Value> {
    if let Some(reference) = as_reference(value) {
        return Reference::parse(reference)?.lookup(results);
    }
    match value {
        Value::Object(fields) => resolve_fields(fields, results).map(Value::Object),
        Value::Array(items) => items
            .iter()
            .map(|item| resolve_references(item, results))
            .collect::<Result<_>>()
            .map(Value::Array),
        other => Ok(other.clone()),
    }
}

fn resolve_fields(
    fields: &Map<String, Value>,
    results: &CallResults,
) -> Result<Map<String, Value>> {
    fields
        .iter()
        .map(|(key, value)| Ok((key.clone(), resolve_references(value, results)?)))
        .collect()
}

fn as_reference(value: &Value) -> Option<&str> {
    let Value::Object(fields) = value else {
        return None;
    };
    if fields.len() != 1 {
        return None;
    }
    fields.get(REFERENCE_KEY)?.as_str()
}

fn step_into<'v>(value: &'v Value, segment: &str) -> Result<&'v Value> {
    let next = match value {
        Value::Object(fields) => fields.get(segment),
        Value::Array(items) => {
            let index: usize = segment
                .parse()
                .with_context(|| format!("{segment} is not a list index"))?;
            items.get(index)
        }
        _ => bail!("{segment} cannot be read from a plain value"),
    };
    next.context("the path does not exist")
}
