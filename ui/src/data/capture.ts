// Folio Capture client: the student's switch, the pairing code, and revoking paired browsers.
// The receiver itself lives in the desktop shell (loopback only); the window never talks to it.
import { makeCommand } from "./contractCheck.ts";
import type { CoreTransport, Subscription } from "./transport.ts";

export interface CaptureStatus { enabled: boolean; paired: number; listening: boolean; port: number; port_taken?: boolean }
export interface PairingCode { code: string; expires_in_ms: number }
/** The extension's "Show in Folio": which captured source to open. */
export interface CaptureShow { source_id: string; asset_id: string }

export interface CaptureApi {
  status(): Promise<CaptureStatus>;
  setEnabled(on: boolean): Promise<unknown>;
  pairingCode(): Promise<PairingCode>;
  revokeAll(): Promise<unknown>;
  /** Called when the student chose "Show in Folio" in the extension. */
  onShow?(cb: (s: CaptureShow) => void): Subscription;
}

/** Null when this transport cannot run Folio Capture (a browser preview). */
export function captureFrom(t: CoreTransport): CaptureApi | null {
  if (!t.captureSetEnabled || !t.capturePairingCode) return null;
  const setEnabled = t.captureSetEnabled.bind(t);
  const pairingCode = t.capturePairingCode.bind(t);
  return {
    status: () => t.query("capture.status"),
    setEnabled: (on) => setEnabled(on),
    pairingCode: () => pairingCode(),
    revokeAll: () => t.execute(makeCommand("capture.revoke_all", null, {})),
    ...(t.onCaptureShow ? { onShow: t.onCaptureShow.bind(t) } : {}),
  };
}
