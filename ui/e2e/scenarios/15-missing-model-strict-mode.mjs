// Jordan opens the Assistant on a fresh install (no model), then assigns Ollama, which is not
// running, then a model in LM Studio that was deleted. Each time Folio must say what is wrong
// and what to do, answer nothing, and make no request beyond this computer.
import { createServer } from "node:net";
import { command } from "./lib.mjs";

/** A port on this computer where nothing listens (a stopped Ollama; 11434 may be taken here). */
const freePort = () => new Promise((r) => { const srv = createServer().listen(0, "127.0.0.1", () => { const p = srv.address().port; srv.close(() => r(p)); }); });
export const persona = "Student trying the assistant with no model, a stopped Ollama and a deleted model (strict isolation)";

export default async function run(s) {
  const b = await s.computer();
  const pid = await s.createProject(b, "Assistant without a model");
  // What the student sees: starting a conversation and asking a first question.
  const say = async (label) => {
    let session;
    try {
      session = await b.execute(command("assistant.start", pid, { mode: "research" }));
    } catch (e) {
      s.step(`${label}: “${e.message}”`);
      return e.message;
    }
    try {
      const r = await b.call("assistant_ask", { command: command("assistant.ask", pid, { session_id: session.id, question: "What do my sources say about sleep?", scope: [] }) });
      const said = JSON.stringify(r);
      if (r.outcome !== "failed") { s.problem(`${label}: an answer came back without a working model (${said.slice(0, 160)})`); return said; }
      // What the Assistant panel shows for the failed exchange: the recorded reason.
      const all = JSON.stringify(await b.query("ai.sessions", {}));
      const why = /[A-Z][^".]* is not running[^"]*/.exec(all)?.[0] ?? /could not reach[^"]*/.exec(all)?.[0] ?? "(no reason recorded)";
      s.expect(/is not running on this computer\. Start Ollama, then ask again/.test(why), "the failed request says Ollama is not running and what to do");
      s.step(`${label}: the session started; the request failed and the panel says “The model did not answer: ${why}”`);
      return why;
    } catch (e) {
      s.step(`${label}: the session started; asking said “${e.message}”`);
      return e.message;
    }
  };
  const none = await say("no model assigned");
  s.expect(/model/i.test(none) && /(Settings|Models|assign)/i.test(none), "with no model, Folio says to assign one in Models");
  const roles = await b.query("models.roles", {});
  const set = (writing) => b.execute(command("settings.model_roles.set", null, { writing, reasoning: writing, vision: null, embeddings: null }, { record_id: "model_roles", expected_revision: roles.revision }));
  await set({ backend: "ollama", model: "llama3.2", port: await freePort() });
  const stopped = await say("Ollama assigned but not running");
  const test = await b.call("test_model_role", { role: "writing" });
  s.step(`Test (writing role): ${JSON.stringify(test).slice(0, 240)}`);
  s.expect(/not running|could not reach|no answer|not reachable|connection/i.test(JSON.stringify(test) + stopped), "a stopped Ollama is named as not reachable on this computer");
  const net = await b.query("network.status", {});
  s.expect(net.outbound_requests === 0 && net.strict_isolation, "no request left this computer; strict isolation stays on");
  // A host other than this computer cannot even be written down.
  try {
    await b.execute(command("settings.model_roles.set", null, { writing: { backend: "ollama", model: "x", port: 11434, host: "10.0.0.5" }, reasoning: null, vision: null, embeddings: null }, { record_id: "model_roles", expected_revision: (await b.query("models.roles", {})).revision }));
    s.problem("a model on another computer was accepted");
  } catch (e) { s.step(`another computer's model is refused: “${e.message}”`); }
  // The built-in runtime with nothing loaded.
  const r2 = await b.query("models.roles", {});
  await b.execute(command("settings.model_roles.set", null, { writing: { backend: "built_in", model: "", port: null }, reasoning: null, vision: null, embeddings: null }, { record_id: "model_roles", expected_revision: r2.revision }));
  const builtIn = await say("built-in runtime with no model loaded");
  s.expect(/load|no model/i.test(builtIn), "with nothing loaded, Folio says to load a model");
  const st = await b.query("provenance.ai_statement", {});
  const md = st.markdown ?? "";
  const line = md.split("\n").find((l) => l.includes("Sessions:")) ?? "";
  s.step(`the AI statement: “${line.trim()}”`);
  if (/Sessions: [1-9]/.test(md)) s.expect(/no model answered/.test(md), "sessions in which no model answered are named so in the AI statement");
}
