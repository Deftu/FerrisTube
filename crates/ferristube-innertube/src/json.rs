use serde_json::Value;

pub fn array(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

// YouTube writes the same text as `simpleText`, `runs` or `content`, depending on the page's age.
pub fn text(value: &Value) -> Option<String> {
    if let Some(text) = value["simpleText"].as_str().or_else(|| value["content"].as_str()).or_else(|| value.as_str()) {
        return Some(text.to_owned());
    }
    let runs = value["runs"].as_array()?;
    Some(runs.iter().filter_map(|run| run["text"].as_str()).collect())
}

// YouTube also sends numbers as strings.
pub fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.parse().ok())
}

pub fn find<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    let mut found = Vec::new();
    find_all(value, key, &mut found);
    found.into_iter().next()
}

pub fn find_all<'a>(value: &'a Value, key: &str, found: &mut Vec<&'a Value>) {
    match value {
        Value::Object(fields) => {
            for (name, field) in fields {
                if name == key {
                    found.push(field);
                } else {
                    find_all(field, key, found);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| find_all(item, key, found)),
        _ => {}
    }
}

pub fn image(value: &Value, min_width: u64) -> Option<String> {
    let sources = value["thumbnails"].as_array().or_else(|| value["sources"].as_array())?;
    let fitting = sources.iter().filter(|source| source["width"].as_u64().unwrap_or(0) >= min_width);
    let best = fitting.min_by_key(|source| source["width"].as_u64()).or_else(|| sources.last())?;
    let url = best["url"].as_str()?;
    Some(if url.starts_with("//") { format!("https:{url}") } else { url.to_owned() })
}
