// Citation details a page declares about itself, as detected. Never invented: a field the page
// does not state is left out, and Folio shows it as unknown until the student fills it in.
//
// Precedence, most specific first: Highwire `citation_*` tags (what Google Scholar reads), then
// Dublin Core (`DC.*` / `dc.*` / `dcterms.*`), then schema.org JSON-LD, then OpenGraph / article
// tags, then the document's <title>. `found_in` lists which of these supplied anything.

const clean = (s) =>
  typeof s === "string" ? s.replace(/[\u0000-\u001f\u007f]/g, " ").replace(/\s+/g, " ").trim() : "";

/** @param {{name:string, content:string}[]} metas */
function byName(metas) {
  const m = new Map();
  for (const { name, content } of metas) {
    const k = clean(name).toLowerCase();
    const v = clean(content);
    if (!k || !v) continue;
    if (!m.has(k)) m.set(k, []);
    m.get(k).push(v);
  }
  return m;
}

const first = (m, ...keys) => {
  for (const k of keys) {
    const v = m.get(k);
    if (v && v.length) return v[0];
  }
  return undefined;
};
const all = (m, ...keys) => {
  for (const k of keys) {
    const v = m.get(k);
    if (v && v.length) return v;
  }
  return [];
};

/** A DOI from a `doi:` / URL form or a bare 10.x/y; undefined if it does not look like one. */
export function doiFrom(raw) {
  const s = clean(raw).replace(/^(doi:\s*|https?:\/\/(dx\.)?doi\.org\/)/i, "");
  return /^10\.\d{4,9}\/\S+$/.test(s) ? s : undefined;
}

/** Flatten JSON-LD blocks (arrays and @graph) into objects. */
function ldObjects(blocks) {
  const out = [];
  const walk = (v) => {
    if (Array.isArray(v)) v.forEach(walk);
    else if (v && typeof v === "object") {
      out.push(v);
      if (v["@graph"]) walk(v["@graph"]);
    }
  };
  for (const b of blocks) {
    try {
      walk(typeof b === "string" ? JSON.parse(b) : b);
    } catch {
      /* not JSON: ignored, never guessed at */
    }
  }
  return out;
}

const CREATIVE = /^(ScholarlyArticle|Article|NewsArticle|BlogPosting|Report|Book|Chapter|WebPage|TechArticle|Thesis|CreativeWork)$/;
const typeOf = (o) => [].concat(o["@type"] || []).map(String);
const nameOf = (v) =>
  typeof v === "string" ? clean(v) : v && typeof v === "object" ? clean(v.name || [v.givenName, v.familyName].filter(Boolean).join(" ")) : "";

/**
 * @param {{metas:{name:string,content:string}[], jsonld:string[], title?:string, url?:string}} page
 * @returns the detected fields (only those found) and `found_in`.
 */
export function metadataFrom({ metas = [], jsonld = [], title = "", url = "" }) {
  const m = byName(metas);
  const found = new Set();
  const out = { authors: [] };
  const take = (field, value, from) => {
    if (value === undefined || value === "" || out[field] !== undefined) return;
    out[field] = value;
    found.add(from);
  };
  const takeAuthors = (list, from) => {
    const names = list.map(clean).filter(Boolean);
    if (!out.authors.length && names.length) {
      out.authors = [...new Set(names)];
      found.add(from);
    }
  };

  // 1. Highwire
  take("title", first(m, "citation_title"), "citation");
  takeAuthors(all(m, "citation_author"), "citation");
  take("issued", first(m, "citation_publication_date", "citation_date", "citation_online_date"), "citation");
  take("container_title", first(m, "citation_journal_title", "citation_conference_title", "citation_book_title"), "citation");
  take("publisher", first(m, "citation_publisher"), "citation");
  take("doi", doiFrom(first(m, "citation_doi") || ""), "citation");
  take("isbn", first(m, "citation_isbn"), "citation");
  take("volume", first(m, "citation_volume"), "citation");
  take("issue", first(m, "citation_issue"), "citation");
  const fp = first(m, "citation_firstpage");
  const lp = first(m, "citation_lastpage");
  take("pages", fp ? (lp ? `${fp}-${lp}` : fp) : undefined, "citation");

  // 2. Dublin Core
  take("title", first(m, "dc.title", "dcterms.title"), "dublin_core");
  takeAuthors(all(m, "dc.creator", "dcterms.creator"), "dublin_core");
  take("issued", first(m, "dc.date", "dcterms.date", "dcterms.issued", "dc.date.issued"), "dublin_core");
  take("publisher", first(m, "dc.publisher", "dcterms.publisher"), "dublin_core");
  for (const id of all(m, "dc.identifier", "dcterms.identifier")) take("doi", doiFrom(id), "dublin_core");

  // 3. schema.org JSON-LD (the main creative work on the page)
  const objs = ldObjects(jsonld);
  const work = objs.find((o) => typeOf(o).some((t) => CREATIVE.test(t) && t !== "WebPage")) || objs.find((o) => typeOf(o).some((t) => CREATIVE.test(t)));
  if (work) {
    take("title", clean(work.headline || work.name || ""), "json_ld");
    takeAuthors([].concat(work.author || []).map(nameOf), "json_ld");
    take("issued", clean(work.datePublished || work.dateCreated || ""), "json_ld");
    take("publisher", nameOf(work.publisher), "json_ld");
    const part = work.isPartOf && (Array.isArray(work.isPartOf) ? work.isPartOf[0] : work.isPartOf);
    take("container_title", nameOf(part), "json_ld");
    take("doi", doiFrom(String(work.doi || (work.sameAs && [].concat(work.sameAs).find((s) => /doi\.org/.test(s))) || "")), "json_ld");
    take("isbn", clean(String(work.isbn || "")), "json_ld");
  }

  // 4. OpenGraph and article tags
  take("title", first(m, "og:title", "twitter:title"), "open_graph");
  takeAuthors(all(m, "article:author", "author"), "open_graph");
  take("issued", first(m, "article:published_time"), "open_graph");
  take("container_title", first(m, "og:site_name"), "open_graph");

  // 5. The document's own title
  take("title", clean(title), "title");

  if (!out.authors.length) delete out.authors;
  // Remove URL-valued "authors" (some sites put a profile link in article:author).
  if (out.authors) {
    out.authors = out.authors.filter((a) => !/^https?:\/\//i.test(a));
    if (!out.authors.length) delete out.authors;
  }
  out.authors = out.authors || [];
  out.found_in = [...found];
  void url;
  return out;
}

/**
 * The same inputs, scanned from an HTML string (for tests and for pages read without a DOM).
 * Only <meta>, <title> and JSON-LD <script> elements are read.
 */
export function scanHtml(html) {
  const metas = [];
  const attr = (tag, a) => {
    const r = new RegExp(`\\b${a}\\s*=\\s*("([^"]*)"|'([^']*)'|([^\\s>]+))`, "i").exec(tag);
    return r ? decode(r[2] ?? r[3] ?? r[4] ?? "") : undefined;
  };
  for (const [tag] of html.matchAll(/<meta\b[^>]*>/gi)) {
    const name = attr(tag, "name") ?? attr(tag, "property");
    const content = attr(tag, "content");
    if (name && content !== undefined) metas.push({ name, content });
  }
  const jsonld = [...html.matchAll(/<script\b[^>]*type\s*=\s*["']application\/ld\+json["'][^>]*>([\s\S]*?)<\/script>/gi)].map((x) => x[1]);
  const t = /<title\b[^>]*>([\s\S]*?)<\/title>/i.exec(html);
  return { metas, jsonld, title: t ? decode(t[1]) : "" };
}

function decode(s) {
  return s
    .replace(/&quot;/g, '"')
    .replace(/&#39;|&apos;/g, "'")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&#(\d+);/g, (_, n) => String.fromCodePoint(Number(n)))
    .replace(/&amp;/g, "&");
}
