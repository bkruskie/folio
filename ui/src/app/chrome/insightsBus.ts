// Open Project insights at one of its tabs (Review › Integrity: the provenance report, the AI
// usage statement). Kept until Insights takes it, since it may only now be opening.
let pending: string | null = null;
const listeners = new Set<(tab: string) => void>();
export function requestInsightsTab(tab: "timeline" | "ai"): void { pending = tab; for (const l of listeners) l(tab); }
export function takeInsightsTab(): string | null { const t = pending; pending = null; return t; }
export function onInsightsTab(cb: (tab: string) => void): () => void { listeners.add(cb); return () => { listeners.delete(cb); }; }
