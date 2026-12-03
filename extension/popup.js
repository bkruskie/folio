// The popup only asks the service worker to act; it holds no token and talks to no server.
// It always shows one state (body[data-state]), so the student knows where they stand:
//   checking · off (Folio not listening) · unpaired · ready (paired to project X) ·
//   noproject / review (paired, but Folio cannot take a capture now, and why) ·
//   capturing · captured (with a way back to Folio) · refused (why).
const api = globalThis.browser ?? globalThis.chrome;
const $ = (id) => document.getElementById(id);
const send = (msg) => api.runtime.sendMessage(msg);

const PILL = {
  checking: "Checking…",
  off: "Not connected",
  unpaired: "Not paired",
  ready: "Paired",
  noproject: "No project open",
  review: "Read-only",
  capturing: "Capturing…",
  captured: "Saved",
  refused: "Refused",
};

let project = null;
let lastSource = null;

function setState(state) {
  document.body.dataset.state = state;
  $("link").textContent = PILL[state] ?? state;
  for (const el of document.querySelectorAll("[data-for]")) {
    el.hidden = !el.dataset.for.split(" ").includes(state);
  }
  const paired = !["checking", "off", "unpaired"].includes(state);
  $("unpair").hidden = !paired;
  const canCapture = state === "ready" || state === "captured" || state === "refused";
  for (const b of document.querySelectorAll("button[data-mode]")) b.disabled = !canCapture;
}

function progress(text) {
  $("progress").textContent = text || "";
}

function alertBox(text) {
  $("alert").textContent = text || "";
  $("alert").hidden = !text;
}

function result(text, sourceId) {
  $("result-text").textContent = text || "";
  $("result").hidden = !text;
  lastSource = sourceId || null;
  $("show").hidden = !lastSource;
}

async function refresh() {
  setState("checking");
  const [tab] = await api.tabs.query({ active: true, currentWindow: true }).catch(() => []);
  $("page-title").textContent = tab?.title || tab?.url || "—";
  $("page-title").title = tab?.url || "";
  const r = await send({ op: "status" });
  const s = r?.ok ? r.value : { reachable: false };
  if (!s.reachable) {
    alertBox("");
    return setState("off");
  }
  if (!s.paired) {
    setState("unpaired");
    $("code").focus();
    return;
  }
  const f = s.folio || {};
  project = f.project || null;
  $("project-name").textContent = project || "No project is open";
  if (!project) {
    setState("noproject");
    alertBox("Open a project in Folio first: captures go into the project that is open.");
  } else if (f.review) {
    setState("review");
    alertBox(`“${project}” is open for review, so nothing can be added to it. Open it normally in Folio to capture into it.`);
  } else {
    alertBox("");
    setState("ready");
    document.querySelector('button[data-mode="page"]').focus();
  }
}

$("retry").addEventListener("click", refresh);

$("code").addEventListener("input", () => {
  const v = $("code").value.replace(/\D/g, "").slice(0, 6);
  if (v !== $("code").value) $("code").value = v;
  $("code").removeAttribute("aria-invalid");
});

$("pair-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const code = $("code").value.trim();
  if (!/^\d{6}$/.test(code)) {
    $("code").setAttribute("aria-invalid", "true");
    alertBox("The pairing code is six digits, shown in Folio.");
    $("code").focus();
    return;
  }
  alertBox("");
  progress("Pairing…");
  $("pair-btn").disabled = true;
  const label = navigator.userAgent.includes("Firefox") ? "Firefox" : navigator.userAgent.includes("Edg/") ? "Edge" : "Chrome";
  const r = await send({ op: "pair", code, label });
  $("pair-btn").disabled = false;
  progress("");
  if (r.ok) {
    $("code").value = "";
    await refresh();
    progress("Paired with Folio.");
  } else {
    $("code").setAttribute("aria-invalid", "true");
    alertBox(r.error);
    $("code").select();
  }
});

const DONE = {
  page: "The page",
  selection: "The page",
  snip: "The region",
};

for (const b of document.querySelectorAll("button[data-mode]")) {
  const help = $(`${b.dataset.mode}-help`);
  b.addEventListener("focus", () => {
    for (const h of document.querySelectorAll("#actions .hint")) h.hidden = h !== help;
  });
  b.addEventListener("click", async () => {
    const mode = b.dataset.mode;
    alertBox("");
    result("");
    setState("capturing");
    progress(mode === "snip" ? "Draw a box on the page (Esc cancels)…" : "Capturing the page as it looks…");
    if (mode === "snip") setTimeout(() => window.close(), 300);
    const r = await send({ op: "capture", mode });
    progress("");
    if (!r.ok) {
      setState("refused");
      alertBox(r.error);
      return;
    }
    if (!r.value) {
      setState("ready");
      progress("Nothing was captured.");
      return;
    }
    const v = r.value;
    setState("captured");
    const where = v.project ? `“${v.project}”` : "Folio";
    const pages = v.pages ? ` (${v.pages} ${v.pages === 1 ? "page" : "pages"})` : "";
    let text = v.duplicate
      ? `Already in ${where}: this exact snapshot was saved before.`
      : `${DONE[mode]} is saved in ${where} as a source${pages}. Its details were detected from the page: check them in Folio.`;
    if (mode === "selection") {
      text += v.evidence_id
        ? ` Your selection is proposed as a quote${v.evidence_page ? ` on page ${v.evidence_page}` : ""}; accept it in Folio.`
        : " Your selection could not be found in the snapshot's text, so no quote was proposed.";
    }
    result(text, v.source_id);
    $("show").focus();
  });
}

$("show").addEventListener("click", async () => {
  if (!lastSource) return;
  const r = await send({ op: "show", source_id: lastSource });
  if (!r.ok) alertBox(r.error);
  else progress("Shown in Folio.");
});

$("unpair").addEventListener("click", async () => {
  await send({ op: "unpair" });
  result("");
  await refresh();
  progress("This browser is no longer paired.");
});

// Progress from the service worker while it photographs the page.
api.runtime.onMessage.addListener((msg) => {
  if (msg && msg.op === "progress" && document.body.dataset.state === "capturing") progress(msg.text);
});

refresh();
