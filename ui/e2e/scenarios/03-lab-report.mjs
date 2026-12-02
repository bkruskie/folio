// Tomás, a physics undergraduate, writes a pendulum lab report: his measurements are in a CSV,
// his analysis is a short Python script, and he needs an equation and a plot in the paper.
// He will try to import the CSV first (it used to be refused), then run his code in Folio.
import { command, doc, heading, para, newId } from "./lib.mjs";
export const persona = "STEM undergraduate, lab report with a CSV of data, Python and equations";

export default async function run(s) {
  const b = await s.computer();
  s.give(b, "pendulum.csv");
  const pid = await s.createProject(b, "PHYS 151 lab 3: the simple pendulum");
  const r = await s.importAndWait(b, ["pendulum.csv"]);
  const csv = r.assets.find((a) => a.name === "pendulum.csv");
  if (s.expect(csv?.extraction === "extracted", "the CSV of measurements is imported and read")) {
    const text = await b.query("asset.text", { asset_id: csv.id });
    s.expect(JSON.stringify(text).includes("0.6,1.55"), "its rows are kept exactly");
  } else {
    const t = (await b.query("tasks.list")).find((x) => x.label === "Import pendulum.csv");
    s.step(`refused: ${t?.error}`);
  }

  const view = await s.newPaper(b, pid, "Lab report");
  const codeSeg = newId("seg");
  const body = doc(
    heading(1, "Method"),
    para("The period was measured for five lengths; the expected period is given by Equation 1."),
    { type: "mathBlock", attrs: { segmentId: newId("seg"), latex: "T = 2\\pi\\sqrt{L/g}", label: "eq:period", numbered: true } },
    { type: "codeBlock", attrs: { segmentId: codeSeg, language: "python" }, content: [{ type: "text", text: "import math\nprint(round(2*math.pi*math.sqrt(1.0/9.81), 3))\n" }] },
  );
  let saved;
  try {
    saved = await s.savePaper(b, pid, view, body, [{ segment_id: codeSeg, origin: { type: "typed" } }]);
    s.step("saved a paper with an equation and a Python block");
  } catch (e) {
    s.problem(`the paper with an equation and code was refused: ${e.message}`);
    return;
  }
  const interp = await b.query("compute.interpreters", {});
  s.step(`interpreters found: ${interp.interpreters.map((i) => `${i.language} ${i.version}`).join(", ") || "none"}; isolation ${interp.isolation_supported ? "available" : "not available"}`);
  try {
    const run = await s.time("run a Python block in the sandbox", () => b.call("code_run", { command: command("code.run", pid, { document_id: saved.summary.id, segment_id: codeSeg }) }));
    const out = JSON.stringify(run);
    s.expect(out.includes("2.006"), "the run printed the expected period (2.006 s)");
  } catch (e) {
    s.problem(`the Python run failed: ${e.message}`);
  }
  const math = await b.query("math.check", { latex: "T = 2\\pi\\sqrt{L/g" }).catch((e) => ({ problem: e.message }));
  s.expect(!!math.problem || math.ok === false, `a broken equation is explained (“${math.problem}”)`);
}
