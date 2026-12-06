import Foundation

let sampleRate = 24_000 // plenty for bass, and half the work of 48 kHz

let settings = SharedSettings(Settings.parse(Array(CommandLine.arguments.dropFirst())))
let start = settings.get()

let sender: Sender
do {
    sender = try Sender(host: start.host, port: start.port)
} catch {
    FileHandle.standardError.write(Data("bass-led: \(error)\n".utf8))
    exit(1)
}

let detector = BassDetector(sampleRate: Double(sampleRate))
let keyboard = Keyboard()
let sendQueue = DispatchQueue(label: "bass-led.send", qos: .userInteractive)

var hits = 0
var lastLevel: UInt8 = 0
var lastStatus = Date.distantPast

func printStatus(_ s: Settings) {
    // Kept under ~70 columns: a line that wraps can't be redrawn in place.
    let bars = Int(lastLevel) * 12 / 255
    let meter = String(repeating: "█", count: bars) + String(repeating: "·", count: 12 - bars)
    let net = sendQueue.sync {
        sender.failed > 0
            ? "ERR \(sender.failed): \(String(cString: strerror(sender.lastError)))"
            : (sender.sent > 0 ? "net ok" : "net -")
    }
    let line = String(
        format: "\r\u{1B}[2K%@ hits %d  sens %.2f  %.0f-%.0fHz  fade %d  dly %.0f  %@%@",
        meter, hits, s.sensitivity, s.lowHz, s.highHz, s.fadeMs, s.delayMs,
        s.mode == .both ? "" : s.mode.rawValue + "  ", net
    )
    FileHandle.standardOutput.write(Data(line.utf8))
}

sender.onFirstError = { code in
    FileHandle.standardError.write(Data("""
    \nbass-led: cannot send to \(start.host): \(String(cString: strerror(code)))
      If it says "No route to host", macOS is blocking local network access.
      Allow your terminal app in System Settings → Privacy & Security → Local Network,
      then quit and reopen that app.\n
    """.utf8))
}

func quit() -> Never {
    keyboard.restore()
    print("\nbye")
    exit(0)
}

let capture = AudioCapture(sampleRate: sampleRate) { samples in
    // Runs on the audio queue.
    let s = settings.get()
    for frame in detector.process(samples, settings: s) {
        if frame.hit { hits += 1 }
        lastLevel = frame.level
        let level: UInt8 = s.mode == .pulse ? 0 : frame.level
        let pulse = s.mode == .level ? false : frame.hit
        sendQueue.asyncAfter(deadline: .now() + s.delayMs / 1000) {
            sender.send(level: level, pulse: pulse, fadeMs: s.fadeMs)
        }
    }
    if Date().timeIntervalSince(lastStatus) > 0.1 {
        lastStatus = Date()
        printStatus(s)
    }
}

keyboard.start { key in
    settings.update { s in
        switch key {
        case .up: s.sensitivity = min(s.sensitivity + 0.05, 5)
        case .down: s.sensitivity = max(s.sensitivity - 0.05, 1.0)
        case .right: s.delayMs = min(s.delayMs + 10, 1000)
        case .left: s.delayMs = max(s.delayMs - 10, 0)
        case .char("]"): s.fadeMs = min(s.fadeMs + 10, 1000)
        case .char("["): s.fadeMs = max(s.fadeMs - 10, 10)
        case .char("="): s.highHz = min(s.highHz + 10, 300)
        case .char("-"): s.highHz = max(s.highHz - 10, s.lowHz + 10)
        case .char("m"):
            s.mode = s.mode == .both ? .pulse : s.mode == .pulse ? .level : .both
        case .char("q"): quit()
        default: break
        }
    }
}

signal(SIGINT) { _ in quit() }

print("bass-led → \(start.host):\(start.port)  (keys: ↑↓ sens, ←→ delay, [] fade, -= bass, m mode, q quit)")

Task {
    do {
        try await capture.start()
    } catch {
        keyboard.restore()
        FileHandle.standardError.write(Data("""
        bass-led: could not start audio capture: \(error)
        Allow your terminal app in System Settings → Privacy & Security →
        Screen & System Audio Recording, then run again.

        """.utf8))
        exit(1)
    }
}

dispatchMain()
