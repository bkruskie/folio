// OCR quotations checked against the picture (use case R7). Words cut from text that OCR read
// off a picture or a scanned page are "found in the OCR text", not yet "word for word in the
// source": OCR misreads letters. The student sees the picture beside the words and says whether
// they match; only then does Folio treat the quotation as checked. Recorded either way.
import { useEffect, useState } from "react";
import type { EvidenceView } from "../contracts/EvidenceView";
import type { OcrCrop } from "../data/vision.ts";
import { Button, Dialog } from "../components/index.tsx";
import { Badge } from "../components/guide.tsx";
import { t, useT } from "../i18n/index.ts";
import "./glass.css";

export function OcrBadge({ e }: { e: EvidenceView }) {
  const t = useT();
  if (!e.ocr) return null;
  if (e.ocr === "matches") return <Badge kind="verified">{t("ocr.readByOcrCheckedBy")}</Badge>;
  if (e.ocr === "differs") return <Badge kind="notFound">{t("ocr.ocrMisreadIt")}</Badge>;
  return <Badge kind="ocr">{t("ocr.foundInOcrText")}</Badge>;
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
  const t = useT();
  const [url, setUrl] = useState<string | null>(null);
  const [cut, setCut] = useState<OcrCrop | null>(null);
  const [whole, setWhole] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    picture().then((u) => { if (live) setUrl(u); }, () => { if (live) setProblem(t("ocr.thePictureCouldNotBe")); });
    crop?.().then((c) => { if (live) setCut(c); }, () => { if (live) setCut({ data_url: null, reason: t("ocr.theLineCouldNotBe") }); });
    return () => { live = false; };
    // The picture is fetched once per piece of evidence.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [e.id]);
  const showCut = !!cut?.data_url && !whole;
  const answer = (m: boolean) => { void onAnswer(m).then(onClose, () => setProblem(t("ocr.folioCouldNotRecordYour"))); };
  return (
    <Dialog title={t("ocr.compareWithThePicture")} isOpen onClose={onClose}
      actions={<>
        <Button onPress={onClose}>{t("ocr.notNow")}</Button>
        <Button onPress={() => answer(false)}>{t("ocr.ocrMisreadSomething")}</Button>
        <Button variant="primary" onPress={() => answer(true)}>{t("ocr.theWordsMatchThePicture")}</Button>
      </>}>
      <div className="fo-ocrcmp">
        <figure className="fo-ocrcmp-pic">
          {showCut ? <img className="fo-ocrcmp-line" src={cut!.data_url!} alt={(e.locator?.page ? t("ocr.theLineOnPage", { page: e.locator.page }) : t("ocr.theLineTheWordsWere"))} />
            : url ? <img src={url} alt={(e.locator?.page ? t("ocr.thePictureOnPage", { page: e.locator.page }) : t("ocr.thePictureTheWordsWere"))} /> : <p className="fo-muted">{problem ?? t("ocr.loadingThePicture")}</p>}
          <figcaption className="fo-muted">
            {showCut ? t("ocr.exactlyWhereOcrFoundThese") : t("ocr.whatThePictureShows")}{e.locator?.page ? t("ocr.pageLine", { page: e.locator.page, eLocatorLine: e.locator.line_start + 1 }) : ""}
            {cut?.data_url ? <> · <button type="button" className="fo-quiet" onClick={() => setWhole((w) => !w)}>{whole ? t("ocr.showOnlyTheLine") : t("ocr.showTheWholePicture")}</button></> : null}
          </figcaption>
          {cut && !cut.data_url && cut.reason ? <p className="fo-muted">{cut.reason}</p> : null}
        </figure>
        <div className="fo-ocrcmp-words">
          <div className="fo-label">{t("ocr.whatOcrRead")}</div>
          <blockquote tabIndex={0}>“{e.text}”</blockquote>
          <p className="fo-muted">{t("ocr.checkEveryLetterNumberAnd")}</p>
        </div>
      </div>
      {problem && url ? <p role="alert">{problem}</p> : null}
    </Dialog>
  );
}
