// The offline indicator, read from the core: whether strict isolation is on, what (if anything)
import "./packages.css";
// is listening on this computer, and the count of outbound requests (0: Folio has no client).
import { useCallback, useEffect, useState } from "react";
import type { NetworkStatus } from "../contracts/NetworkStatus";
import type { PackagesApi } from "../data/packages.ts";
import { failureText } from "../data/transport.ts";
import { t, useT } from "../i18n/index.ts";

export function OfflineIndicator({ api, watch }: { api?: PackagesApi | null | undefined; watch?: unknown }) {
  const t = useT();
  const [status, setStatus] = useState<NetworkStatus | null>(null);
  const [open, setOpen] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const load = useCallback(async () => {
    if (!api) return;
    try { setStatus(await api.network()); setProblem(null); } catch (e) { setProblem(failureText(e)); }
  }, [api]);
  useEffect(() => { void load(); }, [load, watch]);

  if (!api) return <span className="fo-offline" title={t("shell.folioWorksWithoutTheInternet")}>{t("shell.offlineLocalOnly")}</span>;
  const label = status ? (status.strict_isolation ? t("shell.offlineStrictIsolation") : t("shell.offlineLocalOnly")) : t("shell.offlineLocalOnly");
  // "Offline · Strict isolation": when the title bar is narrow the second part wraps out of
  // sight (the pill keeps "Offline") rather than being cut off mid-word.
  const sep = label.indexOf(" · ");
  const parts = sep > 0 ? [label.slice(0, sep), label.slice(sep + 1)] : [label];
  return (
    <span className="fo-offline-wrap">
      <button className="fo-offline" aria-expanded={open} aria-controls="fo-net" onClick={() => { setOpen(!open); void load(); }}
        aria-label={label} title={status?.summary ?? t("shell.folioWorksWithoutTheInternet2")}>
        {parts.map((p, i) => <span key={i} className={i ? "fo-offline-more" : undefined}>{p}</span>)}</button>
      {open ? (
        <div id="fo-net" className="fo-net" role="dialog" aria-label={t("shell.network")}>
          {problem ? <p className="fo-warn" role="alert">{problem}</p> : null}
          {status ? (
            <>
              <p>{status.summary}</p>
              <p className="fo-muted">{t("shell.requestsToTheInternetThis", { outbound_requests: status.outbound_requests })}</p>
              <p className="fo-muted">{status.loopback_services.length ? t("shell.runningOnThisComputerOnly", { statusLoopbackServices: status.loopback_services.join(", ") }) : t("shell.nothingIsListeningForConnections")}</p>
              <p className="fo-muted" data-testid="net-capture">
                {status.capture_listening
                  ? t("shell.folioCaptureReceiverListeningOn", { address: status.capture_port != null ? `127.0.0.1:${status.capture_port}` : "127.0.0.1" })
                  : t("shell.folioCaptureReceiverOff")}
              </p>
              <label className="fo-check">
                <input type="checkbox" checked={status.strict_isolation} onChange={async (e) => {
                  try { await api.setStrict(status, e.target.checked); await load(); } catch (err) { setProblem(failureText(err)); void load(); }
                }} />
                <span>{t("shell.strictNetworkIsolation")}</span>
              </label>
            </>
          ) : null}
        </div>
      ) : null}
    </span>
  );
}
