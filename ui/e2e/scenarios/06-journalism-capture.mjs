// Dev, a journalism student, cites a news article and a social media post. He saves pages from
// his browser (here: saved HTML files, since Folio Capture's extension is not run in this test),
// and his course requires strict offline isolation on lab computers.
import { command } from "./lib.mjs";
export const persona = "Journalism student citing a news page and a social post, with strict isolation on";

export default async function run(s) {
  const b = await s.computer();
  s.give(b, "news-article.html");
  s.give(b, "social-post.html");
  const pid = await s.createProject(b, "Bus lanes: a news feature");
  const net = await b.query("network.status", {});
  s.expect(net.strict_isolation === true, `strict isolation is on by default (“${net.summary}”)`);
  s.expect(net.outbound_requests === 0, "Folio made no outbound requests");
  const r = await s.importAndWait(b, ["news-article.html", "social-post.html"]);
  s.expect(r.assets.filter((a) => a.extraction === "extracted").length === 2, "both pages were read");
  const news = r.assets.find((a) => a.name === "news-article.html");
  const det = await b.query("source.detect", { asset_id: news.id });
  const dj = JSON.stringify(det);
  s.expect(dj.includes("Council approves new bus lanes") && dj.includes("2026"), "the news page's own citation tags give its title and date");
  s.expect(dj.includes("news.example.org"), "the page's canonical address is found (for the reference)");
  const post = r.assets.find((a) => a.name === "social-post.html");
  const pd = JSON.stringify(await b.query("source.detect", { asset_id: post.id }));
  s.step(`social post details found: ${pd.length > 50 ? "some" : "none"}`);
  // The capture switch in the bridge: the receiver is not started here.
  const cap = await b.query("capture.status", {});
  s.step(`Folio Capture: ${cap.enabled ? "on" : "off"} (the browser extension is not exercised in this run)`);
  // R6: a social-media post kind, cited with handle, date, first words and platform.
  const src = await b.execute(command("source.create", pid, { kind: "social_post", asset_id: post.id,
    fields: { title: "Bus lanes on Main Street open Monday. Expect delays on the 14 and 22 for the first week.", handle: "citytransit", issued: "2026-03-02", container_title: "X", url: "https://x.com/citytransit/status/1", retrieved: "2026-03-03" } }));
  s.expect((src.marks ?? []).includes("user_generated"), "a social post is marked user-generated");
  for (const [style, want] of [["apa7", /^@citytransit\. \(2026, March 2\)\. Bus lanes on Main Street.*\[Post\]\. X\. https:\/\/x\.com/],
    ["mla9", /^@citytransit\. \u201CBus lanes on Main Street.*\u201D X, 2 Mar\. 2026, x\.com\/citytransit\/status\/1\. Accessed 3 Mar\. 2026\./],
    ["chicago17_author_date", /^@citytransit\. 2026\. \u201CBus lanes.*\u201D X, March 2, 2026\./]]) {
    const refs = await b.query("references.list", { style });
    const r = refs.find((x) => x.source_id === src.id);
    s.expect(want.test(r?.text ?? ""), `${style}: “${r?.text}”`);
  }
  // Strict isolation also governs code runs (no network for student code).
  const settings = await b.query("compute.settings", {});
  s.expect(settings.strict_isolation === true, "code runs follow strict isolation");
}
