// A data: URL as a Blob, decoded here. `fetch(data:)` counts as a connection, and the extension's
// CSP allows connections only to Folio's receiver, so fetching a screenshot's data URL failed
// every capture before 0.2.0 (found by the end-to-end test, ui/e2e/capture/extension.mjs).

/** @param {string} url @returns {Blob} */
export function dataUrlBlob(url) {
  const m = /^data:([^;,]+)?(;base64)?,(.*)$/s.exec(url || "");
  if (!m || !m[2]) throw new Error("The browser did not return a screenshot.");
  const bin = atob(m[3]);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return new Blob([bytes], { type: m[1] || "application/octet-stream" });
}
