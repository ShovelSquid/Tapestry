// The Rust world engine (crates/world-ffi), seen from Swift. Every call runs
// on one serial queue: the engine is used by one thread at a time.

import Foundation

struct Note: Identifiable, Decodable, Equatable {
    let rel: String
    let title: String
    let folder: String
    let body: String
    let created: String?
    let modified: Int64?
    let ink: Bool

    var id: String { rel }

    /// What a list shows: the file name, or for an untitled note its first
    /// line of text.
    var heading: String {
        guard title.hasPrefix("Untitled") else { return title }
        let first = body.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.first { !$0.isEmpty }
        guard let first else { return "New note" }
        return first.trimmingCharacters(in: CharacterSet(charactersIn: "#*~ "))
    }

    /// The text after the heading line, for the list.
    var snippet: String {
        let lines = body.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        let rest = title.hasPrefix("Untitled") ? lines.dropFirst() : lines[...]
        return rest.prefix(2).joined(separator: " ")
    }

    var modifiedDate: Date? {
        modified.map { Date(timeIntervalSince1970: Double($0) / 1000) }
    }
}

struct Manifest: Decodable {
    let name: String
    let id: String
}

struct EngineError: LocalizedError {
    let message: String
    var errorDescription: String? { message }
}

private struct Reply<T: Decodable>: Decodable {
    let ok: T?
    let error: String?
}

final class WorldEngine: @unchecked Sendable {
    private let handle: OpaquePointer
    private let queue = DispatchQueue(label: "tapestry.world-engine")
    let package: URL
    let device: String

    init(package: URL, device: String, cache: URL, create: Bool) throws {
        var error: UnsafeMutablePointer<CChar>?
        guard let handle = tw_open(package.path, device, cache.path, create ? 1 : 0, &error) else {
            let message = error.map { String(cString: $0) } ?? "Couldn't open the world."
            if let error { tw_free_string(error) }
            throw EngineError(message: message)
        }
        self.handle = handle
        self.package = package
        self.device = device
    }

    deinit {
        let handle = self.handle
        queue.sync { tw_close(handle) }
    }

    private func call<T: Decodable>(_ type: T.Type, _ body: (OpaquePointer) -> UnsafeMutablePointer<CChar>?) throws -> T? {
        try queue.sync {
            guard let raw = body(handle) else { throw EngineError(message: "The world engine gave no answer.") }
            defer { tw_free_string(raw) }
            let data = Data(bytes: raw, count: strlen(raw))
            let reply = try JSONDecoder().decode(Reply<T>.self, from: data)
            if let error = reply.error { throw EngineError(message: error) }
            return reply.ok
        }
    }

    private func value<T: Decodable>(_ type: T.Type, _ body: (OpaquePointer) -> UnsafeMutablePointer<CChar>?) throws -> T {
        guard let v = try call(type, body) else { throw EngineError(message: "The world engine's answer was empty.") }
        return v
    }

    func manifest() throws -> Manifest { try value(Manifest.self) { tw_manifest($0) } }

    func list() throws -> [Note] { try value([Note].self) { tw_list($0) } }

    /// Saves `body` typed over `base`; the body as it now stands, merged
    /// with whatever changed elsewhere.
    func save(rel: String, base: String, body: String) throws -> String {
        try value(String.self) { tw_save_body($0, rel, base, body) }
    }

    func create(folder: String = "", body: String, created: Date = Date()) throws -> String {
        try value(String.self) { tw_create($0, folder, body, Self.iso(created)) }
    }

    func delete(rel: String) throws {
        _ = try call(String.self) { tw_delete($0, rel) }
    }

    /// Takes in what other devices saved; the notes that changed.
    func poll() throws -> [String] { try value([String].self) { tw_poll($0) } }

    /// `YYYY-MM-DDTHH:MM:SS` in UTC, as the Mac app writes `created`.
    static func iso(_ date: Date) -> String {
        let f = ISO8601DateFormatter()
        f.timeZone = TimeZone(identifier: "UTC")
        f.formatOptions = [.withFullDate, .withTime, .withColonSeparatorInTime, .withDashSeparatorInDate]
        return f.string(from: date)
    }
}
