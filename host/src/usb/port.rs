//! Finding and opening the board's USB serial port.

use std::time::Duration;

use anyhow::{Context, bail};
use serialport::{SerialPort, SerialPortInfo, SerialPortType};

pub const BAUD: u32 = 115_200;

/// USB-serial chips found on ESP8266/ESP32 boards: (vendor, product, name).
pub const KNOWN_CHIPS: &[(u16, u16, &str)] = &[
    (0x1a86, 0x7523, "CH340"),
    (0x1a86, 0x55d4, "CH9102"),
    (0x10c4, 0xea60, "CP2102"),
    (0x0403, 0x6001, "FTDI"),
];

/// A serial port that looks like a board.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub path: String,
    /// The USB chip, when it is one we know.
    pub chip: Option<&'static str>,
}

/// Picks likely boards from the system's serial ports, known chips first.
/// On macOS each port shows up as /dev/tty.* and /dev/cu.*; only cu.* is
/// kept, because opening tty.* waits for a modem signal.
pub fn candidates(ports: &[SerialPortInfo]) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = ports
        .iter()
        .filter(|p| !p.port_name.starts_with("/dev/tty."))
        .filter_map(|p| {
            let chip = match &p.port_type {
                SerialPortType::UsbPort(usb) => KNOWN_CHIPS
                    .iter()
                    .find(|(v, pid, _)| *v == usb.vid && *pid == usb.pid)
                    .map(|(_, _, name)| *name),
                _ => None,
            };
            let usb_serial_name = ["usbserial", "wchusbserial", "SLAB_USBtoUART", "usbmodem"]
                .iter()
                .any(|n| p.port_name.contains(n));
            (chip.is_some() || usb_serial_name).then(|| Candidate {
                path: p.port_name.clone(),
                chip,
            })
        })
        .collect();
    out.sort_by_key(|c| (c.chip.is_none(), c.path.clone()));
    out
}

/// The port to use: `explicit` if given, otherwise the only (or first
/// known-chip) board found.
pub fn find(explicit: Option<&str>) -> anyhow::Result<Candidate> {
    if let Some(path) = explicit {
        return Ok(Candidate {
            path: path.to_string(),
            chip: None,
        });
    }
    let ports = serialport::available_ports().context("could not list serial ports")?;
    match candidates(&ports).into_iter().next() {
        Some(c) => Ok(c),
        None => bail!(
            "no board found on USB. Plug it in with a data cable (charge-only cables don't \
             work), or name the port with --serial /dev/cu.xxx"
        ),
    }
}

/// Opens the port without resetting the board: on NodeMCU-style boards the
/// DTR and RTS lines drive reset and boot mode, so both are kept off.
pub fn open(path: &str) -> anyhow::Result<Box<dyn SerialPort>> {
    let mut port = serialport::new(path, BAUD)
        .timeout(Duration::from_millis(50))
        .dtr_on_open(false)
        .open()
        .with_context(|| {
            format!(
                "could not open {path}. Is another program (mpremote, a serial monitor) using it?"
            )
        })?;
    port.write_request_to_send(false)?;
    port.write_data_terminal_ready(false)?;
    Ok(port)
}
