#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordError {
    Unreadable(&'static str),
    Damaged(&'static str),
}

impl RecordError {
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Unreadable(reason) | Self::Damaged(reason) => reason,
        }
    }
}
