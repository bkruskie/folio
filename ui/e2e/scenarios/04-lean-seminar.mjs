// Priya, a mathematics student, proves a lemma in Lean for a seminar paper. Folio never
// downloads Lean; on a computer without it, the check must say so plainly and record nothing
// as "checked".
import { command, doc, para, newId } from "./lib.mjs";
export const persona = "Mathematics student, a lemma proved in Lean for a seminar paper (Lean not installed)";

export default async function run(s) {
  const b = await s.computer();
  const pid = await s.createProject(b, "Seminar: a lemma on primes");
  const view = await s.newPaper(b, pid, "Seminar paper");
  const seg = newId("seg");
  const saved = await s.savePaper(b, pid, view, doc(
    para("Lemma 1. For every natural number n, n + 0 = n."),
    { type: "codeBlock", attrs: { segmentId: seg, language: "lean" }, content: [{ type: "text", text: "theorem add_zero' (n : Nat) : n + 0 = n := rfl\n" }] },
  ), [{ segment_id: seg, origin: { type: "typed" } }]);
  const interp = await b.query("compute.interpreters", {});
  const lean = interp.interpreters.find((i) => i.language === "lean" || i.language === "lake");
  try {
    const r = await b.call("code_run", { command: command("code.run", pid, { document_id: saved.summary.id, segment_id: seg }) });
    if (lean) s.expect(/"ok":true|checked/.test(JSON.stringify(r)), "Lean checked the proof");
    else s.problem(`a Lean check ran without Lean installed: ${JSON.stringify(r).slice(0, 200)}`);
  } catch (e) {
    if (lean) s.problem(`the Lean check failed: ${e.message}`);
    else s.expect(/Lean/.test(e.message) && /never downloads/.test(e.message), `without Lean, the check says so (“${e.message}”)`);
  }
  const runs = await b.query("code.runs", { document_id: saved.summary.id });
  s.expect(lean || (Array.isArray(runs) ? runs.length === 0 : (runs.runs ?? []).length === 0), "no run is recorded when nothing ran");
}
