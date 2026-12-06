use bass_led::net::protocol::LedPacket;

#[test]
fn encodes_like_the_firmware_expects() {
    let p = LedPacket {
        level: 96,
        pulse: true,
        fade_ms: 150,
    };
    assert_eq!(p.encode(), "96,1,150");
}

#[test]
fn round_trips() {
    for p in [
        LedPacket {
            level: 0,
            pulse: false,
            fade_ms: 10,
        },
        LedPacket {
            level: 255,
            pulse: true,
            fade_ms: 1000,
        },
    ] {
        assert_eq!(LedPacket::decode(&p.encode()), Some(p));
    }
}

#[test]
fn rejects_garbage() {
    assert_eq!(LedPacket::decode("abc"), None);
    assert_eq!(LedPacket::decode("300,1,150"), None); // level must fit in a byte
    assert_eq!(LedPacket::decode("10,2,150"), None);
}
