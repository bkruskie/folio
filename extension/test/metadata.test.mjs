import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { metadataFrom, scanHtml, doiFrom } from "../lib/metadata.js";

const fixture = (n) => scanHtml(readFileSync(new URL(`./fixtures/${n}`, import.meta.url), "utf8"));

test("Highwire citation tags come first and are taken as written", () => {
  const m = metadataFrom(fixture("scholarly.html"));
  assert.equal(m.title, "Designing responsibility: thresholds & autonomy");
  assert.deepEqual(m.authors, ["Rivera, Ana", "Okafor, Chidi"]);
  assert.equal(m.issued, "2024/03/05", "dates are passed on as found; Folio decides what is valid");
  assert.equal(m.container_title, "Journal of Strategic Studies");
  assert.equal(m.doi, "10.1080/01402390.2024.1234567");
  assert.equal(m.pages, "211-240");
  assert.equal(m.volume, "47");
  assert.equal(m.issue, "2");
  assert.equal(m.publisher, "Taylor & Francis", "filled from JSON-LD when the citation tags lack it");
  assert.deepEqual(m.found_in.sort(), ["citation", "json_ld"]);
});

test("JSON-LD in a @graph supplies a news article; a profile URL is not an author", () => {
  const m = metadataFrom(fixture("news.html"));
  assert.equal(m.title, "Ports reopen after storm");
  assert.deepEqual(m.authors, ["Jordan Lee"]);
  assert.equal(m.issued, "2025-11-02");
  assert.equal(m.publisher, "Coast Dispatch Media");
  assert.equal(m.container_title, "Coast Dispatch");
  assert.equal(m.doi, undefined);
});

test("nothing declared means nothing invented", () => {
  const m = metadataFrom(fixture("bare.html"));
  assert.deepEqual(m, { title: "Notes on rivers", authors: [], found_in: ["title"] });
  const empty = metadataFrom({});
  assert.deepEqual(empty, { authors: [], found_in: [] });
});

test("DOIs are recognised only in DOI form", () => {
  assert.equal(doiFrom("https://doi.org/10.1000/xyz.1"), "10.1000/xyz.1");
  assert.equal(doiFrom("doi: 10.1000/abc"), "10.1000/abc");
  assert.equal(doiFrom("ISBN 978-0-00"), undefined);
  assert.equal(doiFrom("10.12/short"), undefined);
});
