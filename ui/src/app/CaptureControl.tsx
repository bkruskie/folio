// Folio Capture in the window: off unless the student turns it on; a one-time pairing code to
// type into the browser extension; how many browsers are paired; revoke them all. Folio says
// plainly that the receiver only listens on this computer.
import { useCallback, useEffect, useState, type ReactNode } from "react";
import type { CaptureApi, CaptureStatus, PairingCode } from "../data/capture.ts";
import { failureText } from "../data/transport.ts";
import { t, useT } from "../i18n/index.ts";
import "./capture.css";

/** `info`: an ⓘ shown beside the heading (the start page passes one). */
export function CaptureControl({ api, info }: { api: CaptureApi; info?: ReactNode }) {
  const t = useT();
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
    <section className="fo-capture" aria-label={t("shell.folioCapture")}>
      <div className="fo-label fo-capture-head">{t("shell.folioCapture")}{info}</div>
      <label className="fo-capture-switch">
        <input type="checkbox" role="switch" checked={status.enabled} disabled={busy}
          onChange={(e) => { const on = e.target.checked; if (!on) setCode(null); void act(() => api.setEnabled(on)); }} />
        <span>{t("shell.receivePagesFromMyBrowser")}</span>
      </label>
      <p className="fo-muted">
        {status.enabled
          ? status.listening
            ? t("shell.listeningOnThisComputerOnly", { port: status.port })
            : status.port_taken
              ? t("shell.onButAnotherProgramOn", { port: status.port })
              : t("shell.onButTheReceiverCould")
          : t("shell.offTheBrowserExtensionCannot")}
      </p>
      {status.enabled ? (
        <>
          {status.port_taken ? null : code ? (
            <p className="fo-capture-code" aria-live="polite">
              {t("shell.pairingEnter")}{" "}<strong>{code.code}</strong>{" "}{t("shell.pairingInExtension", { left })}
            </p>
          ) : (
            <button className="fo-secondary" disabled={busy}
              onClick={() => void act(async () => { const c = await api.pairingCode(); setCode({ ...c, until: Date.now() + c.expires_in_ms }); })}>
              {t("shell.showPairingCode")}
            </button>
          )}
          <p className="fo-muted">{t("shell.browsersPaired", { paired: status.paired })}</p>
          {status.paired > 0 ? (
            <button className="fo-secondary" disabled={busy} onClick={() => void act(() => api.revokeAll())}>{t("shell.revokeAllPairedBrowsers")}</button>
          ) : null}
        </>
      ) : null}
      {problem ? <p className="fo-capture-problem" role="alert">{problem}</p> : null}
    </section>
  );
}

/** Beside "Offline · Local only": says when the capture receiver is listening, and where. */
export function CaptureBadge({ api }: { api: CaptureApi }) {
  const t = useT();
  const [listening, setListening] = useState(false);
  useEffect(() => {
    let live = true;
    const look = () => api.status().then((s) => { if (live) setListening(s.listening); }, () => {});
    void look();
    const timer = setInterval(look, 5000);
    return () => { live = false; clearInterval(timer); };
  }, [api]);
  return listening ? (
    <span className="fo-offline fo-capture-badge" title={t("shell.folioCaptureIsOnIt")}>
      {t("shell.captureOnThisComputerOnly")}
    </span>
  ) : null;
}
