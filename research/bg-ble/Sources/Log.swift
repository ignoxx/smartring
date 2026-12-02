import UIKit

/// Append-only event log (Documents/events.log, visible in the Files app) mirrored in memory for the UI.
/// Raw ring frames go to Documents/raw.log as "<unix ts> <channel> <hex>" to seed parser tests later.
final class Log: ObservableObject {
    static let shared = Log()
    @Published private(set) var lines: [String] = []
    private let events: URL, raw: URL
    private let stamp: DateFormatter = { let f = DateFormatter(); f.dateFormat = "MM-dd HH:mm:ss"; return f }()

    private init() {
        let docs = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        events = docs.appendingPathComponent("events.log")
        raw = docs.appendingPathComponent("raw.log")
        lines = ((try? String(contentsOf: events, encoding: .utf8)) ?? "").split(separator: "\n").suffix(300).map(String.init)
    }

    /// Logs a line tagged with whether the app was in the background, which is what this probe measures.
    func event(_ msg: String) {
        let bg = MainActor.assumeIsolated { UIApplication.shared.applicationState == .background }
        let line = "\(stamp.string(from: .now)) [\(bg ? "bg" : "fg")] \(msg)"
        lines.append(line)
        if lines.count > 300 { lines.removeFirst(lines.count - 300) }
        append(line, to: events)
    }

    func frame(_ channel: String, _ data: Data) {
        append("\(Int(Date().timeIntervalSince1970)) \(channel) \(data.hex)", to: raw)
    }

    private func append(_ line: String, to url: URL) {
        let d = Data((line + "\n").utf8)
        if let h = try? FileHandle(forWritingTo: url) {
            h.seekToEndOfFile(); h.write(d); try? h.close()
        } else {
            try? d.write(to: url)
        }
    }
}
