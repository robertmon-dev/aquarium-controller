use super::{Alert, Notice, Subject};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Boot {
    pub id: u32,
    pub unexpected: bool,
    pub cause: Option<Subject>,
    pub debug: bool,
}

impl Boot {
    pub fn alert(self) -> Option<Alert> {
        self.unexpected.then_some(Alert {
            notice: Notice::ControllerRestarted,
            celsius: None,
            subject: self.cause,
            debug: self.debug,
        })
    }
}
