// Stand-in for the Tauri IPC when the journeys run against the journey bridge (a plain browser,
// no WebView2). Injected before the app loads. Calls go to the bridge's /invoke; events the app
// would emit arrive from /events and are delivered to the listeners @tauri-apps/api registered.
// Never part of the app build.
(() => {
  let next = 1;
  const listeners = new Map(); // id -> { event, handler }
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
    transformCallback(cb, once = false) {
      const id = next++;
      window[`_${id}`] = (...a) => { if (once) delete window[`_${id}`]; return cb && cb(...a); };
      return id;
    },
    unregisterCallback(id) { delete window[`_${id}`]; },
    convertFileSrc(p) { return p; },
    async invoke(cmd, args = {}) {
      if (cmd === "plugin:event|listen") {
        const id = next++;
        listeners.set(id, { event: args.event, handler: args.handler });
        return id;
      }
      if (cmd === "plugin:event|unlisten") { listeners.delete(args.eventId); return null; }
      const r = await fetch("/invoke", { method: "POST", body: JSON.stringify({ cmd, args }) });
      const j = await r.json();
      if ("err" in j) throw j.err;
      return j.ok;
    },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener(_event, id) { listeners.delete(id); } };
  let after = 0;
  (async function poll() {
    for (;;) {
      try {
        const list = await (await fetch(`/events?after=${after}`)).json();
        for (const e of list) {
          after = e.seq + 1;
          for (const [id, l] of listeners) {
            if (l.event === e.event) window[`_${l.handler}`]?.({ event: e.event, id, payload: e.payload });
          }
        }
      } catch {
        await new Promise((r) => setTimeout(r, 250)); // the bridge restarted or is gone
      }
    }
  })();
})();
