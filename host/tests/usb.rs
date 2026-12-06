//! USB tools without a board: the raw REPL against a fake serial port,
//! Python quoting, .env reading, and picking the serial port.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::time::Duration;

use serialport::{SerialPortInfo, SerialPortType, UsbPortInfo};

use bass_led::usb::commands::{BootStatus, boot_status};
use bass_led::usb::firmware;
use bass_led::usb::port::{Candidate, candidates};
use bass_led::usb::raw_repl::{PythonError, RawRepl, py_bytes, py_str};
use bass_led::usb::wifi::{WifiConfig, find_env_file, parse_env};

/// A serial port that answers with scripted bytes and records what was written.
#[derive(Default)]
struct Fake {
    replies: VecDeque<u8>,
    written: Vec<u8>,
}

impl Fake {
    fn with(replies: &[&[u8]]) -> Fake {
        Fake {
            replies: replies.concat().into(),
            written: Vec::new(),
        }
    }
}

impl Read for Fake {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.replies.pop_front() {
            Some(b) => {
                buf[0] = b;
                Ok(1)
            }
            None => Err(io::Error::new(io::ErrorKind::TimedOut, "no data")),
        }
    }
}

impl Write for Fake {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn repl(replies: &[&[u8]]) -> RawRepl<Fake> {
    let mut r = RawRepl::new(Fake::with(replies));
    r.timeout = Duration::from_millis(200);
    r.pace = Duration::ZERO;
    r.boot_wait = Duration::from_millis(500);
    r
}

const BANNER: &[u8] = b"raw REPL; CTRL-B to exit\r\n>";
const DONE: &[u8] = b"OK\x04\x04>";

#[test]
fn enters_the_raw_repl_past_app_output() {
    let mut r = repl(&[b"main: 2s packets=90\r\nmain: stopped\r\n>>> ", BANNER]);
    r.enter().unwrap();
    let written = r.into_inner().written;
    assert!(written.contains(&0x03), "interrupts the app with Ctrl-C");
    assert!(written.contains(&0x01), "enters raw mode with Ctrl-A");
}

/// A board that is busy starting up: it ignores the first Ctrl-A.
struct Booting {
    ctrl_a_seen: usize,
    reply: VecDeque<u8>,
}

impl Read for Booting {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.reply.pop_front() {
            Some(b) if self.ctrl_a_seen >= 2 => {
                buf[0] = b;
                Ok(1)
            }
            Some(b) => {
                self.reply.push_front(b);
                Err(io::Error::new(io::ErrorKind::TimedOut, "booting"))
            }
            None => Err(io::Error::new(io::ErrorKind::TimedOut, "no data")),
        }
    }
}

impl Write for Booting {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.ctrl_a_seen += buf.iter().filter(|&&b| b == 0x01).count();
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn enter_tries_again_while_the_board_boots() {
    let mut r = RawRepl::new(Booting {
        ctrl_a_seen: 0,
        reply: BANNER.to_vec().into(),
    });
    r.timeout = Duration::from_millis(150);
    r.boot_wait = Duration::from_secs(2);
    r.enter().unwrap();
    assert!(r.into_inner().ctrl_a_seen >= 2);
}

#[test]
fn enter_fails_when_the_board_is_silent() {
    let mut r = repl(&[]);
    let err = r.enter().unwrap_err();
    assert!(format!("{err:#}").contains("MicroPython"));
}

#[test]
fn ignores_a_second_banner_after_entering() {
    let mut r = repl(&[BANNER, BANNER]);
    r.enter().unwrap();
    assert!(
        r.into_inner().replies.is_empty(),
        "the second banner is read and thrown away"
    );
}

#[test]
fn runs_code_and_returns_its_output() {
    let mut r = repl(&[b"OK", b"2\r\n", b"\x04", b"\x04>"]);
    assert_eq!(r.exec("print(1+1)").unwrap(), "2");
    let written = r.into_inner().written;
    assert!(written.starts_with(b"print(1+1)"));
    assert_eq!(written.last(), Some(&0x04), "Ctrl-D runs it");
}

#[test]
fn python_errors_come_back_as_errors() {
    let mut r = repl(&[
        b"OK\x04",
        b"Traceback (most recent call last):\r\nNameError: name 'x' isn't defined\r\n",
        b"\x04>",
    ]);
    let err = r.exec("x").unwrap_err();
    let py = err.downcast_ref::<PythonError>().expect("a PythonError");
    assert!(py.0.contains("NameError"));
}

#[test]
fn times_out_instead_of_hanging() {
    let mut r = repl(&[b"OK"]);
    assert!(r.exec("while True: pass").is_err());
}

#[test]
fn writes_a_file_in_chunks_and_checks_its_size() {
    let data = vec![b'a'; 500];
    // open, 3 chunks (192+192+116), close, then the size check.
    let mut replies: Vec<&[u8]> = vec![DONE; 5];
    replies.push(b"OK500\r\n\x04\x04>");
    let mut r = repl(&replies);
    r.write_file("main.py", &data).unwrap();
    let written = String::from_utf8(r.into_inner().written).unwrap();
    assert!(written.contains("f=open('main.py','wb')"));
    assert_eq!(written.matches("w(b'").count(), 3);
}

#[test]
fn a_short_file_on_the_board_is_an_error() {
    let mut replies: Vec<&[u8]> = vec![DONE; 3];
    replies.push(b"OK7\r\n\x04\x04>");
    let mut r = repl(&replies);
    let err = r.write_file("main.py", b"0123456789").unwrap_err();
    assert!(err.to_string().contains("expected 10"));
}

#[test]
fn quotes_python_strings() {
    assert_eq!(py_str("plain"), "'plain'");
    assert_eq!(py_str("it's"), r"'it\'s'");
    assert_eq!(py_str(r"back\slash"), r"'back\\slash'");
    assert_eq!(py_str("tab\there"), r"'tab\there'");
    assert_eq!(py_str("kafé Wi-Fi 🎵"), "'kafé Wi-Fi 🎵'", "UTF-8 is kept");
    assert_eq!(py_str("bell\u{7}"), r"'bell\x07'");
}

#[test]
fn quotes_python_bytes() {
    assert_eq!(py_bytes(b"a'b\\c\n\x00\xff"), r"b'a\'b\\c\n\x00\xff'");
}

#[test]
fn writes_config_py() {
    let w = WifiConfig::new(
        "Milo's \"Wi-Fi\"".into(),
        r"p\ss'word".into(),
        Some("4211".into()),
        "test".into(),
    )
    .unwrap();
    let py = w.config_py();
    assert!(py.contains(r#"WIFI_SSID = 'Milo\'s "Wi-Fi"'"#));
    assert!(py.contains(r"WIFI_PASSWORD = 'p\\ss\'word'"));
    assert!(py.contains("UDP_PORT = 4211"));
}

#[test]
fn never_shows_the_password_in_debug_output() {
    let w = WifiConfig::new("net".into(), "hunter2".into(), None, "test".into()).unwrap();
    let shown = format!("{w:?}");
    assert!(!shown.contains("hunter2"));
    assert_eq!(w.udp_port, 4210);
}

#[test]
fn reads_env_files() {
    let vars = parse_env(
        "# Wi-Fi\nexport WIFI_SSID=\"Home Net\"\nWIFI_PASSWORD='a=b c'\n\nUDP_PORT = 4210\njunk line\n",
    );
    assert_eq!(
        vars,
        vec![
            ("WIFI_SSID".into(), "Home Net".into()),
            ("WIFI_PASSWORD".into(), "a=b c".into()),
            ("UDP_PORT".into(), "4210".into()),
        ]
    );
}

#[test]
fn finds_env_in_a_parent_folder() {
    let root = std::env::temp_dir().join(format!("bass-led-env-{}", std::process::id()));
    let deep = root.join("host").join("src");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(root.join(".env"), "WIFI_SSID=x\n").unwrap();
    assert_eq!(find_env_file(&deep), Some(root.join(".env")));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn knows_the_built_in_firmware_version() {
    assert_eq!(
        firmware::version_in("x = 1\nFW_VERSION = \"1.2.3\"\n"),
        Some("1.2.3".into())
    );
    assert_eq!(firmware::version_in("print('hi')"), None);
    assert_eq!(firmware::version(), "0.3.0");
}

fn usb(name: &str, vid: u16, pid: u16) -> SerialPortInfo {
    SerialPortInfo {
        port_name: name.into(),
        port_type: SerialPortType::UsbPort(UsbPortInfo {
            vid,
            pid,
            serial_number: None,
            manufacturer: None,
            product: None,
        }),
    }
}

#[test]
fn picks_the_board_among_serial_ports() {
    let ports = vec![
        SerialPortInfo {
            port_name: "/dev/cu.Bluetooth-Incoming-Port".into(),
            port_type: SerialPortType::Unknown,
        },
        usb("/dev/tty.usbserial-1120", 0x1a86, 0x7523),
        usb("/dev/cu.usbserial-1120", 0x1a86, 0x7523),
        usb("/dev/cu.usbmodem2101", 0x2e8a, 0x0005),
    ];
    assert_eq!(
        candidates(&ports),
        vec![
            Candidate {
                path: "/dev/cu.usbserial-1120".into(),
                chip: Some("CH340"),
            },
            Candidate {
                path: "/dev/cu.usbmodem2101".into(),
                chip: None,
            },
        ]
    );
}

#[test]
fn waits_for_the_whole_ip_line() {
    let partial = "soft reboot\r\nboot: connecting to Home\r\nboot: connected, IP 10.211.43.17";
    assert_eq!(boot_status(partial), BootStatus::Starting);
    let whole = format!("{partial}9\r\nmain: bass-led 0.3.0 listening");
    assert_eq!(
        boot_status(&whole),
        BootStatus::Connected("10.211.43.179".parse().unwrap())
    );
}

#[test]
fn notices_a_wifi_timeout() {
    let text = "boot: connecting to Home\r\nboot: Wi-Fi timeout, check SSID/password\r\n";
    assert_eq!(boot_status(text), BootStatus::WifiFailed);
}
