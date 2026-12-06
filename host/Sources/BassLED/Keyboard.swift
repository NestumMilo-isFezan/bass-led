import Darwin
import Foundation

enum Key {
    case up, down, left, right, char(Character)
}

/// Reads single key presses from the terminal without waiting for Enter.
final class Keyboard {
    private var original = termios()
    private var active = false

    func start(onKey: @escaping (Key) -> Void) {
        guard isatty(STDIN_FILENO) == 1 else { return }
        tcgetattr(STDIN_FILENO, &original)
        var raw = original
        raw.c_lflag &= ~tcflag_t(ICANON | ECHO)
        tcsetattr(STDIN_FILENO, TCSANOW, &raw)
        active = true

        Thread {
            var buf = [UInt8](repeating: 0, count: 8)
            while true {
                let n = read(STDIN_FILENO, &buf, buf.count)
                if n <= 0 { return }
                if n >= 3, buf[0] == 0x1B, buf[1] == UInt8(ascii: "[") {
                    switch buf[2] {
                    case UInt8(ascii: "A"): onKey(.up)
                    case UInt8(ascii: "B"): onKey(.down)
                    case UInt8(ascii: "C"): onKey(.right)
                    case UInt8(ascii: "D"): onKey(.left)
                    default: break
                    }
                } else {
                    onKey(.char(Character(UnicodeScalar(buf[0]))))
                }
            }
        }.start()
    }

    func restore() {
        if active { tcsetattr(STDIN_FILENO, TCSANOW, &original) }
    }
}
