//! Assistants of this Mac and their settings (`crate::assistants`).
use super::*;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "assistants", title: "Assistants", zh: "助手", core: false, ro: false, destr: false, idem: true, ops: &["list", "show", "connect", "disconnect", "test"],
            desc: "Programs on this Mac that can use Pounce over MCP (Claude Desktop, Claude Code, Cursor, VS Code, Windsurf, Gemini CLI, Codex). op=list: which are installed, whether their settings name this Pounce, and what agents may do ; show(id): the file and what would be written ; connect(id, agreed=true) writes the entry of Pounce and leaves everything else as it is, with a copy of the file beside it ; disconnect(id, agreed=true) takes it out ; test(id) starts the server as the assistant would and says hello. connect and disconnect are for the person at this Mac, not for agents. Nothing is sent anywhere.",
            schema: || obj(json!({"id": st("Assistant (see list)."), "agreed": boolean("connect, disconnect: the person has seen what will be written.")})), run: crate::assistants::run }.into(),
    ]
}
