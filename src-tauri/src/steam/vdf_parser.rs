use std::{iter::Peekable, str::Chars};
#[derive(Debug)]
pub enum Value {
    Text(String),
    Block(Vec<(String, Value)>),
}
impl Value {
    pub fn entries(&self) -> &[(String, Value)] {
        match self {
            Self::Block(v) => v,
            _ => &[],
        }
    }
    pub fn get(&self, k: &str) -> Option<&Value> {
        self.entries()
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(k))
            .map(|(_, v)| v)
    }
    pub fn text(&self) -> Option<&str> {
        if let Self::Text(t) = self {
            Some(t)
        } else {
            None
        }
    }
    pub fn field(&self, k: &str) -> Option<&str> {
        self.get(k)?.text()
    }
}
type Result<T> = std::result::Result<T, &'static str>;
struct Parser<'a>(Peekable<Chars<'a>>);
impl Parser<'_> {
    fn peek(&mut self) -> Option<char> {
        loop {
            while self.0.peek().is_some_and(|c| c.is_whitespace()) {
                self.0.next();
            }
            if self.0.clone().take(2).eq("//".chars()) {
                self.0.by_ref().take_while(|c| *c != '\n').for_each(drop);
            } else {
                return self.0.peek().copied();
            }
        }
    }
    fn word(&mut self) -> Result<String> {
        let mut s = String::new();
        match self.peek() {
            Some('"') => {
                self.0.next();
                loop {
                    match self.0.next().ok_or("unclosed quote")? {
                        '"' => break,
                        '\\' => {
                            let c = self.0.next().ok_or("missing escape")?;
                            if !matches!(c, '"' | '\\') {
                                s.push('\\')
                            }
                            s.push(c)
                        }
                        c => s.push(c),
                    }
                }
            }
            None | Some('{' | '}') => return Err("expected string"),
            _ => {
                while self
                    .0
                    .peek()
                    .is_some_and(|c| !c.is_whitespace() && !"{}\"".contains(*c))
                {
                    s.push(self.0.next().unwrap())
                }
            }
        }
        Ok(s)
    }
    fn block(&mut self, depth: u8) -> Result<Value> {
        if depth > 64 {
            return Err("nesting too deep");
        }
        let mut pairs = vec![];
        loop {
            match self.peek() {
                None if depth == 0 => break,
                Some('}') if depth > 0 => {
                    self.0.next();
                    break;
                }
                _ => {
                    let key = self.word()?;
                    let val = if self.peek() == Some('{') {
                        self.0.next();
                        self.block(depth + 1)?
                    } else {
                        Value::Text(self.word()?)
                    };
                    pairs.push((key, val))
                }
            }
        }
        Ok(Value::Block(pairs))
    }
}
pub fn parse(input: &str) -> Result<Value> {
    Parser(input.trim_start_matches('\u{feff}').chars().peekable()).block(0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested() {
        let v = parse(
            r#"// comment
 "LibraryFolders"{0{path "Z:\\Volumes\\Games" apps {1 42}}}"#,
        )
        .unwrap();
        let a = v.get("libraryfolders").unwrap().get("0").unwrap();
        assert_eq!(a.field("path"), Some(r"Z:\Volumes\Games"));
        assert_eq!(a.get("apps").unwrap().field("1"), Some("42"));
    }
    #[test]
    fn quotes() {
        assert_eq!(
            parse(r#"title "a \"game\"""#).unwrap().field("title"),
            Some("a \"game\"")
        )
    }
    #[test]
    fn malformed() {
        for s in ["a {", "a }", "a", "}", "{", "a \"bad", "a { b }"] {
            assert!(parse(s).is_err())
        }
    }
}
