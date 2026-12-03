import Foundation

/// Клієнт агента на ПК (pc-agent/agent.py, порт 8765).
enum Agent {
    private static var base: String { "http://\(Cfg.pcIP):\(Cfg.agentPort)" }

    private static func request(_ path: String, method: String = "GET", body: [String: Any]? = nil, timeout: TimeInterval = 3) async throws -> (Int, [String: Any]) {
        guard let url = URL(string: base + path) else { throw HubError.bad("bad url") }
        var req = URLRequest(url: url)
        req.httpMethod = method
        req.timeoutInterval = timeout
        if let body {
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
            req.httpBody = try JSONSerialization.data(withJSONObject: body)
        }
        if !Cfg.agentToken.isEmpty { req.setValue(Cfg.agentToken, forHTTPHeaderField: "X-Token") }
        let (data, resp) = try await URLSession.shared.data(for: req)
        let code = (resp as? HTTPURLResponse)?.statusCode ?? 0
        let obj = (try? JSONSerialization.jsonObject(with: data) as? [String: Any]) ?? [:]
        return (code, obj)
    }

    /// nil — агента не видно; інакше чи прив'язаний він до когось.
    static func ping() async -> Bool? {
        guard let (code, obj) = try? await request("/ping", timeout: 2), code == 200 else { return nil }
        return obj["paired"] as? Bool ?? false
    }

    /// Забирає токен (агент віддає його один раз, протягом 15 хв після першого запуску).
    static func pair() async -> Bool {
        guard let (code, obj) = try? await request("/pair"), code == 200,
              let token = obj["token"] as? String, !token.isEmpty else { return false }
        Cfg.agentToken = token
        return true
    }

    static func power(_ action: String) async throws {
        guard !Cfg.agentToken.isEmpty else { throw HubError.bad("агент на ПК не прив'язаний") }
        let (code, obj) = try await request("/power", method: "POST", body: ["action": action])
        if code == 401 {
            Cfg.agentToken = ""
            throw HubError.bad("агент на ПК не впізнав токен; перезапусти агента, і XR прив'яжеться знову")
        }
        guard code == 200 else { throw HubError.bad(obj["error"] as? String ?? "HTTP \(code)") }
    }
}
