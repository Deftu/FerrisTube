use serde_json::Value;

// What YouTube passes on from the TV, or says itself.
#[derive(Clone, Debug)]
pub struct Message {
    pub id: u64,
    pub name: String,
    pub data: Value,
}

impl Message {
    // They come as `[id, [name, data, ...]]`. Anything else is passed over.
    pub fn read(value: Value) -> Option<Self> {
        let Value::Array(parts) = value else { return None };
        let mut parts = parts.into_iter();
        let id = parts.next()?.as_u64()?;
        let Some(Value::Array(said)) = parts.next() else { return None };
        let mut said = said.into_iter();
        let Some(Value::String(name)) = said.next() else { return None };
        Some(Self { id, name, data: said.next().unwrap_or_default() })
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        self.data[key].as_str()
    }

    // Numbers come as text most of the time.
    pub fn number(&self, key: &str) -> Option<f64> {
        let number = match &self.data[key] {
            Value::String(text) => text.trim().parse().ok(),
            value => value.as_f64(),
        };
        number.filter(|number: &f64| number.is_finite())
    }

    pub fn flag(&self, key: &str) -> Option<bool> {
        match &self.data[key] {
            Value::Bool(flag) => Some(*flag),
            Value::String(text) => text.parse().ok(),
            _ => None,
        }
    }
}
