//! Reads JSON the way it is written: in its order, and with every name, also
//! one that is there twice. `serde_json::Value` would keep the last one only
//! and sort them.

use std::fmt;

use idp_core::permission::Node;
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};

struct Any(Node);

/// None: this is no JSON.
pub fn read(text: &[u8]) -> Option<Node> {
    serde_json::from_slice::<Any>(text).ok().map(|any| any.0)
}

impl<'de> Deserialize<'de> for Any {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Any, D::Error> {
        d.deserialize_any(Reader).map(Any)
    }
}

struct Reader;

impl<'de> Visitor<'de> for Reader {
    type Value = Node;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON")
    }

    fn visit_unit<E>(self) -> Result<Node, E> {
        Ok(Node::Null)
    }

    fn visit_bool<E>(self, yes: bool) -> Result<Node, E> {
        Ok(Node::Bool(yes))
    }

    fn visit_i64<E>(self, n: i64) -> Result<Node, E> {
        Ok(Node::Number(n))
    }

    fn visit_u64<E>(self, n: u64) -> Result<Node, E> {
        Ok(n.try_into().map_or(Node::Odd, Node::Number))
    }

    fn visit_f64<E>(self, _: f64) -> Result<Node, E> {
        Ok(Node::Odd)
    }

    fn visit_str<E>(self, s: &str) -> Result<Node, E> {
        Ok(Node::text(s))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut all: A) -> Result<Node, A::Error> {
        let mut list = vec![];
        while let Some(Any(node)) = all.next_element()? {
            list.push(node);
        }
        Ok(Node::List(list))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut all: A) -> Result<Node, A::Error> {
        let mut map = vec![];
        while let Some((name, Any(node))) = all.next_entry()? {
            map.push((name, node));
        }
        Ok(Node::Map(map))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_it_is_written() {
        let text = r#"{"b":[1,-2,null,true],"a":"ü\"","b":{}}"#;
        assert_eq!(read(text.as_bytes()).unwrap().to_string(), text);
        for (text, node) in [
            ("1.5", Node::Odd),
            ("1.0", Node::Odd),
            ("18446744073709551615", Node::Odd),
            ("1e400", Node::Odd),
        ] {
            let read = read(text.as_bytes());
            assert!(read.is_none() || read == Some(node), "{text}");
        }
        assert_eq!(read(b"{"), None);
        assert_eq!(read(b"{} {}"), None);
        assert_eq!(read("[".repeat(100_000).as_bytes()), None, "no end");
    }
}
