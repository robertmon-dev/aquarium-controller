use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};

use aquarium_core::domain::supervision::LoopName;
use aquarium_core::ports::outbound::StallRecord;

const MAGIC: u32 = 0x5354_4c4c;

#[derive(Clone, Copy)]
#[repr(C)]
struct StallNote {
    magic: u32,
    code: u32,
}

const EMPTY: StallNote = StallNote { magic: 0, code: 0 };

#[link_section = ".rtc_noinit"]
static mut NOTE: StallNote = EMPTY;

pub struct RtcStallRecord;

impl RtcStallRecord {
    pub(crate) fn take() -> Option<LoopName> {
        let note = unsafe { read_volatile(addr_of!(NOTE)) };
        unsafe { write_volatile(addr_of_mut!(NOTE), EMPTY) };
        if note.magic != MAGIC {
            return None;
        }
        u8::try_from(note.code).ok().and_then(LoopName::from_code)
    }
}

impl StallRecord for RtcStallRecord {
    fn save(&mut self, name: LoopName) {
        let note = StallNote {
            magic: MAGIC,
            code: u32::from(name.code()),
        };
        unsafe { write_volatile(addr_of_mut!(NOTE), note) };
    }

    fn clear(&mut self) {
        unsafe { write_volatile(addr_of_mut!(NOTE), EMPTY) };
    }
}
