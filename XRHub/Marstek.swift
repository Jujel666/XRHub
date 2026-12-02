import Foundation

struct StationInfo {
    var soc: Int?
    var batPower: Double?
    var gridPower: Double?
    var backupPower: Double?
    var temp: Double?
    var source: String
    var at: Date

    /// 0–100 % по корисній частині ємності, вище ліміту розряду.
    func usable(limit: Int) -> Int? {
        guard let soc else { return nil }
        let span = Double(100 - limit)
        guard span > 0 else { return soc }
        return Int(((Double(soc - limit) / span) * 100).rounded()).clamped(0, 100)
    }
}

extension Comparable {
    func clamped(_ lo: Self, _ hi: Self) -> Self { min(max(self, lo), hi) }
}

private func num(_ v: Any?) -> Double? {
    switch v {
    case let d as Double: return d
    case let i as Int: return Double(i)
    case let n as NSNumber: return n.doubleValue
    case let s as String: return Double(s)
    default: return nil
    }
}

/// Прошивка 148 крихка: один запит за раз, пауза ≥2.5 с, без повторів.
actor MarstekClient {
    private var nextId = 1
    private var lastCall = Date.distantPast
    private let minInterval: TimeInterval = 2.5

    func call(_ method: String, params: [String: Any] = ["id": 0], host: String, port: UInt16 = 30000) async throws -> [String: Any] {
        let wait = minInterval - Date().timeIntervalSince(lastCall)
        if wait > 0 { try await Task.sleep(nanoseconds: UInt64(wait * 1_000_000_000)) }
        let id = nextId
        nextId += 1
        let body = try JSONSerialization.data(withJSONObject: ["id": id, "method": method, "params": params])
        defer { lastCall = Date() }
        let reply = try await Net.udpExchange(body, host: host, port: port, localPort: 30000, timeout: 4)
        guard let obj = try JSONSerialization.jsonObject(with: reply) as? [String: Any] else {
            throw HubError.bad("не JSON")
        }
        if let err = obj["error"] { throw HubError.bad("\(err)") }
        return obj["result"] as? [String: Any] ?? [:]
    }

    /// Напряму зі станції: ES.GetStatus, потім Bat.GetStatus (температура).
    func readDirect(host: String) async throws -> StationInfo {
        let es = try await call("ES.GetStatus", host: host)
        var info = StationInfo(
            soc: num(es["bat_soc"]).map { Int($0) },
            batPower: num(es["bat_power"]),
            gridPower: num(es["ongrid_power"]),
            backupPower: num(es["offgrid_power"]),
            temp: nil, source: "станція напряму", at: Date())
        if let bat = try? await call("Bat.GetStatus", host: host) {
            info.temp = num(bat["bat_temp"])
            if info.soc == nil { info.soc = num(bat["soc"]).map { Int($0) } }
        }
        return info
    }
}

enum Gateway {
    /// Шлюз на ПК (/api/state) вже опитує станцію; коли він працює, станцію напряму не чіпаємо.
    static func read(baseURL: String) async throws -> StationInfo {
        guard let url = URL(string: baseURL.trimmingCharacters(in: CharacterSet(charactersIn: "/ ")) + "/api/state") else {
            throw HubError.bad("bad url")
        }
        var req = URLRequest(url: url)
        req.timeoutInterval = 4
        let (data, _) = try await URLSession.shared.data(for: req)
        guard let obj = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw HubError.bad("не JSON")
        }
        let s = (obj["summary"] as? [String: Any]) ?? obj
        func pick(_ keys: String...) -> Double? {
            for k in keys { if let v = num(s[k]) { return v } }
            return nil
        }
        return StationInfo(
            soc: pick("soc", "bat_soc").map { Int($0) },
            batPower: pick("bat_power", "battery_power"),
            gridPower: pick("ongrid_power", "grid_power"),
            backupPower: pick("offgrid_power", "backup_power"),
            temp: pick("bat_temp", "temp", "temperature"),
            source: "шлюз на ПК", at: Date())
    }
}
