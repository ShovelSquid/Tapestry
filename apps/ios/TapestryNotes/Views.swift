// The app's screens: picking a world, the list of notes, and a note.

import SwiftUI
import UniformTypeIdentifiers

@main
struct TapestryNotesApp: App {
    @StateObject private var library = Library()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            Group {
                if library.hasWorld {
                    NotesView()
                } else {
                    WelcomeView()
                }
            }
            .environmentObject(library)
            .onAppear { library.restore() }
            .onChange(of: phase) { _, now in
                if now == .active { library.sync() }
            }
            .alert("Tapestry", isPresented: Binding(get: { library.error != nil }, set: { if !$0 { library.error = nil } })) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(library.error ?? "")
            }
        }
    }
}

// MARK: - Picking a world

struct WelcomeView: View {
    @EnvironmentObject private var library: Library
    @State private var picking: Pick?
    @State private var newName = "My World"
    @State private var naming: NameFor?

    enum Pick { case existing, folderForNew }
    enum NameFor: Identifiable {
        case folder(URL), phone
        var id: String {
            switch self {
            case .folder(let url): return url.path
            case .phone: return "phone"
            }
        }
    }

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 22) {
                Text("Your notes live in a world: one folder that every device opens. Put it in iCloud Drive and your Macs and this phone stay in step.")
                    .foregroundStyle(.secondary)
                Button {
                    picking = .existing
                } label: {
                    Label("Open a world…", systemImage: "folder")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                Text("Pick the world's .tp folder, for example iCloud Drive › Tapestry › Main.tp.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                Button {
                    picking = .folderForNew
                } label: {
                    Label("New world in a folder…", systemImage: "folder.badge.plus")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
                Button {
                    naming = .phone
                } label: {
                    Label("New world on this phone only", systemImage: "iphone")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
                Spacer()
            }
            .padding(24)
            .navigationTitle("Tapestry")
        }
        .fileImporter(isPresented: Binding(get: { picking != nil }, set: { if !$0 { picking = nil } }),
                      allowedContentTypes: [.folder]) { result in
            let pick = picking
            picking = nil
            guard case .success(let url) = result else { return }
            switch pick {
            case .existing: library.openPicked(url)
            case .folderForNew: naming = .folder(url)
            case nil: break
            }
        }
        .alert("Name the world", isPresented: Binding(get: { naming != nil }, set: { if !$0 { naming = nil } })) {
            TextField("Name", text: $newName)
            Button("Make it") {
                switch naming {
                case .folder(let url): library.createIn(url, name: newName)
                case .phone: library.createOnPhone(name: newName)
                case nil: break
                }
                naming = nil
            }
            Button("Cancel", role: .cancel) { naming = nil }
        }
    }
}

// MARK: - The list

struct NotesView: View {
    @EnvironmentObject private var library: Library
    @State private var path: [String] = []
    @State private var search = ""
    @State private var showingWorld = false

    private var shown: [Note] {
        let q = search.trimmingCharacters(in: .whitespaces).lowercased()
        guard !q.isEmpty else { return library.notes }
        return library.notes.filter { $0.title.lowercased().contains(q) || $0.body.lowercased().contains(q) }
    }

    var body: some View {
        NavigationStack(path: $path) {
            List {
                ForEach(shown) { note in
                    NavigationLink(value: note.rel) {
                        NoteRow(note: note)
                    }
                }
                .onDelete { offsets in
                    library.delete(offsets.map { shown[$0].rel })
                }
            }
            .listStyle(.plain)
            .overlay {
                if library.notes.isEmpty {
                    ContentUnavailableView("No notes yet", systemImage: "square.and.pencil",
                                           description: Text("Tap the pencil to start one."))
                }
            }
            .searchable(text: $search)
            .refreshable { library.sync() }
            .navigationTitle(library.worldName)
            .navigationDestination(for: String.self) { rel in
                NoteEditor(rel: rel)
            }
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button { showingWorld = true } label: { Image(systemName: "globe") }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button {
                        if let rel = library.create() { path.append(rel) }
                    } label: {
                        Image(systemName: "square.and.pencil")
                    }
                }
            }
            .sheet(isPresented: $showingWorld) { WorldSheet() }
        }
    }
}

struct NoteRow: View {
    let note: Note

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                Text(note.heading).font(.headline).lineLimit(1)
                if note.ink {
                    Image(systemName: "scribble").foregroundStyle(.secondary).font(.caption)
                }
            }
            HStack(spacing: 6) {
                if let date = note.modifiedDate {
                    Text(date, format: .relative(presentation: .named)).foregroundStyle(.secondary)
                }
                Text(note.snippet).foregroundStyle(.secondary).lineLimit(1)
            }
            .font(.subheadline)
        }
        .padding(.vertical, 2)
    }
}

struct WorldSheet: View {
    @EnvironmentObject private var library: Library
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Section("World") {
                    LabeledContent("Name", value: library.worldName)
                    LabeledContent("Notes", value: "\(library.notes.count)")
                    if let last = library.lastSync {
                        LabeledContent("Last checked") { Text(last, style: .relative) }
                    }
                    LabeledContent("This device", value: Library.device)
                }
                Section {
                    Button("Check for changes now") { library.sync() }
                    Button("Switch world…", role: .destructive) {
                        library.close()
                        dismiss()
                    }
                } footer: {
                    Text("Switching only closes the world here; nothing is deleted.")
                }
            }
            .navigationTitle("World")
            .toolbar { Button("Done") { dismiss() } }
        }
    }
}

// MARK: - A note

struct NoteEditor: View {
    @EnvironmentObject private var library: Library
    @Environment(\.scenePhase) private var phase
    let rel: String

    @State private var text = ""
    /// The body as last read from or saved to the world: a save is typed
    /// over it, so what changed elsewhere since merges in.
    @State private var base = ""
    @State private var loaded = false
    @State private var pending: Task<Void, Never>?
    @FocusState private var focused: Bool

    var body: some View {
        TextEditor(text: $text)
            .font(.system(.body, design: .serif))
            .focused($focused)
            .scrollDismissesKeyboard(.interactively)
            .padding(.horizontal, 12)
            .navigationTitle(library.note(rel)?.heading ?? "")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if focused {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Done") { focused = false }
                    }
                }
            }
            .onAppear {
                guard !loaded, let note = library.note(rel) else { return }
                text = note.body
                base = note.body
                loaded = true
                if note.body.isEmpty { focused = true }
            }
            .onChange(of: text) { _, _ in scheduleSave() }
            .onChange(of: library.arrivals) { _, _ in takeArrival() }
            .onChange(of: phase) { _, now in
                if now != .active { saveNow() }
            }
            .onDisappear { saveNow() }
    }

    /// Saves once typing pauses.
    private func scheduleSave() {
        guard loaded, text != base else { return }
        pending?.cancel()
        pending = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(700))
            guard !Task.isCancelled else { return }
            saveNow()
        }
    }

    private func saveNow() {
        pending?.cancel()
        pending = nil
        guard loaded, text != base else { return }
        let sent = text
        guard let merged = library.save(rel: rel, base: base, body: sent) else { return }
        base = merged
        // Another device's words merged in: show them, unless typing went
        // on meanwhile (the next save merges those too).
        if text == sent, merged != sent {
            text = merged
        }
    }

    /// Another device changed this note: with nothing unsaved here, show it.
    private func takeArrival() {
        guard loaded, let note = library.note(rel), note.body != base else { return }
        if text == base {
            text = note.body
            base = note.body
        } else {
            saveNow()
        }
    }
}
