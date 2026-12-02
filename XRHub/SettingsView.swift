import SwiftUI
import UIKit

struct SettingsView: View {
    @Environment(\.dismiss) private var dismiss
    @AppStorage(Key.botToken) private var token = ""
    @AppStorage(Key.ownerChat) private var owner = 0
    @AppStorage(Key.pcIP) private var pcIP = "192.168.1.3"
    @AppStorage(Key.pcMAC) private var pcMAC = ""
    @AppStorage(Key.broadcast) private var broadcast = "192.168.1.255"
    @AppStorage(Key.pcPorts) private var pcPorts = "7680,445,3389,8080,135"
    @AppStorage(Key.marstekIP) private var marstekIP = "192.168.1.2"
    @AppStorage(Key.gatewayURL) private var gatewayURL = "http://192.168.1.3:8080"
    @AppStorage(Key.wakeShortcut) private var wakeShortcut = "Розбудити ПК"
    @AppStorage(Key.useShortcut) private var useShortcut = true
    @AppStorage(Key.notifyPower) private var notifyPower = true
    @AppStorage(Key.notifyDelay) private var notifyDelay = 1
    @AppStorage(Key.dodLimit) private var dodLimit = 22
    @AppStorage(Key.agentPort) private var agentPort = 8765
    @AppStorage(Key.agentToken) private var agentToken = ""

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    SecureField("Токен від @BotFather", text: $token)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    Button("Вставити з буфера") { token = UIPasteboard.general.string ?? token }
                    if owner != 0 {
                        LabeledContent("Власник", value: String(owner))
                        Button("Скинути прив'язку", role: .destructive) { owner = 0 }
                    }
                } header: { Text("Telegram") }

                Section {
                    field("IP", $pcIP, .decimalPad)
                    field("MAC", $pcMAC, .asciiCapable)
                    field("Broadcast", $broadcast, .decimalPad)
                    field("Порти перевірки", $pcPorts, .numbersAndPunctuation)
                    Stepper("Порт агента: \(agentPort)", value: $agentPort, in: 1...65535)
                    LabeledContent("Агент", value: agentToken.isEmpty ? "не прив'язаний" : "прив'язаний")
                    if !agentToken.isEmpty {
                        Button("Забути агента", role: .destructive) { agentToken = "" }
                    }
                } header: { Text("ПК") } footer: {
                    Text("ПК вважається увімкненим, якщо відповідає ping, шлюз або хоча б один порт. 7680 — служба оптимізації доставки Windows, зазвичай відкрита.")
                }

                Section {
                    Toggle("Будити через «Команди»", isOn: $useShortcut)
                    field("Назва команди", $wakeShortcut, .default)
                } header: { Text("Wake-on-LAN") } footer: {
                    Text("iOS не дає саморобним застосункам слати broadcast, тому magic packet надсилає безкоштовний WoL-застосунок з App Store через цю команду.")
                }

                Section {
                    field("IP станції", $marstekIP, .decimalPad)
                    field("Шлюз на ПК", $gatewayURL, .URL)
                    Stepper("Ліміт розряду: \(dodLimit)%", value: $dodLimit, in: 0...90)
                } header: { Text("Marstek") } footer: {
                    Text("Коли шлюз на ПК працює, дані беруться з нього, щоб не навантажувати станцію подвійним опитуванням.")
                }

                Section {
                    Toggle("Сповіщати про світло", isOn: $notifyPower)
                    Stepper("Затримка: \(notifyDelay) хв", value: $notifyDelay, in: 0...30)
                } header: { Text("Світло") } footer: {
                    Text("Зарядку XR треба вмикати в розетку НЕ з резервної групи: зникла зарядка — зникло світло.")
                }
            }
            .navigationTitle("Налаштування")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Готово") { dismiss() } }
            }
        }
    }

    private func field(_ title: String, _ value: Binding<String>, _ kb: UIKeyboardType) -> some View {
        LabeledContent(title) {
            TextField(title, text: value)
                .multilineTextAlignment(.trailing)
                .keyboardType(kb)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
        }
    }
}
