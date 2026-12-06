//! bass-led host: captures the Mac's audio, finds bass hits, and drives an
//! ESP8266 LED over UDP. The binary in `main.rs` wires these modules together.

pub mod audio;
pub mod board;
pub mod config;
pub mod dsp;
pub mod engine;
pub mod listen;
pub mod net;
pub mod tui;
pub mod usb;
