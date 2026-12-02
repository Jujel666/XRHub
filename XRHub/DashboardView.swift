import SwiftUI
import UIKit

struct DashboardView: View {
    @EnvironmentObject var hub: HubModel
    @State private var showSettings = false
    @State private var confirmShutdown = false
    @State private var dimmed = false
    @State private var savedBrightness: CGFloat = 0.5
    @State private var now = Date()
    private let tick = Timer.publish(every: 30, on: .main, in: .common).autoconnect()

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 14) {
                    powerCard
                    HStack(spacing: 14) {
                        pcCard
                        stationCard
                    }
                    botCard
                    logCard
                }
                .padding()
            }
            .background(Color(.systemBackground))
            .navigationTitle("XR Hub")
            .toolbar {
                ToolbarItem(placement: .navigationBarLeading) {
                    Button { toggleDim() } label: { Image(systemName: dimmed ? "sun.max" : "moon.fill") }
                }
                ToolbarItem(placement: .navigationBarTrailing) {
                    Button { showSettings = true } label: { Image(systemName: "gearshape") }
                }
            }
            .sheet(isPresented: $showSettings) { SettingsView() }
            .refreshable {
                await hub.refreshPC()
                await hub.refreshStation()
            }
        }
        .onReceive(tick) { now = $0 }
    }

    // MARK: Cards

    private var powerCard: some View {
        Card {
            HStack(spacing: 14) {
                Image(systemName: hub.gridOn == false ? "bolt.slash.fill" : "bolt.fill")
                    .font(.system(size: 34, weight: .semibold))
                    .foregroundStyle(hub.gridOn == false ? .red : .green)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Світло").font(.subheadline).foregroundStyle(.secondary)
                    Text(hub.outageText).font(.title2.weight(.semibold))
                        .id(now)
                }
                Spacer()
            }
        }
    }

    private var pcCard: some View {
        Card {
            VStack(alignment: .leading, spacing: 10) {
                Label("ПК", systemImage: "desktopcomputer").font(.subheadline).foregroundStyle(.secondary)
                Text(pcText).font(.title3.weight(.semibold))
                    .foregroundStyle(hub.pcOnline == true ? .green : .primary)
                if hub.pcOnline == true {
                    Button(role: .destructive) {
                        confirmShutdown = true
                    } label: {
                        Text("Вимкнути").frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.bordered)
                    .confirmationDialog("Вимкнути ПК?", isPresented: $confirmShutdown, titleVisibility: .visible) {
                        Button("Вимкнути через 30 с", role: .destructive) { Task { await hub.powerPC("shutdown") } }
                        Button("Сон") { Task { await hub.powerPC("sleep") } }
                        Button("Перезавантажити") { Task { await hub.powerPC("restart") } }
                        Button("Скасувати вимкнення") { Task { await hub.powerPC("cancel") } }
                    }
                } else {
                    Button {
                        Task { await hub.wakePC() }
                    } label: {
                        Text(hub.waking ? "Буджу…" : "Розбудити")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(hub.waking)
                }
            }
        }
    }

    private var pcText: String {
        switch hub.pcOnline {
        case .some(true): return "Увімкнений"
        case .some(false): return "Вимкнений"
        case .none: return "—"
        }
    }

    private var stationCard: some View {
        Card {
            VStack(alignment: .leading, spacing: 6) {
                Label("Станція", systemImage: "battery.75").font(.subheadline).foregroundStyle(.secondary)
                if let s = hub.station, let soc = s.soc {
                    Text("\(soc)%").font(.system(size: 34, weight: .bold, design: .rounded))
                    if let u = s.usable(limit: Cfg.dodLimit) {
                        Text("корисних \(u)%").font(.caption).foregroundStyle(.secondary)
                    }
                    ProgressView(value: Double(s.usable(limit: Cfg.dodLimit) ?? soc), total: 100)
                        .tint(soc < 30 ? .orange : .green)
                } else {
                    Text("—").font(.system(size: 34, weight: .bold, design: .rounded))
                    Text(hub.stationError ?? "чекаю дані").font(.caption).foregroundStyle(.secondary).lineLimit(2)
                }
            }
        }
    }

    private var botCard: some View {
        Card {
            VStack(alignment: .leading, spacing: 6) {
                Label("Telegram-бот", systemImage: "paperplane.fill").font(.subheadline).foregroundStyle(.secondary)
                Text(hub.botState).font(.headline)
                if Cfg.owner == 0 {
                    Text("Надішли боту:").font(.caption).foregroundStyle(.secondary)
                    Text("/start \(Cfg.pairCode)")
                        .font(.system(.title3, design: .monospaced).weight(.semibold))
                        .textSelection(.enabled)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var logCard: some View {
        Card {
            VStack(alignment: .leading, spacing: 4) {
                Label("Журнал", systemImage: "list.bullet").font(.subheadline).foregroundStyle(.secondary)
                ForEach(Array(hub.log.prefix(15).enumerated()), id: \.offset) { _, line in
                    Text(line).font(.caption.monospaced()).foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func toggleDim() {
        if dimmed {
            UIScreen.main.brightness = savedBrightness
        } else {
            savedBrightness = UIScreen.main.brightness
            UIScreen.main.brightness = 0.02
        }
        dimmed.toggle()
    }
}

struct Card<Content: View>: View {
    let content: Content
    init(@ViewBuilder content: () -> Content) { self.content = content() }
    var body: some View {
        content
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color(.secondarySystemBackground), in: RoundedRectangle(cornerRadius: 20, style: .continuous))
    }
}
