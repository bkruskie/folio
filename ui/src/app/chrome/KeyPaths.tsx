// Help › KeyTips: every tab's and tool's keys, as the ribbon shows them at full width (ADR-0062).
import { Dialog, Button } from "../../components/index.tsx";
import { RS } from "./ribbonStrings.ts";

export function KeyPathsDialog({ open, onClose, paths }: { open: boolean; onClose: () => void; paths: { tab: string; tip: string; tools: { label: string; path: string }[] }[] }) {
  return (
    <Dialog title={RS.keytips.title} isOpen={open} onClose={onClose} actions={<Button onPress={onClose}>{RS.keytips.close}</Button>}>
      <p className="fo-muted">{RS.keytips.how}</p>
      <div className="fo-keypaths">
        {paths.map((t) => (
          <table key={t.tab} aria-label={t.tab}>
            <caption>{t.tab} <kbd>{`Alt, ${t.tip}`}</kbd></caption>
            <tbody>{t.tools.map((x, i) => <tr key={i}><th scope="row">{x.label}</th><td><kbd>{x.path}</kbd></td></tr>)}</tbody>
          </table>
        ))}
      </div>
    </Dialog>
  );
}
