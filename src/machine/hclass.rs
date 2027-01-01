//! Husqvarna Viking H|Class 600E, over its USB cable. The machine doesn't
//! show up as a drive and reads no design file: a computer talks to it
//! ([`session`]), and sends stitches in a form of its own ([`stream`]).
//!
//! Sending never moves the machine. It keeps the design in its memory, and
//! someone presses Start on it; from then on it sews without the computer,
//! which may be asked how far it is but can't start, stop or move it.
//!
//! How it talks was worked out from the maker's software and the machine's
//! firmware, and checked on a 600E with firmware 1.09.02. No code of
//! theirs is here. The conversation isn't documented anywhere by the maker.

pub mod session;
pub mod sim;
pub mod stream;
#[cfg(test)]
mod tests;
#[cfg(feature = "usb-link")]
pub mod usb;

use super::protocol::ErrorHelp;

/// What the machine is on the USB bus.
pub const VENDOR: u16 = 0x1320;
pub const PRODUCT: u16 = 0x0001;

/// The machine's step, in design units (0.2 mm in 0.1 mm).
pub const STEP: f64 = 2.0;

/// A place in the machine's steps: x right, y up.
pub type At = (i32, i32);

/// The machine's own zero is this far from the stream's.
pub(crate) const ORIGIN: At = (800, 1300);

/// The hoops the machine knows. They share a center.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Hoop {
    Small,
    Medium,
    Large,
}

impl Hoop {
    pub const ALL: [Hoop; 3] = [Hoop::Small, Hoop::Medium, Hoop::Large];

    /// The machine's number for it, in its status and in a design.
    pub fn code(self) -> u8 {
        self as u8 + 1
    }

    pub fn from_code(code: u8) -> Option<Hoop> {
        Hoop::ALL.into_iter().find(|h| h.code() == code)
    }

    /// The field it sews, mm.
    pub fn size_mm(self) -> (f64, f64) {
        match self {
            Hoop::Small => (100.0, 100.0),
            Hoop::Medium => (130.0, 180.0),
            Hoop::Large => (160.0, 260.0),
        }
    }

    /// The center of every hoop, as the stream counts.
    pub const CENTER: At = (-400, -650);

    /// The corners of the field, as the stream counts.
    pub fn field(self) -> (At, At) {
        let (w, h) = self.size_mm();
        // (mm to half of a hoop's side in steps of 0.2 mm.)
        let (x, y) = ((w * 2.5) as i32, (h * 2.5) as i32);
        let c = Hoop::CENTER;
        ((c.0 - x, c.1 - y), (c.0 + x, c.1 + y))
    }

    pub fn holds(self, (x, y): At) -> bool {
        let (a, b) = self.field();
        (a.0..=b.0).contains(&x) && (a.1..=b.1).contains(&y)
    }
}

/// The longest stitch the maker's software sends, mm.
pub const LONGEST_MM: f64 = 7.0;
/// How fast it's asked to sew unless told otherwise, stitches a minute.
pub const DEFAULT_RPM: u16 = 400;
/// Colors in a design.
pub const MAX_PARTS: usize = 99;
/// Stitches in one part: a color with more is sent as two, and the machine
/// stops between them as for a change of thread.
pub const PART_STITCHES: usize = 8000;
/// The machine has 1 MB for a design.
pub const MAX_BYTES: usize = 900_000;

/// What to do about the number the machine's own display shows (E6).
/// `None` for 0.
pub fn notice_help(code: u8) -> Option<ErrorHelp> {
    let e = |title, description, steps| ErrorHelp { title, description, steps, informational: false, rollback: None };
    const START: &str = "Press Start on the machine.";
    Some(match code {
        0 => return None,
        1 => e(
            "Safety error",
            "The machine sensed something wrong where it sews.",
            &["Turn the machine off.", "Remove the tangled thread, then turn it on again."],
        ),
        2 => e("Bobbin winder safety stop", "The bobbin winder's safety device stopped it.", &["Check whether the thread is tangled."]),
        4 => e("Buttonhole lever", "The buttonhole lever is down.", &["Raise the buttonhole lever."]),
        6 => e(
            "Upper thread",
            "The top thread broke or came out.",
            &["Rethread the top thread, with the presser foot up.", "Lower the presser foot, and hold the thread's end lightly.", START],
        ),
        7 => e("Bobbin thread", "The bobbin thread broke or ran out.", &["Wind a bobbin and put it in.", START]),
        8 => e(
            "The needle is down",
            "The needle needs to be up before the machine can go on.",
            &["Press the needle position button to raise the needle."],
        ),
        9 => e("Presser foot", "The presser foot is up.", &["Lower the presser foot.", START]),
        10 | 12 => e("Wrong frame", "This embroidery frame can't sew this design.", &["Use a frame the design fits in."]),
        15 => e("Design data", "The machine can't read the design it has.", &["Send the design again."]),
        16 => e("Thread cutter", "The machine couldn't cut the thread.", &["Turn the machine off, raise the needle, then turn it on again."]),
        _ => e("Restart the machine", "Something went wrong inside the machine.", &["Turn the machine off, then on again."]),
    })
}
