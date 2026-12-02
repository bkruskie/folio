// Sam, a linguistics student, studies how a slang word is defined online. The definitions are
// user-written and contested: the paper must cite them as data about usage, never as
// authoritative fact, and the claims must say so.
import { command, seg, newId } from "./lib.mjs";
export const persona = "Linguistics student studying slang from user-written online definitions";

export default async function run(s) {
  const b = await s.computer();
  s.give(b, "slang-entry.html");
  const pid = await s.createProject(b, "How 'rizz' is defined online");
  const r = await s.importAndWait(b, ["slang-entry.html"]);
  const page = r.assets[0];
  s.expect(page?.extraction === "extracted", "the saved definition page was read");
  const text = (await b.query("asset.text", { asset_id: page.id })).text;
  const q = "Charm or the ability to attract someone, short for charisma.";
  const i = text.indexOf(q);
  const start = [...text.slice(0, i)].length;
  const ev = await b.execute(command("evidence.capture", pid, { asset_id: page.id, char_start: start, char_end: start + [...q].length, kind: "quote" }));
  s.expect(!!ev.id, "the user-written definition saved as a quotation at its place");
  // She states what the source is evidence of: usage, interpreted by her.
  const c1 = await b.execute(command("claim.create", pid, { text: q, kind: "quotation", evidence: [ev.id] }));
  const c2 = await b.execute(command("claim.create", pid, { text: "Online users define rizz as charm, linking it to charisma.", kind: "interpretation", evidence: [ev.id] }));
  const c3 = await b.execute(command("claim.create", pid, { text: "Rizz means charisma.", kind: "argument", evidence: [] }));
  const claims = await b.query("claims.list", {});
  const by = (id) => claims.find((c) => c.id === id);
  s.expect(by(c2.id)?.kind === "interpretation", "her reading of the definition is labelled an interpretation, not a fact");
  s.step(`standing of the bare assertion: ${JSON.stringify(by(c3.id)?.standing ?? by(c3.id)?.gaps ?? null).slice(0, 160)}`);
  // R6: he marks the crowd-written dictionary as user-generated and contested.
  const src = await b.execute(command("source.create", pid, { kind: "web_page", asset_id: page.id, fields: { title: "rizz", container_title: "A crowd-written dictionary", url: "https://dictionary.example.org/rizz" } }));
  const marked = await b.execute(command("source.mark", pid, { marks: ["user_generated", "contested"], note: "Crowd-written definitions" }, { record_id: src.id, expected_revision: src.revision }));
  s.expect(marked.marks.includes("user_generated") && marked.marks.includes("contested"), "the source is marked user-generated and contested");
  const refs = await b.query("references.list", { style: "apa7" });
  s.expect(refs.find((x) => x.source_id === src.id)?.marks?.includes("user_generated"), "the reference list carries the caution");
  const map = await b.query("maps.sources", {});
  s.expect(map.nodes.some((n) => n.id === src.id && n.flags.includes("user_generated")), "the source map shows it as user-generated");
  const view = await s.newPaper(b, pid, "Paper");
  const cites = { type: "paragraph", attrs: { segmentId: seg() }, content: [{ type: "text", text: "Rizz is charm " },
    { type: "citation", attrs: { citationId: newId("cit"), claimId: null, evidenceIds: [], sourceIds: [src.id], locator: null } }] };
  await s.savePaper(b, pid, view, { type: "doc", content: [cites] }, []);
  const check = await b.query("citations.check", { style: "apa7" });
  s.expect(check.findings.some((f) => f.kind === "marked_source" && /user-generated/.test(f.message)), "the citation check reminds him to cite it as usage, not authority");
  const report = await b.query("citations.report", { style: "apa7" });
  s.step(`citation report mentions the caution: ${/user-generated/.test(report.text)}`);
}
