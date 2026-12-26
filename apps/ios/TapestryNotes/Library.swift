// Which world is open, and keeping it in step with the other devices.
//
// A world lives in a folder the user picks in the Files picker (iCloud
// Drive, or any other provider): the app keeps a bookmark to it, so it
// opens again at launch without asking. A world can also live on the phone,
// in the app's own Documents folder.

import Foundation
import SwiftUI

@MainActor
final class Library: ObservableObject {
    @Published private(set) var engine: WorldEngine?
    @Published private(set) var notes: [Note] = []
    @Published private(set) var worldName = ""
    @Published var error: String?
    /// Counts the times other devices' changes came in, for open editors.
    @Published private(set) var arrivals = 0
    @Published private(set) var lastSync: Date?

    private var scoped: URL?
    private var timer: Timer?
    private var polling = false

    private static let bookmarkKey = "world.bookmark"
    private static let childKey = "world.child"
    private static let deviceKey = "device.id"

    /// This device's name in a world's files, made once.
    static var device: String {
        if let id = UserDefaults.standard.string(forKey: deviceKey) { return id }
        let id = "ios-" + UUID().uuidString.replacingOccurrences(of: "-", with: "").prefix(8).lowercased()
        UserDefaults.standard.set(id, forKey: deviceKey)
        return id
    }

    private static var cache: URL {
        let base = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
        return base.appendingPathComponent("worlds", isDirectory: true)
    }

    private static var documents: URL {
        FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
    }

    var hasWorld: Bool { engine != nil }

    // MARK: Opening

    /// Opens the world used last, if any.
    func restore() {
        guard engine == nil, let data = UserDefaults.standard.data(forKey: Self.bookmarkKey) else { return }
        var stale = false
        guard let folder = try? URL(resolvingBookmarkData: data, bookmarkDataIsStale: &stale) else {
            error = "The world's folder can't be found any more. Pick it again."
            return
        }
        open(folder: folder, child: UserDefaults.standard.string(forKey: Self.childKey), create: false, remember: stale)
    }

    /// A world folder picked in Files (a `.tp` folder).
    func openPicked(_ url: URL) {
        open(folder: url, child: nil, create: false, remember: true)
    }

    /// A new world named `name` inside the picked folder.
    func createIn(_ folder: URL, name: String) {
        open(folder: folder, child: "\(Self.clean(name)).tp", create: true, remember: true)
    }

    /// A world kept on this phone only (it still shows in the Files app).
    func createOnPhone(name: String) {
        open(folder: Self.documents, child: "\(Self.clean(name)).tp", create: true, remember: true)
    }

    func close() {
        timer?.invalidate()
        timer = nil
        engine = nil
        notes = []
        worldName = ""
        scoped?.stopAccessingSecurityScopedResource()
        scoped = nil
        UserDefaults.standard.removeObject(forKey: Self.bookmarkKey)
        UserDefaults.standard.removeObject(forKey: Self.childKey)
    }

    private static func clean(_ name: String) -> String {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let safe = trimmed.components(separatedBy: CharacterSet(charactersIn: "/\\:")).joined(separator: "-")
        return safe.isEmpty ? "My World" : safe
    }

    private func open(folder: URL, child: String?, create: Bool, remember: Bool) {
        close()
        let access = folder.startAccessingSecurityScopedResource()
        let package = child.map { folder.appendingPathComponent($0, isDirectory: true) } ?? folder
        do {
            let engine = try WorldEngine(package: package, device: Self.device, cache: Self.cache, create: create)
            if access { scoped = folder }
            self.engine = engine
            worldName = (try? engine.manifest().name) ?? package.deletingPathExtension().lastPathComponent
            if remember, let data = try? folder.bookmarkData() {
                UserDefaults.standard.set(data, forKey: Self.bookmarkKey)
                UserDefaults.standard.set(child, forKey: Self.childKey)
            }
            error = nil
            refresh()
            startPolling()
        } catch {
            if access { folder.stopAccessingSecurityScopedResource() }
            self.error = error.localizedDescription
        }
    }

    // MARK: Notes

    func refresh() {
        guard let engine else { return }
        do {
            notes = try engine.list()
        } catch {
            self.error = error.localizedDescription
        }
    }

    func note(_ rel: String) -> Note? {
        notes.first { $0.rel == rel }
    }

    /// A new, empty note; its file name.
    func create() -> String? {
        guard let engine else { return nil }
        do {
            let rel = try engine.create(body: "")
            refresh()
            return rel
        } catch {
            self.error = error.localizedDescription
            return nil
        }
    }

    func delete(_ rels: [String]) {
        guard let engine else { return }
        for rel in rels {
            do { try engine.delete(rel: rel) } catch { self.error = error.localizedDescription }
        }
        Cloud.announce(in: engine.package, device: engine.device)
        refresh()
    }

    /// Saves an editor's text typed over `base`; the text as it now stands.
    func save(rel: String, base: String, body: String) -> String? {
        guard let engine else { return nil }
        do {
            let merged = try engine.save(rel: rel, base: base, body: body)
            Cloud.announce(in: engine.package, device: engine.device)
            refresh()
            return merged
        } catch {
            self.error = error.localizedDescription
            return nil
        }
    }

    // MARK: Keeping in step

    private func startPolling() {
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in
            let library = self
            Task { @MainActor in library?.sync() }
        }
    }

    /// Asks the cloud for anything it hasn't brought down yet, then takes in
    /// what other devices saved. Off the main thread.
    func sync() {
        guard let engine, !polling else { return }
        polling = true
        Task.detached(priority: .utility) { [weak self] in
            Cloud.download(in: engine.package)
            let result = Result { try engine.poll() }
            await self?.synced(result)
        }
    }

    private func synced(_ result: Result<[String], any Error>) {
        polling = false
        lastSync = Date()
        switch result {
        case .success(let changed) where !changed.isEmpty:
            refresh()
            arrivals += 1
        case .success:
            break
        case .failure(let error):
            self.error = error.localizedDescription
        }
    }
}

/// The cloud folder's side of things: bringing files down, and telling the
/// file provider about what this device wrote.
enum Cloud {
    /// Starts downloading every file of the package iCloud keeps only in the
    /// cloud (shown as `.name.icloud` placeholders on older systems).
    static func download(in package: URL) {
        let fm = FileManager.default
        let keys: [URLResourceKey] = [.isUbiquitousItemKey, .ubiquitousItemDownloadingStatusKey]
        guard let walk = fm.enumerator(at: package, includingPropertiesForKeys: keys) else { return }
        for case let url as URL in walk {
            let name = url.lastPathComponent
            if name.hasPrefix("."), name.hasSuffix(".icloud") {
                let real = url.deletingLastPathComponent().appendingPathComponent(String(name.dropFirst().dropLast(7)))
                try? fm.startDownloadingUbiquitousItem(at: real)
                continue
            }
            guard let values = try? url.resourceValues(forKeys: Set(keys)), values.isUbiquitousItem == true else { continue }
            if values.ubiquitousItemDownloadingStatus != .current {
                try? fm.startDownloadingUbiquitousItem(at: url)
            }
        }
    }

    /// The engine writes files directly; a coordinated write over each file
    /// this device changed in the last minute makes sure the file provider
    /// notices and uploads them.
    static func announce(in package: URL, device: String) {
        let fm = FileManager.default
        let since = Date().addingTimeInterval(-60)
        guard let walk = fm.enumerator(at: package, includingPropertiesForKeys: [.contentModificationDateKey]) else { return }
        let coordinator = NSFileCoordinator()
        for case let url as URL in walk where url.lastPathComponent.hasPrefix(device) {
            guard let date = try? url.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate,
                  date > since else { continue }
            var error: NSError?
            coordinator.coordinate(writingItemAt: url, options: .contentIndependentMetadataOnly, error: &error) { _ in }
        }
    }
}
