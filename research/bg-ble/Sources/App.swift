import BackgroundTasks
import SwiftUI

@main
struct RingProbeApp: App {
    @Environment(\.scenePhase) private var phase

    init() {
        // Must be registered before launch finishes.
        BGTaskScheduler.shared.register(forTaskWithIdentifier: RingLink.refreshTask, using: nil) { task in
            RingLink.shared.handleRefresh(task as! BGAppRefreshTask)
        }
    }

    var body: some Scene {
        WindowGroup { LogView(ring: .shared, log: .shared) }
            .onChange(of: phase) { _, p in if p == .background { RingLink.shared.scheduleRefresh() } }
    }
}

/// Newest-first event log plus manual controls. The probe's real output is Documents/events.log.
struct LogView: View {
    @ObservedObject var ring: RingLink
    @ObservedObject var log: Log

    var body: some View {
        NavigationStack {
            List(Array(log.lines.enumerated().reversed()), id: \.offset) { _, line in
                Text(line).font(.caption.monospaced())
            }
            .listStyle(.plain)
            .navigationTitle(ring.status)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                Button("Sync") { ring.sync("manual") }
                Menu("More") { Button("Forget ring", role: .destructive) { ring.forget() } }
            }
        }
        .preferredColorScheme(.dark)
    }
}
