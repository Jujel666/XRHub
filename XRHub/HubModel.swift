import Foundation
import UIKit

@MainActor
final class HubModel: ObservableObject {
    @Published var pcOnline: Bool?
    @Published var station: StationInfo?
    @Published var stationError: String?
    @Published var gridOn: Bool?
    @Published var botState = "не запущено"
    @Published var log: [String] = []
    @Published var waking = false

    private let tg = Telegram()
    private let marstek = MarstekClient()
    let phone = Phone()
    private var shortcutChat: Int64?
    private var started = false
    private var outageTask: Task<Void, Never>?

    // MARK: - Запуск

    func start() {
        guard !started else { return }
        started = true
        UIApplication.shared.isIdleTimerDisabled = true
        BackgroundKeeper.shared.start()
        UIDevice.current.isBatteryMonitoringEnabled = true
        NotificationCenter.default.addObserver(
            forName: UIDevice.batteryStateDidChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in
            Task { @MainActor in self?.powerChanged() }
        }
        powerChanged(initial: true)
        Task { await botLoop() }
        Task { await pcLoop() }
        Task { await stationLoop() }
        add("XR Hub запущено")
    }

    func add(_ line: String) {
        log.insert("\(fmtTime(Date()))  \(line)", at: 0)
        if log.count > 60 { log.removeLast(log.count - 60) }
    }

    // MARK: - Світло (стан зарядки XR)

    private var isCharging: Bool? {
        switch UIDevice.current.batteryState {
        case .charging, .full: return true
        case .unplugged: return false
        default: return nil
        }
    }

    private func powerChanged(initial: Bool = false) {
        guard let on = isCharging, on != gridOn else { return }
        gridOn = on
        if on {
            outageTask?.cancel()
            let start = Cfg.outageStart
            let wasNotified = Cfg.outageNotified
            Cfg.outageStart = nil
            Cfg.outageNotified = false
            if let start {
                let dur = fmtDuration(Date().timeIntervalSince(start))
                add("Світло є (не було \(dur))")
                if wasNotified && Cfg.notifyPower {
                    notifyOwner("✅ <b>Світло з'явилось</b> о \(fmtTime(Date())).\nНе було \(dur).")
                }
            }
        } else {
            if Cfg.outageStart == nil { Cfg.outageStart = Date() }
            add("Зарядка XR від'єдналась — схоже, світла немає")
            scheduleOutageNotice()
        }
        _ = initial
    }

    private func scheduleOutageNotice() {
        outageTask?.cancel()
        guard !Cfg.outageNotified else { return }
        let delay = Cfg.notifyDelay
        outageTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(delay) * 60 * 1_000_000_000)
            guard !Task.isCancelled, let self else { return }
            guard self.gridOn == false, let start = Cfg.outageStart, !Cfg.outageNotified else { return }
            Cfg.outageNotified = true
            if Cfg.notifyPower {
                let battery = Int(UIDevice.current.batteryLevel * 100)
                self.notifyOwner("⚠️ <b>Світло зникло</b> о \(fmtTime(start)).\nXR на батареї: \(battery)%.")
            }
        }
    }

    var outageText: String {
        guard let gridOn else { return "невідомо" }
        if gridOn { return "є" }
        if let s = Cfg.outageStart { return "немає вже \(fmtDuration(Date().timeIntervalSince(s)))" }
        return "немає"
    }

    // MARK: - ПК

    private func pcLoop() async {
        while true {
            await refreshPC()
            try? await Task.sleep(nanoseconds: 20_000_000_000)
        }
    }

    func refreshPC() async {
        let ip = Cfg.pcIP
        guard !ip.isEmpty else { pcOnline = nil; return }
        var online = false
        if let paired = await Agent.ping() {
            online = true
            agentSeen = true
            // агент без прив'язки (новий або перевстановлений) — старий токен вже недійсний, прив'язуємось заново
            if !paired {
                if await Agent.pair() { add("Агент на ПК прив'язано") }
            }
        } else {
            agentSeen = false
        }
        if !online { online = await Net.anyOpen(host: ip, ports: Cfg.pcPorts) }
        if !online { online = await Net.ping(host: ip) }
        if !online, gatewayAlive { online = true }
        if pcOnline != nil && online != pcOnline { add(online ? "ПК з'явився в мережі" : "ПК зник з мережі") }
        pcOnline = online
    }

    @Published var agentSeen = false
    private var shutdownAsked: Date?

    /// Вимкнення / перезавантаження / сон через агента на ПК, потім чекаємо, поки ПК зникне з мережі.
    func powerPC(_ action: String, reportTo chat: Int64? = nil) async {
        let names = ["shutdown": "Вимкнення", "restart": "Перезавантаження", "sleep": "Сон", "cancel": "Скасування"]
        let name = names[action] ?? action
        do {
            try await Agent.power(action)
            add("\(name) ПК: команду прийнято")
        } catch {
            add("\(name) ПК: \(error.localizedDescription)")
            if let chat { await tg.send(token: Cfg.token, chat: chat, text: "❌ \(name) не вдалося: \(error.localizedDescription)") }
            return
        }
        guard let chat else { return }
        switch action {
        case "cancel":
            await tg.send(token: Cfg.token, chat: chat, text: "↩️ Вимкнення скасовано.")
        case "restart":
            await tg.send(token: Cfg.token, chat: chat, text: "🔄 ПК перезавантажиться через 30 с.")
        default:
            let delay = action == "shutdown" ? "через 30 с (ще можна «\(Btn.cancel)»)" : "зараз"
            await tg.send(token: Cfg.token, chat: chat, text: (action == "sleep" ? "😴" : "⏻") + " ПК вимкнеться \(delay).")
            for _ in 0..<15 {
                try? await Task.sleep(nanoseconds: 10_000_000_000)
                await refreshPC()
                if pcOnline == false {
                    await tg.send(token: Cfg.token, chat: chat, text: "⚫️ ПК вимкнувся.")
                    return
                }
            }
        }
    }

    /// Надсилає magic packet напряму і (якщо ввімкнено) через «Команди», потім чекає на ПК до 3 хв.
    func wakePC(reportTo chat: Int64? = nil) async {
        guard !waking else { return }
        await refreshPC()
        if pcOnline == true {
            add("ПК вже увімкнений")
            if let chat { await tg.send(token: Cfg.token, chat: chat, text: "🖥 ПК вже увімкнений.") }
            return
        }
        waking = true
        defer { waking = false }
        let direct = Net.sendMagicPacket(mac: Cfg.pcMAC, targets: [Cfg.broadcast, Cfg.pcIP])
        add(direct ? "Magic packet надіслано напряму" : "Прямий magic packet не пройшов (очікувано без entitlement)")
        if Cfg.useShortcut {
            if isActive { runWakeShortcut() }
            else {
                add("XR заблокований — команду «\(Cfg.wakeShortcut)» запустити не можна")
                if let chat {
                    await tg.send(token: Cfg.token, chat: chat, text: "🔒 XR заблокований, а iOS не дозволяє запускати «Команди» із заблокованого екрана. Пробую лише прямий сигнал. Надійно: надішли на XR iMessage «Розбуди ПК» (автоматизація) або розблокуй XR.")
                }
            }
        }
        if let chat { await tg.send(token: Cfg.token, chat: chat, text: "⚡ Буджу ПК… Чекаю до 3 хв.") }

        let started = Date()
        for _ in 0..<18 {
            try? await Task.sleep(nanoseconds: 10_000_000_000)
            await refreshPC()
            if pcOnline == true {
                let secs = Int(Date().timeIntervalSince(started))
                add("ПК увімкнувся за \(secs) с")
                if let chat { await tg.send(token: Cfg.token, chat: chat, text: "✅ ПК увімкнувся (≈\(secs) с).") }
                return
            }
        }
        add("ПК не відповів за 3 хв")
        if let chat {
            await tg.send(token: Cfg.token, chat: chat, text: "❌ ПК не відповів за 3 хв. Перевір WoL у BIOS/Windows і команду «\(Cfg.wakeShortcut)».")
        }
    }

    private func runWakeShortcut() {
        let name = Cfg.wakeShortcut
        var c = URLComponents(string: "shortcuts://x-callback-url/run-shortcut")!
        c.queryItems = [
            URLQueryItem(name: "name", value: name),
            URLQueryItem(name: "x-success", value: "xrhub://wake-ok"),
            URLQueryItem(name: "x-error", value: "xrhub://wake-fail"),
        ]
        guard let url = c.url else { return }
        UIApplication.shared.open(url) { [weak self] ok in
            Task { @MainActor in self?.add(ok ? "Запущено команду «\(name)»" : "Не вдалося відкрити «Команди»") }
        }
    }

    func handleURL(_ url: URL) {
        let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        let result = items.first { $0.name == "result" }?.value
        switch url.host {
        case "wake-ok": add("«Команди»: magic packet надіслано")
        case "wake-fail": add("«Команди»: помилка, перевір назву команди")
        case "sc-ok", "sc-fail", "sc-cancel":
            let chat = shortcutChat
            shortcutChat = nil
            let text: String
            switch url.host {
            case "sc-ok":
                let r = (result ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
                text = r.isEmpty ? "✅ Команду виконано." : "✅ Результат:\n\(r.prefix(3500))"
            case "sc-cancel": text = "⏹ Команду скасовано."
            default: text = "❌ Команда завершилась з помилкою\(items.first { $0.name == "errorMessage" }?.value.map { ": \($0)" } ?? ".")"
            }
            add(text.components(separatedBy: "\n").first ?? text)
            if let chat { Task { await tg.send(token: Cfg.token, chat: chat, text: text) } }
        default: break
        }
    }

    /// Запускає будь-яку швидку команду на XR. Текст передається їй як вхідні дані, результат повертається в чат.
    var isActive: Bool { UIApplication.shared.applicationState == .active }

    func runShortcut(_ name: String, input: String?, chat: Int64) {
        guard isActive else {
            Task { await tg.send(token: Cfg.token, chat: chat, text: "🔒 XR заблокований: iOS не запускає «Команди» із заблокованого екрана. Розблокуй XR і спробуй ще раз.") }
            return
        }
        var c = URLComponents(string: "shortcuts://x-callback-url/run-shortcut")!
        var q = [
            URLQueryItem(name: "name", value: name),
            URLQueryItem(name: "x-success", value: "xrhub://sc-ok"),
            URLQueryItem(name: "x-error", value: "xrhub://sc-fail"),
            URLQueryItem(name: "x-cancel", value: "xrhub://sc-cancel"),
        ]
        if let input, !input.isEmpty {
            q.append(URLQueryItem(name: "input", value: "text"))
            q.append(URLQueryItem(name: "text", value: input))
        }
        c.queryItems = q
        guard let url = c.url else { return }
        shortcutChat = chat
        UIApplication.shared.open(url) { [weak self] ok in
            Task { @MainActor in
                guard let self else { return }
                self.add(ok ? "Запущено команду «\(name)»" : "Не вдалося відкрити «Команди»")
                if !ok { await self.tg.send(token: Cfg.token, chat: chat, text: "❌ Не вдалося відкрити «Команди».") }
            }
        }
    }

    func sendPhoto(front: Bool, chat: Int64) async {
        guard isActive else {
            await tg.send(token: Cfg.token, chat: chat, text: "🔒 XR заблокований: iOS вимикає камеру для всіх застосунків, поки екран заблокований.")
            return
        }
        do {
            let jpeg = try await phone.photo(front: front)
            let ok = await tg.sendPhoto(token: Cfg.token, chat: chat, jpeg: jpeg,
                                        caption: "\(front ? "🤳 Фронтальна" : "📷 Основна") камера · \(fmtTime(Date()))")
            add(ok ? "Фото надіслано" : "Фото не вдалося надіслати")
        } catch {
            add("Фото: \(error.localizedDescription)")
            await tg.send(token: Cfg.token, chat: chat, text: "❌ Фото: \(error.localizedDescription)")
        }
    }

    static let phoneHelp = """
    <b>Керування XR</b>
    📷 Фото — основна камера, /selfie — фронтальна
    /say текст — XR промовить текст уголос
    /torch — увімкнути або вимкнути ліхтарик
    /ring — знайти телефон (вібрація + голос)
    /run Назва — запустити швидку команду на XR
    /run Назва | текст — передати їй текст
    <b>ПК</b>: ⚡ Розбудити, ⏻ Вимкнути, 😴 Сон, /restart, ↩️ Скасувати
    """

    // MARK: - Станція

    private func stationLoop() async {
        while true {
            await refreshStation()
            try? await Task.sleep(nanoseconds: 30_000_000_000)
        }
    }

    /// Шлюз відповів нещодавно — значить ПК точно увімкнений і станцію напряму чіпати не можна.
    private var lastGatewayOK = Date.distantPast
    private var gatewayAlive: Bool { Date().timeIntervalSince(lastGatewayOK) < 90 }

    func refreshStation() async {
        if !Cfg.gatewayURL.isEmpty, let info = try? await Gateway.read(baseURL: Cfg.gatewayURL) {
            lastGatewayOK = Date()
            if pcOnline != true { pcOnline = true }
            station = info
            stationError = nil
            return
        }
        guard !Cfg.marstekIP.isEmpty else { return }
        // ПК увімкнений, але шлюз мовчить: краще не опитувати станцію паралельно з можливим іншим клієнтом
        if pcOnline == true {
            stationError = "ПК увімкнений, шлюз не відповідає"
            return
        }
        do {
            station = try await marstek.readDirect(host: Cfg.marstekIP)
            stationError = nil
        } catch {
            stationError = error.localizedDescription
        }
    }

    var stationText: String {
        guard let s = station else { return "🔋 Даних від станції ще немає\(stationError.map { " (\($0))" } ?? "")." }
        var lines = ["🔋 <b>Станція</b>"]
        if let soc = s.soc {
            let usable = s.usable(limit: Cfg.dodLimit).map { " · корисних \($0)%" } ?? ""
            lines.append("Заряд: \(soc)%\(usable)")
        }
        if let p = s.batPower { lines.append("Батарея: \(Int(p)) Вт") }
        if let p = s.gridPower {
            let w = Int(abs(p))
            lines.append(p < 0 ? "Мережа → станція: \(w) Вт (заряджається)" : "Мережа: \(w) Вт")
        }
        if let p = s.backupPower { lines.append("Резервний вихід: \(Int(p)) Вт") }
        if let t = s.temp { lines.append("Температура: \(String(format: "%.0f", t)) °C") }
        lines.append("<i>\(s.source), \(fmtTime(s.at))</i>")
        return lines.joined(separator: "\n")
    }

    var statusText: String {
        let pc: String
        switch pcOnline {
        case .some(true): pc = "🟢 увімкнений"
        case .some(false): pc = "⚫️ вимкнений"
        case .none: pc = "невідомо"
        }
        let battery = Int(UIDevice.current.batteryLevel * 100)
        return """
        📊 <b>Стан дому</b>
        💡 Світло: \(outageText)
        🖥 ПК: \(pc)
        🛠 Агент на ПК: \(agentSeen ? (Cfg.agentToken.isEmpty ? "є, не прив'язаний" : "✅") : "не видно")
        📱 XR: \(battery < 0 ? "?" : "\(battery)")%
        """ + "\n\n" + stationText
    }

    // MARK: - Telegram-бот

    private func notifyOwner(_ text: String) {
        let owner = Cfg.owner
        guard owner != 0 else { return }
        Task { await tg.send(token: Cfg.token, chat: owner, text: text) }
    }

    private func botLoop() async {
        while true {
            let token = Cfg.token
            guard !token.isEmpty else {
                botState = "немає токена"
                try? await Task.sleep(nanoseconds: 5_000_000_000)
                continue
            }
            do {
                let updates = try await tg.getUpdates(token: token, offset: Cfg.tgOffset)
                botState = Cfg.owner == 0 ? "чекає на прив'язку" : "працює"
                for u in updates {
                    Cfg.tgOffset = u.update_id + 1
                    if let m = u.message { await handle(m, token: token) }
                }
            } catch {
                botState = "помилка: \(error.localizedDescription)"
                try? await Task.sleep(nanoseconds: 5_000_000_000)
            }
        }
    }

    private func handle(_ m: TGMessage, token: String) async {
        let text = (m.text ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let chat = m.chat.id

        if Cfg.owner == 0 {
            if text == "/start \(Cfg.pairCode)" || text == Cfg.pairCode {
                Cfg.owner = chat
                botState = "працює"
                add("Бот прив'язано до чату \(chat)")
                await tg.send(token: token, chat: chat, text: "🏠 XR Hub прив'язано. Кнопки внизу.")
            } else {
                await tg.send(token: token, chat: chat, text: "🔒 Надішли код з екрана XR: /start КОД", keyboard: false)
            }
            return
        }
        guard chat == Cfg.owner else { return }

        // команди з аргументом
        if text.hasPrefix("/say ") {
            let what = String(text.dropFirst(5)).trimmingCharacters(in: .whitespaces)
            phone.say(what)
            add("Промовляю: \(what.prefix(40))")
            await tg.send(token: token, chat: chat, text: "🗣 Промовляю.")
            return
        }
        if text.hasPrefix("/run ") {
            let rest = String(text.dropFirst(5))
            let parts = rest.split(separator: "|", maxSplits: 1).map { $0.trimmingCharacters(in: .whitespaces) }
            guard let name = parts.first, !name.isEmpty else { return }
            runShortcut(name, input: parts.count > 1 ? parts[1] : nil, chat: chat)
            return
        }

        switch text {
        case Btn.photo, "/photo":
            Task { await self.sendPhoto(front: false, chat: chat) }
        case "/selfie":
            Task { await self.sendPhoto(front: true, chat: chat) }
        case Btn.phone, "/phone", "/help":
            await tg.send(token: token, chat: chat, text: phone.infoText + "\n\n" + HubModel.phoneHelp)
        case "/torch":
            do {
                try phone.torch(!phone.torchIsOn)
                await tg.send(token: token, chat: chat, text: phone.torchIsOn ? "🔦 Ліхтарик увімкнено." : "🔦 Ліхтарик вимкнено.")
            } catch {
                await tg.send(token: token, chat: chat, text: "❌ \(error.localizedDescription)")
            }
        case "/ring":
            phone.ring()
            await tg.send(token: token, chat: chat, text: "🔔 Дзвоню.")
        case "/start", "/menu":
            await tg.send(token: token, chat: chat, text: "🏠 XR Hub на зв'язку.")
        case Btn.wake, "/wake":
            // окремою задачею, щоб бот не «зависав» на 3 хв очікування
            Task { await self.wakePC(reportTo: chat) }
        case Btn.shutdown, "/shutdown":
            await refreshPC()
            guard pcOnline == true else {
                await tg.send(token: token, chat: chat, text: "⚫️ ПК і так вимкнений.")
                return
            }
            shutdownAsked = Date()
            await tg.send(token: token, chat: chat, text: "⏻ Вимкнути ПК? Надішли <b>так</b> протягом 30 с.")
        case "так", "Так", "ТАК", "yes":
            guard let asked = shutdownAsked, Date().timeIntervalSince(asked) < 30 else {
                await tg.send(token: token, chat: chat, text: "Немає дії, яку треба підтвердити.")
                return
            }
            shutdownAsked = nil
            Task { await self.powerPC("shutdown", reportTo: chat) }
        case Btn.cancel, "/cancel":
            Task { await self.powerPC("cancel", reportTo: chat) }
        case Btn.sleep, "/sleep":
            Task { await self.powerPC("sleep", reportTo: chat) }
        case "/restart":
            Task { await self.powerPC("restart", reportTo: chat) }
        case Btn.status, "/status":
            await refreshPC()
            await tg.send(token: token, chat: chat, text: statusText)
        case Btn.station, "/station":
            await refreshStation()
            await tg.send(token: token, chat: chat, text: stationText)
        case Btn.power, "/power":
            await tg.send(token: token, chat: chat, text: "💡 Світло: \(outageText)")
        default:
            await tg.send(token: token, chat: chat, text: "Не знаю такої команди.\n\n" + HubModel.phoneHelp)
        }
    }
}
