//! JSON input for the export verifier's standalone transport.

use num_bigint::BigInt;
use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::fmt;
use std::ops::Range;

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_NODES: usize = 4_000_000;

fn validate_integer(token: &str) -> Result<(), String> {
    // serde_json preserves these integer representations directly. Individual
    // geometry checks decide which integers need an exact conversion to f64.
    if token.parse::<i64>().is_ok() || token.parse::<u64>().is_ok() {
        return Ok(());
    }

    // A binary64 integer has at most 1,024 bits and 53 significant bits.
    // Bound BigInt parsing before attempting conversion of an overlong token.
    if token.trim_start_matches('-').len() <= 309
        && let Ok(integer) = token.parse::<BigInt>()
        && integer.bits() <= 1024
        && integer.bits() - integer.trailing_zeros().unwrap_or(0) <= 53
    {
        return Ok(());
    }
    Err("JSON integer outside 64-bit range is not exactly representable as f64".into())
}

fn visit_integer_tokens(
    input: &str,
    mut visit: impl FnMut(Range<usize>, &str) -> Result<(), String>,
) -> Result<(), String> {
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < bytes.len() {
                    let byte = bytes[i];
                    i += 1;
                    match byte {
                        b'\\' if i < bytes.len() => i += 1,
                        b'"' => break,
                        _ => {}
                    }
                }
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && matches!(bytes[i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
                {
                    i += 1;
                }
                let token = &input[start..i];
                if !token.contains(['.', 'e', 'E']) {
                    visit(start..i, token)?;
                }
            }
            _ => i += 1,
        }
    }
    Ok(())
}

struct BoundedValue<'a>(&'a mut usize);

impl<'de> DeserializeSeed<'de> for BoundedValue<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        *self.0 += 1;
        if *self.0 > MAX_NODES {
            return Err(D::Error::custom(
                "export verification JSON node budget exceeded",
            ));
        }
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for BoundedValue<'_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E: Error>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }

    fn visit_i64<E: Error>(self, value: i64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_u64<E: Error>(self, value: u64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_f64<E: Error>(self, value: f64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_str<E: Error>(self, value: &str) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_string<E: Error>(self, value: String) -> Result<Value, E> {
        Ok(Value::String(value))
    }

    fn visit_unit<E: Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Value, A::Error> {
        let mut values = Vec::new();
        while let Some(value) = sequence.next_element_seed(BoundedValue(self.0))? {
            values.push(value);
        }
        Ok(Value::Array(values))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<Value, A::Error> {
        let mut values = Map::new();
        while let Some(key) = object.next_key::<String>()? {
            if values.contains_key(&key) {
                return Err(A::Error::custom(format!("duplicate JSON key {key:?}")));
            }
            let value = object.next_value_seed(BoundedValue(self.0))?;
            values.insert(key, value);
        }
        Ok(Value::Object(values))
    }
}

/// Read a bounded verifier request while preserving i64/u64 integers. Integer
/// tokens outside those ranges must be exactly representable as binary64.
/// Decimal and exponent tokens use binary64, and duplicate object keys reject.
pub fn parse_lossless(input: &str) -> Result<Value, String> {
    if input.len() > MAX_BYTES {
        return Err("export verification JSON exceeds 64 MiB".into());
    }
    visit_integer_tokens(input, |_, token| validate_integer(token))?;
    parse_bounded(input)
}

pub(super) fn parse_glb_document(input: &str) -> Result<(Value, Option<Value>), String> {
    let (normalized, has_wide_integers) = glb_integer_text(input, false)?;
    let primary = parse_bounded(&normalized)?;
    // Only integer matrices need exact wide tokens. Keep those lexemes in a
    // second view, and use it only for values known to be numeric in the first.
    let exact = has_wide_integers
        .then(|| {
            let (text, _) = glb_integer_text(input, true)?;
            parse_bounded(&text)
        })
        .transpose()?;
    Ok((primary, exact))
}

fn glb_integer_text(input: &str, quote_wide: bool) -> Result<(Cow<'_, str>, bool), String> {
    // This is the exact integer value of the represented binary64 bound 1e30.
    const COORDINATE_LIMIT: &str = "1000000000000000019884624838656";
    let mut normalized = Cow::Borrowed(input);
    let mut copied = 0;
    let mut has_wide_integers = false;
    visit_integer_tokens(input, |span, token| {
        let digits = token.strip_prefix('-').unwrap_or(token);
        let valid_digits = digits
            .as_bytes()
            .first()
            .is_some_and(|b| matches!(b, b'1'..=b'9'))
            && digits.bytes().all(|b| b.is_ascii_digit());
        let mut quote = false;
        let replacement = if token == "-0" {
            "0"
        } else if valid_digits
            && (digits.len() > COORDINATE_LIMIT.len()
                || (digits.len() == COORDINATE_LIMIT.len() && digits > COORDINATE_LIMIT))
        {
            // Audited integer fields and vectors reject this finite value.
            // Ignored metadata can still contain oversized integer literals.
            "1e100"
        } else if valid_digits
            && digits.len() >= 19
            && token.parse::<i64>().is_err()
            && token.parse::<u64>().is_err()
        {
            has_wide_integers = true;
            if !quote_wide {
                return Ok(());
            }
            quote = true;
            token
        } else {
            return Ok(());
        };
        if matches!(normalized, Cow::Borrowed(_)) {
            normalized = Cow::Owned(String::with_capacity(input.len()));
        }
        let text = normalized.to_mut();
        text.push_str(&input[copied..span.start]);
        if quote {
            text.push('"');
        }
        text.push_str(replacement);
        if quote {
            text.push('"');
        }
        copied = span.end;
        Ok(())
    })?;
    if let Cow::Owned(text) = &mut normalized {
        text.push_str(&input[copied..]);
    }
    Ok((normalized, has_wide_integers))
}

fn parse_bounded(input: &str) -> Result<Value, String> {
    // Keep serde_json's default recursion limit of 128 for nested containers.
    let mut parser = serde_json::Deserializer::from_str(input);
    let value = BoundedValue(&mut 0)
        .deserialize(&mut parser)
        .map_err(|error| error.to_string())?;
    parser.end().map_err(|error| error.to_string())?;
    Ok(value)
}
