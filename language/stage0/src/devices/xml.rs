//! A small XML reader, enough for CMSIS-SVD files (`svd.rs`): elements,
//! attributes, text, comments, the declaration, a document type (skipped),
//! character data sections, and the five named entities and numeric
//! character references. The compiler has no dependencies (`Cargo.toml`),
//! so it reads XML itself; it reads only what SVD uses, and refuses the
//! rest with the line it stopped at.

/// One element: its name, attributes, child elements in order, and its
/// own text (the text directly inside it, joined and trimmed).
#[derive(Debug, Clone, Default)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Element>,
    pub text: String,
    /// The line its start tag is on, from 1.
    pub line: u32,
}

impl Element {
    /// The first child named `name`.
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }

    /// Every child named `name`, in order.
    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// The text of the first child named `name`, if it has any.
    pub fn text_of(&self, name: &str) -> Option<&str> {
        self.child(name)
            .map(|c| c.text.as_str())
            .filter(|t| !t.is_empty())
    }

    /// The value of the attribute `name`.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Why a document can't be read, and the line where reading stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlError {
    pub line: u32,
    pub message: String,
}

struct Reader<'a> {
    src: &'a [u8],
    pos: usize,
    line: u32,
}

/// Read a whole document: its one root element.
pub fn parse(source: &str) -> Result<Element, XmlError> {
    let mut r = Reader {
        src: source.as_bytes(),
        pos: 0,
        line: 1,
    };
    // A byte order mark, as some editors write.
    if r.src.starts_with(&[0xEF, 0xBB, 0xBF]) {
        r.pos = 3;
    }
    r.misc()?;
    if r.peek() != Some(b'<') {
        return Err(r.error("expected the document's root element"));
    }
    let root = r.element()?;
    r.misc()?;
    if r.pos < r.src.len() {
        return Err(r.error("more after the root element ends"));
    }
    Ok(root)
}

impl Reader<'_> {
    fn error(&self, message: &str) -> XmlError {
        XmlError {
            line: self.line,
            message: message.to_string(),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn starts(&self, s: &str) -> bool {
        self.src[self.pos..].starts_with(s.as_bytes())
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        if b == b'\n' {
            self.line += 1;
        }
        Some(b)
    }

    fn skip_space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.bump();
        }
    }

    /// Skip to just after `end`, or fail with `what`.
    fn skip_past(&mut self, end: &str, what: &str) -> Result<(), XmlError> {
        while self.pos < self.src.len() {
            if self.starts(end) {
                for _ in 0..end.len() {
                    self.bump();
                }
                return Ok(());
            }
            self.bump();
        }
        Err(self.error(&format!("{what} has no end (`{end}`)")))
    }

    /// Space, comments, the declaration, processing instructions, and a
    /// document type, between elements at the top.
    fn misc(&mut self) -> Result<(), XmlError> {
        loop {
            self.skip_space();
            if self.starts("<!--") {
                self.skip_past("-->", "a comment")?;
            } else if self.starts("<?") {
                self.skip_past("?>", "a processing instruction")?;
            } else if self.starts("<!DOCTYPE") {
                self.doctype()?;
            } else {
                return Ok(());
            }
        }
    }

    /// A document type, skipped whole, with any internal subset.
    fn doctype(&mut self) -> Result<(), XmlError> {
        let mut depth = 0;
        while let Some(b) = self.bump() {
            match b {
                b'[' => depth += 1,
                b']' => depth -= 1,
                b'>' if depth == 0 => return Ok(()),
                _ => {}
            }
        }
        Err(self.error("a document type has no end (`>`)"))
    }

    fn name(&mut self) -> Result<String, XmlError> {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':') || b >= 0x80 {
                self.bump();
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(self.error("expected a name"));
        }
        Ok(String::from_utf8_lossy(&self.src[start..self.pos]).into_owned())
    }

    /// An element, from its `<`.
    fn element(&mut self) -> Result<Element, XmlError> {
        let line = self.line;
        self.bump(); // `<`
        let name = self.name()?;
        let mut el = Element {
            name,
            line,
            ..Element::default()
        };
        loop {
            self.skip_space();
            match self.peek() {
                Some(b'/') => {
                    self.bump();
                    if self.bump() != Some(b'>') {
                        return Err(self.error("expected `>` after `/`"));
                    }
                    return Ok(el);
                }
                Some(b'>') => {
                    self.bump();
                    break;
                }
                Some(_) => {
                    let key = self.name()?;
                    self.skip_space();
                    if self.bump() != Some(b'=') {
                        return Err(
                            self.error(&format!("expected `=` after the attribute `{key}`"))
                        );
                    }
                    self.skip_space();
                    let quote = match self.bump() {
                        Some(q @ (b'"' | b'\'')) => q,
                        _ => return Err(self.error("an attribute's value is in quotes")),
                    };
                    let start = self.pos;
                    while self.peek().is_some_and(|b| b != quote) {
                        self.bump();
                    }
                    if self.peek().is_none() {
                        return Err(self.error("an attribute's value has no closing quote"));
                    }
                    let raw = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
                    self.bump();
                    let value = self.unescape(&raw)?;
                    el.attrs.push((key, value));
                }
                None => return Err(self.error(&format!("the tag `<{}` has no end", el.name))),
            }
        }
        // Content.
        let mut text = String::new();
        loop {
            if self.pos >= self.src.len() {
                return Err(self.error(&format!("`<{}>` is never closed", el.name)));
            }
            if self.starts("</") {
                self.bump();
                self.bump();
                let end = self.name()?;
                self.skip_space();
                if self.bump() != Some(b'>') {
                    return Err(self.error("expected `>` to end the closing tag"));
                }
                if end != el.name {
                    return Err(self.error(&format!(
                        "`<{}>` (line {}) is closed by `</{end}>`",
                        el.name, el.line
                    )));
                }
                el.text = text.trim().to_string();
                return Ok(el);
            } else if self.starts("<!--") {
                self.skip_past("-->", "a comment")?;
            } else if self.starts("<![CDATA[") {
                for _ in 0.."<![CDATA[".len() {
                    self.bump();
                }
                let start = self.pos;
                self.skip_past("]]>", "a character data section")?;
                text.push_str(&String::from_utf8_lossy(&self.src[start..self.pos - 3]));
            } else if self.starts("<?") {
                self.skip_past("?>", "a processing instruction")?;
            } else if self.peek() == Some(b'<') {
                let child = self.element()?;
                el.children.push(child);
            } else {
                let start = self.pos;
                while self.peek().is_some_and(|b| b != b'<') {
                    self.bump();
                }
                let raw = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
                text.push_str(&self.unescape(&raw)?);
            }
        }
    }

    /// Replace entities and character references.
    fn unescape(&self, raw: &str) -> Result<String, XmlError> {
        if !raw.contains('&') {
            return Ok(raw.to_string());
        }
        let mut out = String::new();
        let mut rest = raw;
        while let Some(at) = rest.find('&') {
            out.push_str(&rest[..at]);
            let after = &rest[at + 1..];
            let Some(end) = after.find(';') else {
                return Err(self.error("an `&` that starts no entity: write `&amp;`"));
            };
            let entity = &after[..end];
            let ch = match entity {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                e if e.starts_with("#x") || e.starts_with("#X") => u32::from_str_radix(&e[2..], 16)
                    .ok()
                    .and_then(char::from_u32),
                e if e.starts_with('#') => e[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            match ch {
                Some(c) => out.push(c),
                None => {
                    return Err(self.error(&format!("`&{entity};` is no entity this reader knows")))
                }
            }
            rest = &after[end + 1..];
        }
        out.push_str(rest);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_document_reads() {
        let doc = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- a comment -->\n<device schemaVersion=\"1.3\">\n  <name>DEMO</name>\n  <description>A &lt;small&gt; chip &amp; more&#33;</description>\n  <empty/>\n  <c><![CDATA[a < b]]></c>\n</device>\n";
        let root = parse(doc).unwrap();
        assert_eq!(root.name, "device");
        assert_eq!(root.attr("schemaVersion"), Some("1.3"));
        assert_eq!(root.text_of("name"), Some("DEMO"));
        assert_eq!(root.text_of("description"), Some("A <small> chip & more!"));
        assert_eq!(root.text_of("empty"), None);
        assert_eq!(root.text_of("c"), Some("a < b"));
        assert_eq!(root.child("name").unwrap().line, 4);
    }

    #[test]
    fn errors_name_the_line() {
        let e = parse("<a>\n<b>\n</a>").unwrap_err();
        assert_eq!(e.line, 3);
        assert!(e.message.contains("closed by `</a>`"), "{}", e.message);
        let e = parse("<a>&nbsp;</a>").unwrap_err();
        assert!(e.message.contains("&nbsp;"), "{}", e.message);
        let e = parse("<a>").unwrap_err();
        assert!(e.message.contains("never closed"), "{}", e.message);
        let e = parse("<a></a><b/>").unwrap_err();
        assert!(e.message.contains("root"), "{}", e.message);
    }
}
