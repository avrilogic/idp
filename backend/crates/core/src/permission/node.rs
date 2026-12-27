//! A value as JSON knows it. The core reads and writes no files; this is the
//! form in which one comes in and goes out.

use std::fmt::{self, Write};

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Null,
    Bool(bool),
    Number(i64),
    /// A number that is not whole, or too large.
    Odd,
    Text(String),
    List(Vec<Node>),
    /// In the order in which it was written, so a name can be there twice.
    Map(Vec<(String, Node)>),
}

impl Node {
    pub fn text(s: impl Into<String>) -> Node {
        Node::Text(s.into())
    }

    pub fn texts<S: Into<String>>(all: impl IntoIterator<Item = S>) -> Node {
        Node::List(all.into_iter().map(Node::text).collect())
    }

    pub fn map<S: Into<String>>(all: impl IntoIterator<Item = (S, Node)>) -> Node {
        Node::Map(all.into_iter().map(|(name, n)| (name.into(), n)).collect())
    }

    /// The first entry of a map with this name.
    pub fn get(&self, name: &str) -> Option<&Node> {
        let Node::Map(all) = self else { return None };
        all.iter().find(|(n, _)| n == name).map(|(_, node)| node)
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            Node::Text(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_number(&self) -> Option<i64> {
        match self {
            Node::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_list(&self) -> &[Node] {
        match self {
            Node::List(all) => all,
            _ => &[],
        }
    }

    pub fn as_map(&self) -> &[(String, Node)] {
        match self {
            Node::Map(all) => all,
            _ => &[],
        }
    }
}

/// Writes it as JSON, always in the same way.
impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Node::Null | Node::Odd => f.write_str("null"),
            Node::Bool(yes) => write!(f, "{yes}"),
            Node::Number(n) => write!(f, "{n}"),
            Node::Text(s) => quoted(f, s),
            Node::List(all) => {
                f.write_char('[')?;
                for (i, node) in all.iter().enumerate() {
                    write!(f, "{}{node}", if i > 0 { "," } else { "" })?;
                }
                f.write_char(']')
            }
            Node::Map(all) => {
                f.write_char('{')?;
                for (i, (name, node)) in all.iter().enumerate() {
                    f.write_str(if i > 0 { "," } else { "" })?;
                    quoted(f, name)?;
                    write!(f, ":{node}")?;
                }
                f.write_char('}')
            }
        }
    }
}

fn quoted(f: &mut fmt::Formatter<'_>, s: &str) -> fmt::Result {
    f.write_char('"')?;
    for c in s.chars() {
        match c {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            c if c < ' ' => write!(f, "\\u{:04x}", u32::from(c))?,
            c => f.write_char(c)?,
        }
    }
    f.write_char('"')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json() {
        let node = Node::map([
            ("a\"\\\n", Node::List(vec![Node::Number(-1), Node::Null])),
            ("ü", Node::map([("x", Node::Bool(true))])),
        ]);
        let expected = r#"{"a\"\\\u000a":[-1,null],"ü":{"x":true}}"#;
        assert_eq!(node.to_string(), expected);
    }
}
