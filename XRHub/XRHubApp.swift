import SwiftUI

@main
struct XRHubApp: App {
    @StateObject private var hub = HubModel()
    @Environment(\.scenePhase) private var scenePhase

    init() {
        Defaults.register()
    }

    var body: some Scene {
        WindowGroup {
            DashboardView()
                .environmentObject(hub)
                .preferredColorScheme(.dark)
                .onAppear { hub.start() }
                .onOpenURL { hub.handleURL($0) }
                .onChange(of: scenePhase) { phase in
                    if phase == .active { BackgroundKeeper.shared.start() }
                }
        }
    }
}
