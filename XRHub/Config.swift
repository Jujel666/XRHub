import Foundation

/// Усі налаштування живуть у UserDefaults; SettingsView редагує їх через @AppStorage з тими самими ключами.
enum Key {
    static let botToken = "botToken"
    static let ownerChat = "ownerChatId"
    static let pairCode = "pairingCode"
    static let tgOffset = "tgOffset"
    static let pcIP = "pcIP"
    static let pcMAC = "pcMAC"
    static let broadcast = "broadcast"
    static let pcPorts = "pcPorts"
    static let marstekIP = "marstekIP"
    static let gatewayURL = "gatewayURL"
    static let wakeShortcut = "wakeShortcut"
    static let useShortcut = "useShortcut"
    static let notifyDelay = "notifyDelayMin"
    static let dodLimit = "dodLimit"
    static let notifyPower = "notifyPower"
    static let agentPort = "agentPort"
    static let agentToken = "agentToken"
    static let outageStart = "outageStart"
    static let outageNotified = "outageNotified"
}

enum Defaults {
    static let values: [String: Any] = [
        Key.pcIP: "192.168.1.3",
        Key.pcMAC: "",
        Key.broadcast: "192.168.1.255",
        Key.pcPorts: "7680,445,3389,8080,135",
        Key.marstekIP: "192.168.1.2",
        Key.gatewayURL: "http://192.168.1.3:8080",
        Key.wakeShortcut: "Розбудити ПК",
        Key.useShortcut: true,
        Key.notifyDelay: 1,
        Key.dodLimit: 22,
        Key.notifyPower: true,
        Key.agentPort: 8765,
    ]

    static func register() {
        UserDefaults.standard.register(defaults: values)
        if UserDefaults.standard.string(forKey: Key.pairCode) == nil {
            UserDefaults.standard.set(String(Int.random(in: 100_000...999_999)), forKey: Key.pairCode)
        }
    }
}

enum Cfg {
    private static var d: UserDefaults { .standard }
    static var token: String { (d.string(forKey: Key.botToken) ?? "").trimmingCharacters(in: .whitespacesAndNewlines) }
    static var owner: Int64 {
        get { Int64(d.integer(forKey: Key.ownerChat)) }
        set { d.set(Int(newValue), forKey: Key.ownerChat) }
    }
    static var pairCode: String { d.string(forKey: Key.pairCode) ?? "" }
    static var tgOffset: Int {
        get { d.integer(forKey: Key.tgOffset) }
        set { d.set(newValue, forKey: Key.tgOffset) }
    }
    static var pcIP: String { d.string(forKey: Key.pcIP) ?? "" }
    static var pcMAC: String { d.string(forKey: Key.pcMAC) ?? "" }
    static var broadcast: String { d.string(forKey: Key.broadcast) ?? "" }
    static var pcPorts: [UInt16] {
        (d.string(forKey: Key.pcPorts) ?? "").split(separator: ",").compactMap {
            UInt16($0.trimmingCharacters(in: .whitespaces))
        }
    }
    static var marstekIP: String { d.string(forKey: Key.marstekIP) ?? "" }
    static var gatewayURL: String { d.string(forKey: Key.gatewayURL) ?? "" }
    static var wakeShortcut: String { d.string(forKey: Key.wakeShortcut) ?? "" }
    static var useShortcut: Bool { d.bool(forKey: Key.useShortcut) }
    static var notifyDelay: Int { max(0, d.integer(forKey: Key.notifyDelay)) }
    static var dodLimit: Int { min(90, max(0, d.integer(forKey: Key.dodLimit))) }
    static var notifyPower: Bool { d.bool(forKey: Key.notifyPower) }

    static var agentPort: Int { d.integer(forKey: Key.agentPort) }
    static var agentToken: String {
        get { d.string(forKey: Key.agentToken) ?? "" }
        set { d.set(newValue, forKey: Key.agentToken) }
    }

    static var outageStart: Date? {
        get { d.object(forKey: Key.outageStart) as? Date }
        set { d.set(newValue, forKey: Key.outageStart) }
    }
    static var outageNotified: Bool {
        get { d.bool(forKey: Key.outageNotified) }
        set { d.set(newValue, forKey: Key.outageNotified) }
    }
}

enum HubError: LocalizedError {
    case timeout
    case bad(String)
    var errorDescription: String? {
        switch self {
        case .timeout: return "немає відповіді"
        case .bad(let s): return s
        }
    }
}

func fmtDuration(_ seconds: TimeInterval) -> String {
    let s = Int(seconds)
    let h = s / 3600, m = (s % 3600) / 60
    if h > 0 { return "\(h) год \(m) хв" }
    if m > 0 { return "\(m) хв" }
    return "\(s) с"
}

func fmtTime(_ date: Date) -> String {
    let f = DateFormatter()
    f.dateFormat = "HH:mm"
    return f.string(from: date)
}
