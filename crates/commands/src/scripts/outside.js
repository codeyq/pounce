// Talks to Pounce over the Model Context Protocol: to the window when it is open, else to a Pounce of its own. (Node)
class Outside {
  constructor(program, options) {
    const { spawn } = require("node:child_process");
    this.p = spawn(program || process.env.POUNCE || PROGRAM, ["mcp", ...(options || [])], { stdio: ["pipe", "pipe", "inherit"] });
    this.n = 0;
    this.waiting = new Map();
    let rest = "";
    this.p.stdout.setEncoding("utf8");
    this.p.stdout.on("data", (d) => {
      rest += d;
      let i;
      while ((i = rest.indexOf("\n")) >= 0) {
        const line = rest.slice(0, i);
        rest = rest.slice(i + 1);
        if (!line.trim()) continue;
        const m = JSON.parse(line);
        const w = m.method === undefined && this.waiting.get(m.id);
        if (!w) continue;
        this.waiting.delete(m.id);
        if (m.error) w.no(new PounceError(m.error.message || "error"));
        else w.yes(m.result);
      }
    });
    this.p.on("exit", () => {
      for (const w of this.waiting.values()) w.no(new PounceError("Pounce has ended"));
      this.waiting.clear();
    });
  }
  send(m) {
    this.p.stdin.write(JSON.stringify(m) + "\n");
  }
  ask(method, params) {
    const id = ++this.n;
    return new Promise((yes, no) => {
      this.waiting.set(id, { yes, no });
      this.send({ jsonrpc: "2.0", id, method, params });
    });
  }
  async open() {
    await this.ask("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "pounce-javascript", version: VERSION } });
    this.send({ jsonrpc: "2.0", method: "notifications/initialized" });
    return this;
  }
  async call(tool, args) {
    const r = await this.ask("tools/call", { name: "command_run", arguments: { id: tool, args } });
    const text = (r.content || []).filter((c) => c.type === "text").map((c) => c.text).join("\n");
    if (r.isError) {
      let t = text;
      try {
        t = JSON.parse(text).error || text;
      } catch (e) {}
      throw new PounceError(t);
    }
    if (r.structuredContent !== undefined) return r.structuredContent;
    try {
      return JSON.parse(text);
    } catch (e) {
      return text;
    }
  }
  close() {
    this.p.stdin.end();
  }
}
// A Pounce to talk to. program: the pounce executable (default: POUNCE in the environment, else where this file was made).
// Every command is a promise.
async function connect(program, options) {
  return new Pounce(await new Outside(program, options).open());
}
module.exports = { connect, Pounce, PounceError, TOOLS };
