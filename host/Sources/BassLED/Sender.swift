import Darwin
import Foundation

/// Sends "<level>,<pulse>,<fade_ms>" packets to the board over UDP.
final class Sender {
    private let fd: Int32
    private var addr = sockaddr_in()

    init(host: String, port: UInt16) throws {
        fd = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP)
        guard fd >= 0 else { throw SenderError.socket(errno) }

        var on: Int32 = 1
        setsockopt(fd, SOL_SOCKET, SO_BROADCAST, &on, socklen_t(MemoryLayout<Int32>.size))

        addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        addr.sin_family = sa_family_t(AF_INET)
        addr.sin_port = port.bigEndian
        guard inet_pton(AF_INET, host, &addr.sin_addr) == 1 else {
            close(fd)
            throw SenderError.badHost(host)
        }
    }

    deinit { close(fd) }

    private(set) var sent = 0
    private(set) var failed = 0
    private(set) var lastError: Int32 = 0

    /// Called once, the first time a send fails, with the errno.
    var onFirstError: ((Int32) -> Void)?

    func send(level: UInt8, pulse: Bool, fadeMs: Int) {
        let msg = "\(level),\(pulse ? 1 : 0),\(fadeMs)"
        let result = msg.withCString { ptr in
            withUnsafePointer(to: &addr) {
                $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { sa in
                    sendto(fd, ptr, strlen(ptr), 0, sa, socklen_t(MemoryLayout<sockaddr_in>.size))
                }
            }
        }
        if result < 0 {
            lastError = errno
            failed += 1
            if failed == 1 { onFirstError?(lastError) }
        } else {
            sent += 1
        }
    }
}

enum SenderError: Error, CustomStringConvertible {
    case socket(Int32)
    case badHost(String)

    var description: String {
        switch self {
        case .socket(let e): return "could not open UDP socket (errno \(e))"
        case .badHost(let h): return "not an IPv4 address: \(h)"
        }
    }
}
