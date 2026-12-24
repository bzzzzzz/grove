import Foundation
import GroveCore

/// The folder where `grove notify` leaves notices. Each is taken once, and its file deleted.
@MainActor
public final class NoticeFolder {
    private let folder: URL
    private let onNotices: ([Notice]) -> Void
    private var source: DispatchSourceFileSystemObject?

    /// Where `grove` leaves them.
    public static var standard: URL {
        FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".local/state/typed-graph/notices")
    }

    public init(folder: URL, onNotices: @escaping ([Notice]) -> Void) {
        self.folder = folder
        self.onNotices = onNotices
    }

    /// Takes the notices that wait, and those that come from now on. False when the folder can't be watched.
    @discardableResult
    public func watch() -> Bool {
        source?.cancel()
        source = nil
        let files = FileManager.default
        try? files.createDirectory(at: folder.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? files.createDirectory(
            at: folder, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
        let descriptor = open(folder.path, O_EVTONLY)
        guard descriptor >= 0 else { return false }
        let source = DispatchSource.makeFileSystemObjectSource(
            fileDescriptor: descriptor, eventMask: [.write, .delete, .rename], queue: .main)
        source.setEventHandler { [weak self] in
            MainActor.assumeIsolated {
                guard let self, let source = self.source else { return }
                // The folder itself went: a new one is made and watched.
                if source.data.isDisjoint(with: [.delete, .rename]) { self.take() } else { self.watch() }
            }
        }
        source.setCancelHandler { close(descriptor) }
        self.source = source
        source.resume()
        take()
        return true
    }

    private func take() {
        let notices = Self.take(from: folder)
        if !notices.isEmpty { onNotices(notices) }
    }

    /// The largest file that is read; `grove` writes none that is near it.
    private static let largest = 64 * 1024
    /// How long a notice may have waited, in seconds.
    private static let waits: TimeInterval = 24 * 3600

    /// Deletes the notices in the folder and returns them, the oldest first, without those that are too old or can't be
    /// read as one. What `grove` is still writing has a name that starts with a dot.
    static func take(from folder: URL, now: Date = Date()) -> [Notice] {
        let files = FileManager.default
        let names = (try? files.contentsOfDirectory(atPath: folder.path)) ?? []
        return names.filter { $0.hasSuffix(".json") && !$0.hasPrefix(".") }.sorted().compactMap { name in
            let file = folder.appendingPathComponent(name)
            defer { try? files.removeItem(at: file) }
            // Of the file itself, so a link is none.
            guard let found = try? files.attributesOfItem(atPath: file.path),
                found[.type] as? FileAttributeType == .typeRegular, let size = found[.size] as? Int, size <= largest,
                let written = found[.modificationDate] as? Date, now.timeIntervalSince(written) <= waits,
                let data = try? Data(contentsOf: file)
            else { return nil }
            return Notice(file: data)
        }
    }
}
