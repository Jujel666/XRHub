import Foundation
import Network
import Darwin

/// Гарантує, що continuation буде викликано рівно один раз.
final class Once: @unchecked Sendable {
    private var done = false
    private let lock = NSLock()
    func fire() -> Bool {
        lock.lock(); defer { lock.unlock() }
        if done { return false }
        done = true
        return true
    }
}

enum Net {
    /// Хост «живий», якщо порт прийняв з'єднання або чесно відмовив (ECONNREFUSED).
    static func probe(host: String, port: UInt16, timeout: TimeInterval = 2) async -> Bool {
        guard let p = NWEndpoint.Port(rawValue: port) else { return false }
        let conn = NWConnection(host: NWEndpoint.Host(host), port: p, using: .tcp)
        return await withCheckedContinuation { cont in
            let once = Once()
            let finish: (Bool) -> Void = { v in
                if once.fire() { conn.cancel(); cont.resume(returning: v) }
            }
            conn.stateUpdateHandler = { state in
                switch state {
                case .ready:
                    finish(true)
                case .waiting(let e), .failed(let e):
                    if case .posix(let code) = e, code == .ECONNREFUSED { finish(true) }
                    else if case .failed = state { finish(false) }
                default:
                    break
                }
            }
            conn.start(queue: .global())
            DispatchQueue.global().asyncAfter(deadline: .now() + timeout) { finish(false) }
        }
    }

    /// ICMP echo через SOCK_DGRAM (дозволено iOS без root). Windows може його блокувати — тоді просто false.
    static func ping(host: String, timeout: TimeInterval = 1.5) async -> Bool {
        await withCheckedContinuation { cont in
            DispatchQueue.global().async {
                cont.resume(returning: pingSync(host: host, timeout: timeout))
            }
        }
    }

    private static func pingSync(host: String, timeout: TimeInterval) -> Bool {
        let fd = socket(AF_INET, SOCK_DGRAM, IPPROTO_ICMP)
        guard fd >= 0 else { return false }
        defer { close(fd) }
        var tv = timeval(tv_sec: Int(timeout), tv_usec: Int32((timeout - floor(timeout)) * 1_000_000))
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))
        var addr = sockaddr_in()
        addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        addr.sin_family = sa_family_t(AF_INET)
        guard inet_pton(AF_INET, host, &addr.sin_addr) == 1 else { return false }
        var pkt: [UInt8] = [8, 0, 0, 0, 0x58, 0x52, 0, 1] + Array("xrhub-ping".utf8)
        var sum: UInt32 = 0
        stride(from: 0, to: pkt.count, by: 2).forEach { i in
            sum += UInt32(pkt[i]) << 8 | UInt32(i + 1 < pkt.count ? pkt[i + 1] : 0)
        }
        while sum >> 16 != 0 { sum = (sum & 0xFFFF) + (sum >> 16) }
        let cs = ~UInt16(sum)
        pkt[2] = UInt8(cs >> 8); pkt[3] = UInt8(cs & 0xFF)
        let sent = pkt.withUnsafeBytes { buf in
            withUnsafePointer(to: &addr) { ptr in
                ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                    sendto(fd, buf.baseAddress, buf.count, 0, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
                }
            }
        }
        guard sent == pkt.count else { return false }
        var buf = [UInt8](repeating: 0, count: 256)
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            var from = sockaddr_in()
            var len = socklen_t(MemoryLayout<sockaddr_in>.size)
            let n = withUnsafeMutablePointer(to: &from) { ptr in
                ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { recvfrom(fd, &buf, buf.count, 0, $0, &len) }
            }
            if n <= 0 { return false }
            guard from.sin_addr.s_addr == addr.sin_addr.s_addr else { continue }
            let off = (buf[0] >> 4) == 4 ? Int(buf[0] & 0x0F) * 4 : 0
            if n > off, buf[off] == 0 { return true }   // echo reply
        }
        return false
    }

    static func anyOpen(host: String, ports: [UInt16]) async -> Bool {
        await withTaskGroup(of: Bool.self) { group in
            for port in ports { group.addTask { await probe(host: host, port: port) } }
            for await ok in group where ok {
                group.cancelAll()
                return true
            }
            return false
        }
    }

    /// Один UDP-запит і одна відповідь. localPort = 30000, бо частина прошивок Marstek відповідає лише на нього.
    static func udpExchange(_ payload: Data, host: String, port: UInt16, localPort: UInt16?, timeout: TimeInterval) async throws -> Data {
        guard let p = NWEndpoint.Port(rawValue: port) else { throw HubError.bad("bad port") }
        let params = NWParameters.udp
        params.allowLocalEndpointReuse = true
        if let lp = localPort, let lport = NWEndpoint.Port(rawValue: lp) {
            params.requiredLocalEndpoint = .hostPort(host: .ipv4(.any), port: lport)
        }
        let conn = NWConnection(host: NWEndpoint.Host(host), port: p, using: params)
        return try await withCheckedThrowingContinuation { cont in
            let once = Once()
            let finish: (Result<Data, Error>) -> Void = { r in
                if once.fire() { conn.cancel(); cont.resume(with: r) }
            }
            conn.stateUpdateHandler = { state in
                switch state {
                case .ready:
                    conn.send(content: payload, completion: .contentProcessed { e in
                        if let e { finish(.failure(e)) }
                    })
                    conn.receiveMessage { data, _, _, e in
                        if let data, !data.isEmpty { finish(.success(data)) }
                        else { finish(.failure(e ?? HubError.bad("порожня відповідь"))) }
                    }
                case .failed(let e):
                    finish(.failure(e))
                default:
                    break
                }
            }
            conn.start(queue: .global())
            DispatchQueue.global().asyncAfter(deadline: .now() + timeout) { finish(.failure(HubError.timeout)) }
        }
    }

    /// Magic packet. Широкомовні пакети iOS пропускає лише з multicast-entitlement,
    /// якого немає в безкоштовного Apple ID, тому це «спроба», а надійний шлях — міст через «Команди».
    @discardableResult
    static func sendMagicPacket(mac: String, targets: [String], port: UInt16 = 9) -> Bool {
        let hex = mac.filter { $0.isHexDigit }
        guard hex.count == 12 else { return false }
        var macBytes: [UInt8] = []
        var i = hex.startIndex
        for _ in 0..<6 {
            let j = hex.index(i, offsetBy: 2)
            guard let b = UInt8(hex[i..<j], radix: 16) else { return false }
            macBytes.append(b)
            i = j
        }
        var packet = [UInt8](repeating: 0xFF, count: 6)
        for _ in 0..<16 { packet += macBytes }

        let fd = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP)
        guard fd >= 0 else { return false }
        defer { close(fd) }
        var yes: Int32 = 1
        setsockopt(fd, SOL_SOCKET, SO_BROADCAST, &yes, socklen_t(MemoryLayout<Int32>.size))

        var sentAny = false
        for target in targets where !target.isEmpty {
            var addr = sockaddr_in()
            addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
            addr.sin_family = sa_family_t(AF_INET)
            addr.sin_port = port.bigEndian
            guard inet_pton(AF_INET, target, &addr.sin_addr) == 1 else { continue }
            let n = packet.withUnsafeBytes { buf in
                withUnsafePointer(to: &addr) { ptr in
                    ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                        sendto(fd, buf.baseAddress, buf.count, 0, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
                    }
                }
            }
            if n == packet.count { sentAny = true }
        }
        return sentAny
    }
}
