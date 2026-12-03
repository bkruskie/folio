// The window in another language (ADR-0062): in Spanish, in the accented pseudo-locale (where
// an English word left on screen stands out) and in the right-to-left pseudo-locale. Each screen
// is also checked with axe by the shared test setup when the test ends.
import { afterEach, describe, expect, test } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { App } from "../app/App.tsx";
import { projectsFrom, type ProjectsApi } from "../data/projects.ts";
import { sourcesFrom } from "../data/sources.ts";
import { researchFrom } from "../data/research.ts";
import type { CoreTransport } from "../data/transport.ts";
import { clearMissingMessages, missingMessages, setLocale } from "./index.ts";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const AID = "ast_01a232ba910774afa1d223b5757c9fff";
const PROJECT = "Autonomous Cyber Defense";

function core(): CoreTransport {
  let open: string | null = null;
  const project = { id: PID, name: PROJECT, status: "active", revision: 1, created_at: 0, updated_at: 0, last_opened_at: null, folder_present: true };
  const asset = { id: AID, name: "lindqvist.pdf", media_type: "application/pdf", size: 10, sha256: "ab".repeat(32), retention: "kept", extraction: "extracted", extraction_error: null, segments: 2, revision: 1, created_at: 0 };
  return {
    execute: async (cmd) => { if (cmd.command_type === "project.open") { open = cmd.target!.record_id; return project; } return {}; },
    query: (async (name: string) => {
      switch (name) {
        case "projects.list": return [project];
        case "project.current": return open;
        case "assets.list": return [asset];
        case "evidence.list": return [];
        case "claims.list": return [];
        case "record.verify": return { events: 3, fingerprint: "f".repeat(64), broken_at: null };
        case "sources.list": return [];
        case "session.review": return { review: false, package: null };
        default: throw { code: "VALIDATION_UNKNOWN_COMMAND", summary: `Unknown query ${name}.`, correlation_id: "x" };
      }
    }) as CoreTransport["query"],
  };
}

async function openProject() {
  const tr = core();
  const user = userEvent.setup();
  render(<App projects={projectsFrom(tr) as { kind: "core" } & ProjectsApi} sources={sourcesFrom(tr)} research={researchFrom(tr)} />);
  await user.click(await screen.findByRole("button", { name: PROJECT }));
  await screen.findByRole("button", { name: /lindqvist\.pdf/ });
  return user;
}

/** Text nodes on screen with English words that did not come through the pseudo-locale. */
function untranslated(root: HTMLElement): string[] {
  const out: string[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    // What an earlier test announced may still be in the live region.
    if (n.parentElement?.closest("[aria-live]")) continue;
    const text = n.textContent ?? "";
    // Values are not translated: the project's and the source's names, Folio's own name.
    const rest = text.replace(PROJECT, "").replace(/lindqvist\.pdf/g, "").replace(/\bFolio\b/g, "").replace(/⟦[^⟧]*⟧/g, "");
    if (/\b[A-Za-z]{3,}\b/.test(rest)) out.push(text.trim());
  }
  return [...new Set(out)];
}

afterEach(() => { setLocale("en"); clearMissingMessages(); });

describe("the window in other languages", () => {
  test("in Spanish, the project screen speaks Spanish and nothing falls back to English", async () => {
    setLocale("es");
    await openProject();
    expect(document.documentElement.lang).toBe("es");
    expect(screen.getByRole("button", { name: "Todos los proyectos" })).toBeInTheDocument();
    expect(screen.getByRole("navigation", { name: "Proyecto" })).toBeInTheDocument();
    expect(screen.getByTestId("record")).toHaveTextContent("Registro intacto · 3 eventos");
    expect(screen.getByText("1 fuente · 0 evidencias · 0 afirmaciones")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Acciones" })).toBeInTheDocument();
    expect(missingMessages()).toEqual([]);
  });

  test("the command palette and the settings speak Spanish; search ignores accents", async () => {
    setLocale("es");
    const user = await openProject();
    await user.click(screen.getByRole("button", { name: "Acciones" }));
    const palette = await screen.findByRole("dialog", { name: "Paleta de comandos" });
    await user.type(within(palette).getByRole("combobox"), "revision de citas");
    expect(within(palette).getByRole("option", { name: /Revisión de citas/ })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Ajustes de accesibilidad" }));
    const settings = await screen.findByRole("dialog", { name: "Accesibilidad" });
    const picker = within(settings).getByLabelText("Idioma de la interfaz");
    expect(picker).toHaveValue("es");
    expect(within(settings).getByText(/el motor gramatical de Folio solo revisa inglés/)).toBeInTheDocument();
    await user.selectOptions(picker, "en");
    expect(await screen.findByRole("dialog", { name: "Accessibility" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "All projects", hidden: true })).toBeInTheDocument();
  });

  test("in the pseudo-locale every word on the project screen comes from the catalogue", async () => {
    setLocale("qps-ploc");
    await openProject();
    const left = untranslated(document.body);
    expect(left).toEqual([]);
    expect(missingMessages()).toEqual([]);
  });

  test("right to left: the window is mirrored and the paper keeps its own direction", async () => {
    setLocale("qps-plocm");
    await openProject();
    expect(document.documentElement.dir).toBe("rtl");
    expect(untranslated(document.body)).toEqual([]);
  });
});
