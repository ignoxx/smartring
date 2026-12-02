//! YCBT ring protocol: framing, the allowlisted command set, and record decoders. No I/O.

pub mod command;
pub mod decode;
pub mod frame;

pub use command::{sync_plan, Command, History, Step, BLOCK};
pub use decode::{decode, ring_local, Item, DECODER_VERSION};
pub use frame::{crc16, encode, Frame};
