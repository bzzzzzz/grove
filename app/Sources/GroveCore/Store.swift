import Foundation

/// The draft and the captures not sent, as two JSON files in one folder.
struct Store {
    let folder: URL

    init(folder: URL) {
        self.folder = folder
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    private var draftFile: URL { folder.appendingPathComponent("draft.json") }
    private var capturesFile: URL { folder.appendingPathComponent("captures.json") }

    func loadDraft() -> Draft {
        guard let data = try? Data(contentsOf: draftFile) else { return Draft() }
        return (try? JSONDecoder().decode(Draft.self, from: data)) ?? Draft()
    }

    func saveDraft(_ draft: Draft) {
        if let data = try? JSONEncoder().encode(draft) {
            try? data.write(to: draftFile, options: .atomic)
        }
    }

    /// A file that can't be read is moved aside, so the next write can't overwrite what is in it.
    func loadCaptures() -> [Capture] {
        guard let data = try? Data(contentsOf: capturesFile) else { return [] }
        if let captures = try? JSONDecoder().decode([Capture].self, from: data) { return captures }
        let stamp = Int(Date().timeIntervalSince1970 * 1000)
        let aside = folder.appendingPathComponent("captures.broken-\(stamp).json")
        try? FileManager.default.moveItem(at: capturesFile, to: aside)
        return []
    }

    func saveCaptures(_ captures: [Capture]) {
        if let data = try? JSONEncoder().encode(captures) {
            try? data.write(to: capturesFile, options: .atomic)
        }
    }
}
