// The translation of macOS (the Translation framework, which has no other interface than this language's). Nothing is downloaded and nobody is asked: only
// languages that lie on this Mac are used (`installedSource`), and the text stays on it. The framework answers on the main queue, so it has a process of its own
// whose main thread does nothing else (`pounce translate-host`): a line of JSON in, a line of JSON out, until there are no more.
import Dispatch
import Foundation
import Translation

private func say(_ o: [String: Any]) {
    guard let d = try? JSONSerialization.data(withJSONObject: o) else { return }
    FileHandle.standardOutput.write(d + Data([10]))
}
@available(macOS 26.0, *)
private func work(_ line: String) async -> [String: Any] {
    guard let o = (try? JSONSerialization.jsonObject(with: Data(line.utf8))) as? [String: Any], let from = o["from"] as? String, let to = o["to"] as? String else { return ["error": "no question"] }
    let (a, b) = (Locale.Language(identifier: from), Locale.Language(identifier: to))
    guard let texts = o["texts"] as? [String] else {
        switch await LanguageAvailability().status(from: a, to: b) {
        case .installed: return ["status": "installed"]
        case .supported: return ["status": "supported"]
        default: return ["status": "unsupported"]
        }
    }
    do {
        let session = TranslationSession(installedSource: a, target: b)
        guard await session.isReady else { return ["error": "the languages are not installed"] }
        let asked = texts.enumerated().map { TranslationSession.Request(sourceText: $0.element, clientIdentifier: String($0.offset)) }
        var out = [String](repeating: "", count: texts.count)
        for x in try await session.translations(from: asked) {
            if let i = x.clientIdentifier.flatMap({ Int($0) }), out.indices.contains(i) { out[i] = x.targetText }
        }
        return ["texts": out]
    } catch { return ["error": (error as NSError).localizedDescription] }
}
/// Answers until its input ends; it does not come back.
@_cdecl("pn_translate_host")
public func pnTranslateHost() {
    guard #available(macOS 26.0, *) else {
        say(["status": "too old"])
        exit(0)
    }
    Task.detached {
        while let line = readLine() {
            say(await work(line))
        }
        exit(0)
    }
    dispatchMain()
}
