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
