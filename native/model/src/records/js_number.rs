//! Writes numbers the way `JSON.stringify` does: whole values without a fraction (`3`, not `3.0`).

use serde::Serializer;

const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

pub fn num<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    if value.fract() == 0.0 && value.abs() <= MAX_SAFE_INTEGER {
        serializer.serialize_i64(*value as i64)
    } else if value.is_finite() {
        serializer.serialize_f64(*value)
    } else {
        serializer.serialize_unit()
    }
}

pub fn opt<S: Serializer>(value: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    match value {
        Some(value) => num(value, serializer),
        None => serializer.serialize_none(),
    }
}

pub fn vec<S: Serializer>(values: &[f64], serializer: S) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeSeq;
    let mut seq = serializer.serialize_seq(Some(values.len()))?;
    for value in values {
        seq.serialize_element(&Js(*value))?;
    }
    seq.end()
}

pub fn map<S: Serializer>(
    values: &std::collections::BTreeMap<String, f64>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap;
    let mut map = serializer.serialize_map(Some(values.len()))?;
    for (key, value) in values {
        map.serialize_entry(key, &Js(*value))?;
    }
    map.end()
}

struct Js(f64);

impl serde::Serialize for Js {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        num(&self.0, serializer)
    }
}
