import Foundation

struct TGResponse<T: Decodable>: Decodable {
    let ok: Bool
    let result: T?
    let description: String?
}

struct TGUpdate: Decodable {
    let update_id: Int
    let message: TGMessage?
}

struct TGMessage: Decodable {
    let chat: TGChat
    let text: String?
}

struct TGChat: Decodable {
    let id: Int64
}

enum Btn {
    static let wake = "⚡ Розбудити ПК"
    static let shutdown = "⏻ Вимкнути ПК"
    static let sleep = "😴 Сон"
    static let cancel = "↩️ Скасувати вимкнення"
    static let status = "📊 Стан"
    static let station = "🔋 Станція"
    static let power = "💡 Світло"
    static let keyboard: [[String]] = [[wake, shutdown], [status, station], [power, sleep], [cancel]]
}

final class Telegram {
    private let session: URLSession = {
        let c = URLSessionConfiguration.default
        c.timeoutIntervalForRequest = 70
        c.waitsForConnectivity = false
        return URLSession(configuration: c)
    }()

    private func url(_ token: String, _ method: String) -> URL? {
        URL(string: "https://api.telegram.org/bot\(token)/\(method)")
    }

    func getUpdates(token: String, offset: Int) async throws -> [TGUpdate] {
        guard let u = url(token, "getUpdates") else { throw HubError.bad("bad token") }
        var req = URLRequest(url: u)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.httpBody = try JSONSerialization.data(withJSONObject: [
            "offset": offset, "timeout": 50, "allowed_updates": ["message"],
        ])
        let (data, _) = try await session.data(for: req)
        let resp = try JSONDecoder().decode(TGResponse<[TGUpdate]>.self, from: data)
        guard resp.ok else { throw HubError.bad(resp.description ?? "Telegram error") }
        return resp.result ?? []
    }

    @discardableResult
    func send(token: String, chat: Int64, text: String, keyboard: Bool = true) async -> Bool {
        guard !token.isEmpty, chat != 0, let u = url(token, "sendMessage") else { return false }
        var body: [String: Any] = ["chat_id": chat, "text": text, "parse_mode": "HTML"]
        if keyboard {
            body["reply_markup"] = [
                "keyboard": Btn.keyboard.map { row in row.map { ["text": $0] } },
                "resize_keyboard": true,
                "is_persistent": true,
            ]
        }
        var req = URLRequest(url: u)
        req.httpMethod = "POST"
        req.timeoutInterval = 15
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.httpBody = try? JSONSerialization.data(withJSONObject: body)
        guard let (data, _) = try? await session.data(for: req),
              let resp = try? JSONDecoder().decode(TGResponse<TGMessageStub>.self, from: data) else { return false }
        return resp.ok
    }
}

struct TGMessageStub: Decodable {
    let message_id: Int
}
