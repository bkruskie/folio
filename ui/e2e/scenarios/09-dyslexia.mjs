// Noor has dyslexia. She types fast and phonetically, relies on spelling suggestions, and finds
// dense text hard to read. She needs the spelling check to suggest the word she meant, to explain
// rather than just mark, and to never change her text without her.
import { newId } from "./lib.mjs";
export const persona = "Student with dyslexia relying on spelling suggestions";

export default async function run(s) {
  const b = await s.computer();
  const pid = await s.createProject(b, "Reflective essay");
  const view = await s.newPaper(b, pid, "Essay");
  const cases = [["becuase", "because"], ["definately", "definitely"], ["thier", "their"], ["wich", "which"], ["enviroment", "environment"], ["seperate", "separate"], ["recieve", "receive"], ["neccessary", "necessary"], ["goverment", "government"], ["occured", "occurred"]];
  const segs = cases.map(([w]) => ({ segment_id: newId("seg"), kind: "paragraph", text: `I think this is important ${w} of the reading.` }));
  const rep = await s.time("writing check, 10 passages", () => b.call("writing_check", { request: { document_id: view.summary.id, segments: segs, deep: false } }));
  let right = 0;
  for (const [w, want] of cases) {
    const i = rep.issues.find((x) => x.flagged.toLowerCase() === w);
    if (!i) { s.problem(`“${w}” was not flagged`); continue; }
    if (i.suggestions[0] === want) right++;
    else s.limitation(`for “${w}” the first suggestion is “${i.suggestions[0] ?? "none"}”, not “${want}”`);
  }
  s.measure("misspellings with the intended word suggested first", right, `of ${cases.length}`);
  s.expect(right >= 8, "the intended word comes first for most phonetic misspellings");
  s.expect(rep.issues.every((i) => i.message && i.message.length > 10), "each issue explains itself in words");
  s.limitation("reading comfort (dyslexia-friendly font, line spacing, text size) is not covered here: the accessibility settings belong to another workstream");
}
