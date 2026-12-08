// Pounce in Shortcuts. Made of the table of intents (crates/commands/src/scripts/intents.rs); built by tools/intents.sh.
import AppIntents
import ExtensionFoundation
import Foundation

@main struct PounceIntents: AppIntentsExtension {}

func link(_ name: String, _ args: [(String, String?)]) -> OpenURLIntent {
    let plain = CharacterSet(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")
    let q = args.compactMap { k, v in v.flatMap { $0.isEmpty ? nil : k + "=" + ($0.addingPercentEncoding(withAllowedCharacters: plain) ?? "") } }
    return OpenURLIntent(URL(string: "pounce://intent/" + name + (q.isEmpty ? "" : "?" + q.joined(separator: "&")))!)
}
struct Play: AppIntent {
    static let title: LocalizedStringResource = "Play"
    func perform() async throws -> some IntentResult & OpensIntent { .result(opensIntent: link("play", [])) }
}
struct Stop: AppIntent {
    static let title: LocalizedStringResource = "Stop"
    func perform() async throws -> some IntentResult & OpensIntent { .result(opensIntent: link("stop", [])) }
}
struct GoTo: AppIntent {
    static let title: LocalizedStringResource = "Go to"
    @Parameter(title: "Time") var time: String
    func perform() async throws -> some IntentResult & OpensIntent { .result(opensIntent: link("go_to", [("time", time)])) }
}
struct OpenProject: AppIntent {
    static let title: LocalizedStringResource = "Open project"
    @Parameter(title: "File") var path: String
    func perform() async throws -> some IntentResult & OpensIntent { .result(opensIntent: link("open_project", [("path", path)])) }
}
struct SaveProject: AppIntent {
    static let title: LocalizedStringResource = "Save project"
    func perform() async throws -> some IntentResult & OpensIntent { .result(opensIntent: link("save_project", [])) }
}
struct ImportMedia: AppIntent {
    static let title: LocalizedStringResource = "Import media"
    @Parameter(title: "File") var path: String
    @Parameter(title: "Bin") var bin: String?
    func perform() async throws -> some IntentResult & OpensIntent { .result(opensIntent: link("import_media", [("path", path), ("bin", bin)])) }
}
struct AddMarker: AppIntent {
    static let title: LocalizedStringResource = "Add marker"
    @Parameter(title: "Name") var name: String?
    @Parameter(title: "Time") var time: String?
    func perform() async throws -> some IntentResult & OpensIntent { .result(opensIntent: link("add_marker", [("name", name), ("time", time)])) }
}
struct Render: AppIntent {
    static let title: LocalizedStringResource = "Render"
    @Parameter(title: "Preset") var preset: String?
    @Parameter(title: "File") var path: String?
    func perform() async throws -> some IntentResult & OpensIntent { .result(opensIntent: link("render", [("preset", preset), ("path", path)])) }
}
struct RunMacro: AppIntent {
    static let title: LocalizedStringResource = "Run macro"
    @Parameter(title: "Name") var name: String
    func perform() async throws -> some IntentResult & OpensIntent { .result(opensIntent: link("run_macro", [("name", name)])) }
}
struct RunRecipe: AppIntent {
    static let title: LocalizedStringResource = "Run recipe"
    @Parameter(title: "Identifier") var id: String
    func perform() async throws -> some IntentResult & OpensIntent { .result(opensIntent: link("run_recipe", [("id", id)])) }
}
struct RunScript: AppIntent {
    static let title: LocalizedStringResource = "Run script"
    @Parameter(title: "Name") var name: String
    func perform() async throws -> some IntentResult & OpensIntent { .result(opensIntent: link("run_script", [("name", name)])) }
}
