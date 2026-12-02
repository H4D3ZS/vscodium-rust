use serde_json::Value;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureHelp {
    pub label: String,
    pub active_parameter: Option<Range<usize>>,
}

pub(super) fn parse_signature_help(value: &Value) -> Option<SignatureHelp> {
    let signatures = value.get("signatures")?.as_array()?;
    let active = value["activeSignature"].as_u64().unwrap_or(0) as usize;
    let signature = signatures.get(active).or_else(|| signatures.first())?;
    let label = signature.get("label")?.as_str()?;
    let active_parameter = signature["activeParameter"]
        .as_u64()
        .or_else(|| value["activeParameter"].as_u64())
        .unwrap_or(0) as usize;
    let active_parameter = signature["parameters"].as_array().and_then(|parameters| {
        let active_label = &parameters.get(active_parameter)?["label"];
        if !active_label.is_string() {
            return parameter_range(label, active_label, 0);
        }
        let search_start =
            parameters[..active_parameter]
                .iter()
                .try_fold(0, |start, parameter| {
                    parameter_range(label, &parameter["label"], start).map(|range| range.end)
                })?;
        parameter_range(label, active_label, search_start)
    });
    Some(SignatureHelp {
        label: label.to_owned(),
        active_parameter,
    })
}

fn parameter_range(signature: &str, label: &Value, search_start: usize) -> Option<Range<usize>> {
    if let Some(text) = label.as_str() {
        let start = search_start + signature.get(search_start..)?.find(text)?;
        return Some(start..start + text.len());
    }
    let start = utf16_to_byte(signature, label.get(0)?.as_u64()? as usize)?;
    let end = utf16_to_byte(signature, label.get(1)?.as_u64()? as usize)?;
    (start < end).then_some(start..end)
}

fn utf16_to_byte(text: &str, offset: usize) -> Option<usize> {
    let mut remaining = offset;
    for (byte, ch) in text.char_indices() {
        if remaining == 0 {
            return Some(byte);
        }
        remaining = remaining.checked_sub(ch.len_utf16())?;
    }
    (remaining == 0).then_some(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn uses_active_overload_and_utf16_parameter_offsets() {
        let help = parse_signature_help(&json!({
            "signatures": [
                {"label": "f()"},
                {"label": "f(🐈, name)", "activeParameter": 1,
                 "parameters": [{"label": [2, 4]}, {"label": [6, 10]}]}
            ],
            "activeSignature": 1,
            "activeParameter": 0
        }))
        .unwrap();
        assert_eq!(&help.label[help.active_parameter.unwrap()], "name");
    }

    #[test]
    fn matches_the_active_occurrence_of_repeated_parameter_labels() {
        let help = parse_signature_help(&json!({
            "signatures": [{"label": "f(int, int)", "parameters": [
                {"label": "int"}, {"label": "int"}
            ]}],
            "activeParameter": 1
        }))
        .unwrap();
        assert_eq!(help.active_parameter, Some(7..10));
    }

    #[test]
    fn handles_empty_response_and_invalid_offsets() {
        assert!(parse_signature_help(&Value::Null).is_none());
        let help = parse_signature_help(&json!({
            "signatures": [{"label": "f(🐈)", "parameters": [{"label": [2, 3]}]}]
        }))
        .unwrap();
        assert!(help.active_parameter.is_none());
    }
}
