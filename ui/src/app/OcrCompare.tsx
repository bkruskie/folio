// OCR quotations checked against the picture (use case R7). Words cut from text that OCR read
// off a picture or a scanned page are "found in the OCR text", not yet "word for word in the
// source": OCR misreads letters. The student sees the picture beside the words and says whether
// they match; only then does Folio treat the quotation as checked. Recorded either way.
import { useEffect, useState } from "react";
import type { EvidenceView } from "../contracts/EvidenceView";
import type { OcrCrop } from "../data/vision.ts";
import { Button, Dialog } from "../components/index.tsx";
import { Badge } from "../components/guide.tsx";
import "./glass.css";

export function OcrBadge({ e }: { e: EvidenceView }) {
  if (!e.ocr) return null;
  if (e.ocr === "matches") return <Badge kind="verified">Read by OCR, checked by you</Badge>;
  if (e.ocr === "differs") return <Badge kind="notFound">OCR misread it</Badge>;
  return <Badge kind="ocr">Found in OCR text</Badge>;
}

export function OcrCompare({ e, picture, crop, onAnswer, onClose }: {
  e: EvidenceView;
  /** The picture or the scanned page the words were read from, as a data URL. */
  picture: () => Promise<string>;
  /** The exact line(s) the words were read from, cut out by OCR's word positions (ADR-0055). */
  crop?: () => Promise<OcrCrop>;
  onAnswer: (matches: boolean) => Promise<void>;
  onClose: () => void;
}) {
  const [url, setUrl] = useState<string | null>(null);
  const [cut, setCut] = useState<OcrCrop | null>(null);
  const [whole, setWhole] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    picture().then((u) => { if (live) setUrl(u); }, () => { if (live) setProblem("The picture could not be shown."); });
    crop?.().then((c) => { if (live) setCut(c); }, () => { if (live) setCut({ data_url: null, reason: "The line could not be cut out." }); });
    return () => { live = false; };
    // The picture is fetched once per piece of evidence.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [e.id]);
  const showCut = !!cut?.data_url && !whole;
  const answer = (m: boolean) => { void onAnswer(m).then(onClose, () => setProblem("Folio could not record your answer.")); };
  return (
    <Dialog title="Compare with the picture" isOpen onClose={onClose}
      actions={<>
        <Button onPress={onClose}>Not now</Button>
        <Button onPress={() => answer(false)}>OCR misread something</Button>
        <Button variant="primary" onPress={() => answer(true)}>The words match the picture</Button>
      </>}>
      <div className="fo-ocrcmp">
        <figure className="fo-ocrcmp-pic">
          {showCut ? <img className="fo-ocrcmp-line" src={cut!.data_url!} alt={`The line${e.locator?.page ? ` on page ${e.locator.page}` : ""} the words were read from, cut out of the picture`} />
            : url ? <img src={url} alt={`The picture the words were read from${e.locator?.page ? `, page ${e.locator.page}` : ""}`} /> : <p className="fo-muted">{problem ?? "Loading the picture…"}</p>}
          <figcaption className="fo-muted">
            {showCut ? "Exactly where OCR found these words" : "What the picture shows"}{e.locator?.page ? ` (page ${e.locator.page}, line ${e.locator.line_start + 1})` : ""}
            {cut?.data_url ? <> · <button type="button" className="fo-link" onClick={() => setWhole((w) => !w)}>{whole ? "Show only the line" : "Show the whole picture"}</button></> : null}
          </figcaption>
          {cut && !cut.data_url && cut.reason ? <p className="fo-muted">{cut.reason}</p> : null}
        </figure>
        <div className="fo-ocrcmp-words">
          <div className="fo-label">What OCR read</div>
          <blockquote tabIndex={0}>“{e.text}”</blockquote>
          <p className="fo-muted">Check every letter, number and punctuation mark. If anything differs, the quotation is not word for word: correct it from the picture.</p>
        </div>
      </div>
      {problem && url ? <p role="alert">{problem}</p> : null}
    </Dialog>
  );
}
