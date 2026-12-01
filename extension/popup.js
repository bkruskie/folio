// The popup only asks the service worker to act; it holds no token and talks to no server.
const api = globalThis.browser ?? globalThis.chrome;
const $ = (id) => document.getElementById(id);
const send = (msg) => api.runtime.sendMessage(msg);

function say(text, bad = false) {
  $("message").textContent = text;
  $("message").className = bad ? "bad" : "";
}

async function refresh() {
  const r = await send({ op: "status" });
  const s = r.ok ? r.value : { paired: false };
  $("pairing").hidden = s.paired;
  $("actions").hidden = !s.paired;
  if (s.paired) {
    const f = s.folio || {};
    if (f.error) say(f.error, true);
    $("project").textContent = f.project ? `Captures go to “${f.project}”.` : "Open a project in Folio to capture into it.";
  }
}

$("pair-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  say("Pairing…");
  const label = navigator.userAgent.includes("Firefox") ? "Firefox" : navigator.userAgent.includes("Edg/") ? "Edge" : "Chrome";
  const r = await send({ op: "pair", code: $("code").value.trim(), label });
  if (r.ok) {
    say("Paired with Folio.");
    await refresh();
  } else say(r.error, true);
});

for (const b of document.querySelectorAll("button[data-mode]")) {
  b.addEventListener("click", async () => {
    const mode = b.dataset.mode;
    document.querySelectorAll("button").forEach((x) => (x.disabled = true));
    say(mode === "snip" ? "Draw a box on the page (Esc to cancel)…" : "Capturing the page as it looks…");
    if (mode === "snip") setTimeout(() => window.close(), 300);
    const r = await send({ op: "capture", mode });
    document.querySelectorAll("button").forEach((x) => (x.disabled = false));
    if (!r.ok) return say(r.error, true);
    if (!r.value) return say("Nothing was captured.");
    say(r.value.duplicate ? "Already in Folio: this exact snapshot was saved before." : "Saved to Folio as a source. Check its details there.");
  });
}

$("unpair").addEventListener("click", async () => {
  await send({ op: "unpair" });
  say("This browser is no longer paired.");
  await refresh();
});

refresh();
