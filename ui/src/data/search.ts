// One search across everything in a project, and across the projects the student included
// (ADR-0063). Read-only queries; including a project in library search is a recorded choice.
import type { FindQuery } from "../contracts/FindQuery";
import type { FindResults } from "../contracts/FindResults";
import type { LibrarySearch } from "../contracts/LibrarySearch";
import { makeCommand } from "./contractCheck.ts";
import type { CoreTransport } from "./transport.ts";

export interface SearchApi {
  everything(query: FindQuery): Promise<FindResults>;
  people(): Promise<{ id: string; name: string }[]>;
  library(text: string): Promise<LibrarySearch>;
  shared(): Promise<string[]>;
  share(projectId: string, shared: boolean): Promise<unknown>;
}

export function searchFrom(t: CoreTransport): SearchApi {
  return {
    everything: (query) => t.query("search.everything", { query }),
    people: () => t.query("search.people"),
    library: (text) => t.query("library.search", { text }),
    shared: () => t.query("library.search.shared"),
    share: (projectId, shared) =>
      t.execute(makeCommand("project.search.share", null, { shared }, { record_id: projectId, expected_revision: null })),
  };
}

/** A snippet's text split into plain and matched runs (matches are marked U+E000 … U+E001). */
export function snippetParts(s: string): { text: string; match: boolean }[] {
  const out: { text: string; match: boolean }[] = [];
  let match = false;
  let cur = "";
  for (const c of s) {
    if (c === "" || c === "") {
      if (cur) out.push({ text: cur, match });
      cur = "";
      match = c === "";
    } else cur += c;
  }
  if (cur) out.push({ text: cur, match });
  return out;
}
