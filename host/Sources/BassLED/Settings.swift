import Foundation

enum Mode: String {
    case pulse, level, both
}

/// Tunable values. Shared between the audio queue and the keyboard thread,
/// so every access goes through `Settings.shared` with a lock.
struct Settings {
    var host = "255.255.255.255"
    var port: UInt16 = 4210
    var lowHz = 40.0
    var highHz = 150.0
    var sensitivity = 1.4
    var cooldownMs = 120.0
    var fadeMs = 150
    var delayMs = 200.0
    var mode = Mode.both

    static let usage = """
    Usage: bass-led [options]

      --host <ip>          Board IP, or 255.255.255.255 to broadcast (default)
      --port <n>           UDP port (default 4210)
      --low <hz>           Bass range start (default 40)
      --high <hz>          Bass range end (default 150)
      --sensitivity <x>    Hit when bass > x * recent average (default 1.4)
      --cooldown <ms>      Minimum time between hits (default 120)
      --fade <ms>          Flash fade-out time (default 150)
      --delay <ms>         Delay LED to match Bluetooth audio (default 200)
      --mode <m>           pulse | level | both (default both)

    Live keys while running:
      ↑ / ↓   sensitivity     ← / →   delay
      [ / ]   fade time       - / =   bass high cutoff
      m       cycle mode      q       quit
    """

    static func parse(_ args: [String]) -> Settings {
        var s = Settings()
        var i = 0
        func next() -> String {
            i += 1
            guard i < args.count else { fail("missing value for \(args[i - 1])") }
            return args[i]
        }
        func num(_ v: String) -> Double {
            guard let d = Double(v) else { fail("not a number: \(v)") }
            return d
        }
        while i < args.count {
            switch args[i] {
            case "--host": s.host = next()
            case "--port": s.port = UInt16(num(next()))
            case "--low": s.lowHz = num(next())
            case "--high": s.highHz = num(next())
            case "--sensitivity": s.sensitivity = num(next())
            case "--cooldown": s.cooldownMs = num(next())
            case "--fade": s.fadeMs = Int(num(next()))
            case "--delay": s.delayMs = num(next())
            case "--mode":
                let v = next()
                guard let m = Mode(rawValue: v) else { fail("unknown mode: \(v)") }
                s.mode = m
            case "-h", "--help":
                print(usage)
                exit(0)
            default:
                fail("unknown option: \(args[i])")
            }
            i += 1
        }
        if s.lowHz >= s.highHz { fail("--low must be below --high") }
        return s
    }

    private static func fail(_ msg: String) -> Never {
        FileHandle.standardError.write(Data("bass-led: \(msg)\n\n\(usage)\n".utf8))
        exit(2)
    }
}

final class SharedSettings: @unchecked Sendable {
    private let lock = NSLock()
    private var value: Settings

    init(_ value: Settings) { self.value = value }

    func get() -> Settings {
        lock.lock(); defer { lock.unlock() }
        return value
    }

    func update(_ change: (inout Settings) -> Void) {
        lock.lock(); defer { lock.unlock() }
        change(&value)
    }
}
