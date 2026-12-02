// Sam, a linguistics student, studies how a slang word is defined online. The definitions are
// user-written and contested: the paper must cite them as data about usage, never as
// authoritative fact, and the claims must say so.
import { command } from "./lib.mjs";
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
  s.limitation("Folio has no way to mark a source as user-generated or contested (e.g. a crowd-written dictionary): the student can only say so in a note or claim");
}
