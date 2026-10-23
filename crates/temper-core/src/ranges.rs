/// A byte position, deliberately distinct from a character index.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct ByteOffset(usize);

impl ByteOffset {
    pub const fn new(bytes: usize) -> Self {
        Self(bytes)
    }
    pub const fn get(self) -> usize {
        self.0
    }
}

/// An exclusive byte range checked against one captured evidence buffer's size.
/// UTF-8 codepoint boundaries are a separate encoding invariant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ByteSpan {
    start: ByteOffset,
    end: ByteOffset,
}

impl ByteSpan {
    pub fn new(start: ByteOffset, end: ByteOffset, source_length: usize) -> Option<Self> {
        crate::valid_range(start.get(), end.get(), source_length).then_some(Self { start, end })
    }
    pub const fn start(self) -> ByteOffset {
        self.start
    }
    pub const fn end(self) -> ByteOffset {
        self.end
    }
}
