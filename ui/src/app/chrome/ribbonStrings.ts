// Every user-facing word of the window's chrome (ribbon, title row, File page, panels on demand,
// outline, KeyTips), in one table so it can move into the message catalogue as it is (ADR-0062).
// Command names that already existed stay where they were defined (App.tsx and the wiring files).

export const RS = {
  // Ribbon tabs: label and KeyTip letter (as in Word where Word has the tab).
  tabs: {
    file: { label: "File", tip: "F" },
    home: { label: "Home", tip: "H" },
    insert: { label: "Insert", tip: "N" },
    layout: { label: "Layout", tip: "P" },
    references: { label: "References", tip: "S" },
    research: { label: "Research", tip: "E" },
    review: { label: "Review", tip: "R" },
    view: { label: "View", tip: "W" },
    table: { label: "Table", tip: "J" },
    help: { label: "Help", tip: "Q" },
  },
  tabsLabel: "Ribbon",
  toolbarLabel: (tab: string) => `${tab} tools`,
  contextual: "Table tools: shown while the cursor is in a table",
  assistant: "Assistant",
  assistantTip: "Y",
  assistantWhy: "Assistant (optional): it only proposes; you decide",
  collapse: "Collapse the ribbon",
  expand: "Show the whole ribbon",
  collapseKey: "Ctrl+F1",
  pin: "Keep the ribbon open",
  searchActions: "Search actions",
  more: (group: string) => `${group}: more tools`,

  // Groups.
  groups: {
    clipboard: "Clipboard", font: "Font", paragraph: "Paragraph", styles: "Styles", editing: "Editing",
    pages: "Pages", tables: "Tables", illustrations: "Illustrations", maths: "Equations and code", links: "Links",
    comments: "Comments", text: "Text", setup: "Page setup", breaks: "Breaks", headers: "Header and footer",
    arrange: "Paragraph", citations: "Citations", footnotes: "Footnotes", bibliography: "Bibliography", contents: "Contents",
    sources: "Sources", evidence: "Evidence and claims", maps: "Maps and insights", learning: "Learning", lookup: "Look up",
    capture: "Capture", proofing: "Proofing", tracking: "Tracking", integrity: "Integrity", group: "Group",
    views: "Views", show: "Show", zoom: "Zoom", appearance: "Appearance", help: "Help",
    rowsCols: "Rows and columns", tableProps: "Table", immersive: "Immersive", window: "Window", symbols: "Symbols", styleRules: "Style", citationsBib: "Citations & bibliography", check: "Check", captions: "Captions",
  },

  // Paper commands (palette and ribbon).
  paper: {
    group: "Paper",
    notOpen: "Open the paper first (the Paper tab in the middle).",
    readOnly: "Review mode: the paper is read-only.",
    cite: "Cite a claim or evidence", citeShort: "Cite",
    footnote: "Add a footnote", footnoteShort: "Footnote",
    figure: "Place a figure", figureShort: "Figure",
    comment: "Comment on the selected words", commentShort: "Comment",
    equation: "Insert an equation", equationShort: "Equation",
    eqref: "Refer to a numbered equation", eqrefShort: "Eq. ref",
    code: "Insert a code block", codeShort: "Code",
    table: "Insert a table (3 by 3)",
    link: "Insert link", linkShort: "Link",
    bookmark: "Bookmark…", xref: "Cross-reference…", xrefShort: "Cross-ref",
    symbol: "Symbol…", hr: "Horizontal line",
    pageBreak: "Page break", sectionNext: "Section break (next page)", sectionCont: "Section break (continuous)",
    sectionOdd: "Section break (odd page)", sectionEven: "Section break (even page)", sectionShort: "Section break",
    toc: "Table of contents", lof: "List of figures", lot: "List of tables",
    titlePage: "Title page and style…", titlePageShort: "Title page",
    pageSetup: "Page setup…", pageSetupShort: "Page setup",
    headers: "Headers, footers and page numbers…", headersShort: "Header & footer",
    font: "Font settings…",
    paragraph: "Paragraph settings", paragraphShort: "Paragraph…",
    styles: "Styles", stylesShort: "Styles…",
    tableProps: "Table properties", tablePropsShort: "Properties…",
    addRow: "Add row", addCol: "Add column", delTable: "Delete table",
    wordCount: "Word count…", paperKeys: "Paper keyboard shortcuts",
    find: "Find", findLong: "Find in paper", selectAll: "Select all",
    undo: "Undo", redo: "Redo", save: "Save now",
    painterCopy: "Copy formatting (format painter)", painterPaste: "Paste formatting on the selection", painterShort: "Format painter",
    clear: "Clear formatting",
    writing: "Writing check: spelling, grammar, style and evidence", writingShort: "Writing check",
    synonyms: "Synonyms for the selected word", synonymsShort: "Synonyms",
    comments: "Comments", history: "Passage history", historyShort: "History", versions: "Versions",
    compare: "Compare versions", compareShort: "Compare",
    print: "Print layout", web: "Web layout", ruler: "Ruler",
    zoomIn: "Zoom in", zoomOut: "Zoom out", zoom100: "Actual size (100%)", zoom100Short: "100%", zoomPage: "One page (the whole page in the window)", zoomWidth: "Page width",
    margins: "Margins", orientation: "Orientation", size: "Paper size", columns: "Columns",
    portrait: "Portrait", landscape: "Landscape", styleDefault: "As the style sets",
    citationStyle: "Citation style",
    insertFootnote: "Insert Footnote", nextFootnote: "Next footnote", nextFootnoteLong: "Go to the next footnote", noFootnote: "No footnote after the cursor.",
    insertCitation: "Insert Citation", manageSources: "Manage sources", bibliography: "Bibliography", tableOfFigures: "Table of Figures", listOfTables: "List of tables",
    tocLong: "Table of contents, figures or tables", tocUpdates: "Lists update themselves as you write", addText: "Add text", addTextLong: "Add text to the table of contents (heading level)",
    notInContents: "Do not show in contents",
    blankPage: "Blank page", header: "Header", footer: "Footer", pageNumber: "Page number", dateShort: "Date", leanShort: "Lean proof",
    displayEquation: "Display equation (numbered)…", inlineEquation: "Equation in the line…", symbolLong: "Insert a symbol", moreSymbols: "More symbols…",
    date: "Insert today's date", lean: "Insert a Lean proof block", footerLong: "Footer…", pageNumberLong: "Page numbers…", blankPageLong: "Insert a blank page",
    breaks: "Breaks", lineNumbers: "Line numbers", indent: "Indent", spacing: "Spacing", left: "Left", right: "Right", before: "Before", after: "After",
    styleRules: "Style rules: the citation style's page layout", styleMeets: "The page is as the style sets it",
    styleDiffers: "The page differs from the style's layout", applyStyle: "Apply the style's page layout",
    bullets: { toggle: "Bulleted list", styles: "Bullet styles", restart: "", continue: "" },
    numbering: { toggle: "Numbered list", styles: "Numbering styles", restart: "Restart at the list's first number", continue: "Continue from the list before" },
  },

  // Title row.
  title: {
    region: "Title and status",
    project: "Project",
    renameProject: "Rename the project",
    projectName: "Project name",
    paperName: "Paper",
    renamePaper: "Rename the paper",
    papers: "Papers in this project",
    export: "Export…", exportLong: "Export the paper (Word, PDF, web) with its reference check",
    pass: "Pass to member…", passLong: "Pass this project to a group member",
    recordOk: (n: number) => `Record intact · ${n} events`,
    recordBroken: (at: number) => `Record altered at event ${at}`,
    reviewing: "Review mode (read-only)",
  },

  // File page (backstage).
  file: {
    label: "File",
    back: "Back to the paper",
    sections: { info: "Info", new: "New", open: "Open", export: "Export", print: "Print", share: "Files and backups", settings: "Options", help: "Help" },
    infoTitle: "About this project",
    details: "Project details…", detailsWhy: "Assignment, instructions, citation style",
    record: "The record",
    archivePaper: "Archive this paper…", archiveWhy: "Out of the list; nothing is deleted",
    archived: "Archived papers", bringBack: (n: string) => `Bring back “${n}”`,
    newPaper: "New paper", newPaperWhy: "A new paper in this project, with its own history",
    newProject: "New project…", newProjectWhy: "Another paper with its own sources, evidence and record",
    openTitle: "Projects on this computer",
    allProjects: "Close this project and show all projects",
    exportTitle: "Export",
    exportText: "Folio exports the paper as Word, PDF or a web page from the citation check, so the references are checked as they are written.",
    exportGo: "Check citations and export…",
    printTitle: "Print",
    printText: "Export the paper as PDF and print that file: it is laid out exactly as the page you see, with the paper's own fonts.",
    printGo: "Export as PDF…",
    shareTitle: "Files and backups",
    settingsTitle: "Options",
    contrast: "High contrast",
    a11y: "Accessibility settings…", theme: "Theme",
    helpTitle: "Help",
    nextSteps: "Next steps",
    keys: "Keyboard shortcuts", palette: "Command palette", tour: "Take the tour",
  },

  // Panels on demand.
  panel: {
    close: (name: string) => `Close ${name}`,
    closeTip: (name: string) => `Close ${name} (Esc)`,
    pin: (name: string) => `Keep ${name} open`,
    unpinned: (name: string) => `${name} closes when you are done with it.`,
    pinnedNow: (name: string) => `${name} stays open until you close it.`,
    sources: "the sources panel", side: "the side panel", paper: "this panel",
    sourcesTitle: "Sources", evidenceTitle: "Evidence", assistantTitle: "Assistant", referenceTitle: "Reference",
  },

  // Outline (Docs-style, at the left edge of the canvas).
  outline: {
    show: "Show the outline", hide: "Hide the outline", title: "Outline",
    empty: "Headings you add to the paper appear here.",
  },

  // KeyTips.
  keytips: {
    on: "KeyTips on: press a letter for a tab, then for a tool. Esc goes back.",
    off: "KeyTips off.",
  },

  // The ⓘ notes (InfoTip): one or two sentences; the guide says the rest.
  info: {
    about: (tool: string) => `About ${tool}`,
    more: "Read more in the guide",
    sources: "The files you read and cite. Folio keeps each exactly as it is.",
    evidence: "The exact passages you rely on, each with its place in the source. Quotes are checked word for word.",
    record: "Every change is recorded on this computer in a chain that shows if anything was altered.",
    nextSteps: "Each step is ticked only from what is really in the project.",
    ribbon: "Tools on top, by tab. Press Alt for letter keys; Ctrl+F1 folds the ribbon.",
  },
  empty: {
    sources: "No sources yet", sourcesAction: "Import files",
    evidence: "No evidence saved yet", evidenceRead: "Read a source", evidenceImport: "Import files",
    noProjects: "No projects yet",
  },

  zoom: {
    label: "Zoom", in: "Zoom in", out: "Zoom out", choose: (pct: number) => `Zoom ${pct}%: choose a size`,
    fitWidth: "Fit the width", wholePage: "Whole page",
  },
  savedLocal: "Saved on this computer",

  font: {
    title: "Font", typeface: "Typeface", size: "Size (points)", colour: "Colour", asStyle: "(as the style)", effects: "Effects",
    position: "Position", positions: { normal: "Normal", superscript: "Raised (superscript)", subscript: "Lowered (subscript)" },
    preview: "Preview", sample: "The quick brown fox jumps over the lazy dog", sizeRange: "A size from 1 to 400 points.",
  },
  launcher: {
    font: "More font settings", paragraph: "More paragraph settings", styles: "Change the styles of the whole paper",
    setup: "More page setup: margins, size, headers and footers", citations: "Citation style and title page",
  },

  // Status bar and guidance.
  status: {
    nextSteps: "Next steps", nextStepsTip: "What is done and what comes next (File › Info)",
    dismiss: "Hide this hint",
  },
} as const;
