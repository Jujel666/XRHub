import SwiftUI

@main
struct XRHubApp: App {
    @StateObject private var hub = HubModel()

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
        }
    }
}
