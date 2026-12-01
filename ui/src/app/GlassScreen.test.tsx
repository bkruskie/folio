// Glass Screen against a fake core: a region dragged on the picture is saved as figure evidence,
// the three layers are shown apart (a model's reading only as a suggestion), "Ask Glass Screen"
// is disabled with the reason when no vision model is set, and a number is confirmed through the
// core (which refuses numbers that are not visible).
import { expect, test } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { GlassScreen } from "./GlassScreen.tsx";
import { areaFrom, visionFrom } from "../data/vision.ts";
import type { CommandEnvelope } from "../contracts/CommandEnvelope";
import type { CoreTransport } from "../data/transport.ts";
import type { FigureView } from "../contracts/FigureView";

const PIXEL = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

function fake(opts: { visionReady?: boolean; reading?: boolean } = {}) {
  const sent: CommandEnvelope[] = [];
  const figures: FigureView[] = [];
  const t: CoreTransport = {
    execute: async (cmd) => {
      sent.push(cmd);
      if (cmd.command_type === "figure.capture") {
        const p = cmd.payload as { asset_id: string; area: FigureView["area"]; description: string | null };
        const f: FigureView = {
          evidence_id: "evd_1", asset_id: p.asset_id, area: p.area,
          visible_text: "Figure 2. Incidents fell 37% between 2019 and 2021.", visible_note: null,
          model_reading: opts.reading ? { text: "A bar chart; about 42%.", model: "qwen2.5-vl-3b", session_id: "ais_0000000000000000abcdef12", at: 1 } : null,
          your_description: p.description, confirmed_number: null, revision: 2, created_at: 1,
        };
        figures.push(f);
        return f;
      }
      if (cmd.command_type === "figure.confirm_number") {
        const n = (cmd.payload as { number: string }).number;
        if (!figures[0]!.visible_text!.includes(n)) {
          throw { code: "VALIDATION_PAYLOAD", summary: "A model's reading cannot become a statistic: that number is not in the text Folio read from the figure.", correlation_id: "t" };
        }
        figures[0] = { ...figures[0]!, confirmed_number: n, revision: figures[0]!.revision + 1 };
        return figures[0];
      }
      return figures[0];
    },
    query: (async (name: string) => {
      switch (name) {
        case "asset.visual": return { asset_id: "ast_1", text_origin: "ocr", image: { format: "png", width: 1200, height: 800 }, figures: [], pages: null };
        case "vision.status": return {
          ocr: { available: true, reason: null },
          vision: opts.visionReady
            ? { ready: true, model: "qwen2.5-vl-3b", reason: null }
            : { ready: false, model: null, reason: "No vision model is set. Add a vision model and its projector (mmproj) file in Models to use Glass Screen." },
          projectors: [],
        };
        case "figures.list": return [...figures];
        case "asset.image": return { data_url: PIXEL };
        default: throw new Error(name);
      }
    }) as CoreTransport["query"],
  };
  return { t, sent, figures };
}

function frame() {
  const f = screen.getByTestId("glass-frame");
  f.getBoundingClientRect = () => ({ left: 0, top: 0, width: 200, height: 100, right: 200, bottom: 100, x: 0, y: 0, toJSON: () => ({}) });
  return f;
}

test("a region is chosen by dragging and is saved as figure evidence with its place", async () => {
  const { t, sent } = fake();
  render(<GlassScreen api={visionFrom(t)} projectId="prj_1" asset={{ id: "ast_1", name: "chart.png", media_type: "image/png" }} />);
  expect(await screen.findByText(/Text read by OCR: less certain/)).toBeInTheDocument();
  await screen.findByAltText("chart.png");
  const f = frame();
  fireEvent.pointerDown(f, { button: 0, clientX: 20, clientY: 10, pointerId: 1 });
  fireEvent.pointerMove(f, { clientX: 120, clientY: 60, pointerId: 1 });
  fireEvent.pointerUp(f, { clientX: 120, clientY: 60, pointerId: 1 });
  await userEvent.type(screen.getByLabelText(/your description \(optional\)/i), "Incidents by year");
  await userEvent.click(screen.getByRole("button", { name: "Save figure as evidence" }));
  await waitFor(() => expect(sent.some((c) => c.command_type === "figure.capture")).toBe(true));
  const cap = sent.find((c) => c.command_type === "figure.capture")!;
  expect(cap.project_id).toBe("prj_1");
  const p = cap.payload as { area: { page: number | null; x: number; y: number; w: number; h: number }; description: string };
  expect(p.area.page).toBeNull();
  expect(p.area.x).toBeCloseTo(0.1);
  expect(p.area.y).toBeCloseTo(0.1);
  expect(p.area.w).toBeCloseTo(0.5);
  expect(p.area.h).toBeCloseTo(0.5);
  expect(p.description).toBe("Incidents by year");
});

test("the three layers stay apart; a model reading is only a suggestion; Ask is disabled with the reason", async () => {
  const { t } = fake({ reading: true });
  render(<GlassScreen api={visionFrom(t)} projectId="prj_1" asset={{ id: "ast_1", name: "chart.png", media_type: "image/png" }} />);
  await screen.findByAltText("chart.png");
  await userEvent.click(screen.getByRole("button", { name: /select the whole picture/i }));
  await userEvent.click(screen.getByRole("button", { name: "Save figure as evidence" }));
  const fig = await screen.findByRole("article", { name: "Figure" });
  const visible = within(fig).getByText("Visible").closest("[data-layer]") as HTMLElement;
  const model = within(fig).getByText("Model reads").closest("[data-layer]") as HTMLElement;
  expect(within(visible).getByText(/Incidents fell 37%/)).toBeInTheDocument();
  expect(within(visible).queryByText(/42%/)).toBeNull();
  expect(within(model).getByText(/about 42%/)).toBeInTheDocument();
  expect(within(model).getByText("Suggested, not a fact")).toBeInTheDocument();
  expect(within(model).getByText(/By qwen2\.5-vl-3b · assistant session/)).toBeInTheDocument();
  const ask = within(fig).getByRole("button", { name: "Ask Glass Screen" });
  expect(ask).toBeDisabled();
  expect(within(fig).getByText(/No vision model is set/)).toBeInTheDocument();
  const results = await axe.run(fig);
  expect(results.violations.filter((v) => v.impact === "critical" || v.impact === "serious")).toEqual([]);
});

test("a number is confirmed only if Folio read it; the refusal is shown in words", async () => {
  const { t } = fake({ reading: true, visionReady: true });
  render(<GlassScreen api={visionFrom(t)} projectId="prj_1" asset={{ id: "ast_1", name: "chart.png", media_type: "image/png" }} />);
  await screen.findByAltText("chart.png");
  await userEvent.click(screen.getByRole("button", { name: /select the whole picture/i }));
  await userEvent.click(screen.getByRole("button", { name: "Save figure as evidence" }));
  const fig = await screen.findByRole("article", { name: "Figure" });
  expect(within(fig).getByRole("button", { name: "Ask Glass Screen" })).toBeEnabled();
  const input = within(fig).getByLabelText(/type it as Folio read it/i);
  await userEvent.type(input, "42%");
  await userEvent.click(within(fig).getByRole("button", { name: "Confirm number" }));
  expect(await within(fig).findByRole("alert")).toHaveTextContent("A model's reading cannot become a statistic");
  await userEvent.clear(input);
  await userEvent.type(input, "37%");
  await userEvent.click(within(fig).getByRole("button", { name: "Confirm number" }));
  expect(await screen.findByText("37%")).toBeInTheDocument();
});

test("a click is not a region; a drag becomes fractions of the picture", () => {
  expect(areaFrom({ x: 0.5, y: 0.5 }, { x: 0.502, y: 0.5 }, null)).toBeNull();
  expect(areaFrom({ x: 0.9, y: 0.8 }, { x: 0.1, y: 1.4 }, 3)).toEqual({ page: 3, x: 0.1, y: 0.8, w: 0.8, h: 0.19999999999999996 });
});
