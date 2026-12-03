// Folio Capture in the window: off unless the student turns it on; a one-time pairing code to
// type into the browser extension; how many browsers are paired; revoke them all. Folio says
// plainly that the receiver only listens on this computer.
import { useCallback, useEffect, useState } from "react";
import type { CaptureApi, CaptureStatus, PairingCode } from "../data/capture.ts";
import { failureText } from "../data/transport.ts";
import "./capture.css";

export function CaptureControl({ api }: { api: CaptureApi }) {
  const [status, setStatus] = useState<CaptureStatus | null>(null);
  const [code, setCode] = useState<(PairingCode & { until: number }) | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const refresh = useCallback(async () => {
    try { setStatus(await api.status()); } catch (e) { setProblem(failureText(e)); }
  }, [api]);
  useEffect(() => { void refresh(); }, [refresh]);

  // While a code is showing, watch for the extension pairing and for the code running out.
  useEffect(() => {
    if (!code) return;
    const timer = setInterval(() => {
      setNow(Date.now());
      void refresh();
    }, 2000);
    return () => clearInterval(timer);
  }, [code, refresh]);
  useEffect(() => { if (code && now >= code.until) setCode(null); }, [code, now]);

  const act = async (f: () => Promise<unknown>) => {
    setBusy(true);
    setProblem(null);
    try { await f(); } catch (e) { setProblem(failureText(e)); }
    setBusy(false);
    await refresh();
  };

  if (!status) return null;
  const left = code ? Math.max(0, Math.ceil((code.until - now) / 60000)) : 0;
  return (
    <section className="fo-capture" aria-label="Folio Capture">
      <div className="fo-label">Folio Capture</div>
      <label className="fo-capture-switch">
        <input type="checkbox" role="switch" checked={status.enabled} disabled={busy}
          onChange={(e) => { const on = e.target.checked; if (!on) setCode(null); void act(() => api.setEnabled(on)); }} />
        <span>Receive pages from my browser</span>
      </label>
      <p className="fo-muted">
        {status.enabled
          ? status.listening
            ? `Listening on this computer only (127.0.0.1:${status.port}). Pages go into the open project.`
            : status.port_taken
              ? `On, but another program on this computer is already using Folio Capture's port (${status.port}). Folio shows no pairing code while it does: the extension would be talking to that program. Close it (or restart the computer), then turn this off and on again.`
              : "On, but the receiver could not start. Another program may be using its port."
          : "Off. The browser extension cannot send anything to Folio."}
      </p>
      {status.enabled ? (
        <>
          {status.port_taken ? null : code ? (
            <p className="fo-capture-code" aria-live="polite">
              Enter <strong>{code.code}</strong> in the extension · {left === 1 ? "1 minute" : `${left} minutes`} left
            </p>
          ) : (
            <button className="fo-link" disabled={busy}
              onClick={() => void act(async () => { const c = await api.pairingCode(); setCode({ ...c, until: Date.now() + c.expires_in_ms }); })}>
              Show pairing code
            </button>
          )}
          <p className="fo-muted">{status.paired === 0 ? "No browser paired." : status.paired === 1 ? "1 browser paired." : `${status.paired} browsers paired.`}</p>
          {status.paired > 0 ? (
            <button className="fo-link" disabled={busy} onClick={() => void act(() => api.revokeAll())}>Revoke all paired browsers</button>
          ) : null}
        </>
      ) : null}
      {problem ? <p className="fo-capture-problem" role="alert">{problem}</p> : null}
    </section>
  );
}

/** Beside "Offline · Local only": says when the capture receiver is listening, and where. */
export function CaptureBadge({ api }: { api: CaptureApi }) {
  const [listening, setListening] = useState(false);
  useEffect(() => {
    let live = true;
    const look = () => api.status().then((s) => { if (live) setListening(s.listening); }, () => {});
    void look();
    const timer = setInterval(look, 5000);
    return () => { live = false; clearInterval(timer); };
  }, [api]);
  return listening ? (
    <span className="fo-offline fo-capture-badge" title="Folio Capture is on. It accepts pages only from the paired extension on this computer (127.0.0.1); nothing is reachable from the network.">
      Capture on · this computer only
    </span>
  ) : null;
}
