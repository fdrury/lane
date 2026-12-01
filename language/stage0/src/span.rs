/// A source location range. Lines and columns are 1-based, and `end_col` is
/// exclusive. `file` says which source file of a program the span is in:
/// 0 is the program's own file, and each module's body and `.liner` get
/// their own number when the program is loaded (`project.rs`), so every
/// diagnostic, at compile time or at run time, names the right file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Span {
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    pub file: u16,
}

impl Span {
    pub fn to(self, other: Span) -> Span {
        Span {
            line: self.line,
            col: self.col,
            end_line: other.end_line,
            end_col: other.end_col,
            file: self.file,
        }
    }

    /// Whether `inner` lies within this span, in the same file.
    pub fn contains(&self, inner: &Span) -> bool {
        self.file == inner.file
            && (self.line, self.col) <= (inner.line, inner.col)
            && (inner.end_line, inner.end_col) <= (self.end_line, self.end_col)
    }
}
