# The assistant {#the-assistant}

The assistant is a language model running on this computer. It explains, compares and checks,
using your project's sources. It only proposes: nothing it says changes your paper, evidence or
claims until you accept it. You never have to use it.

## What it can and cannot do {#assistant}

![The assistant panel with its modes.](img/assistant-panel.webp)

It **can**: say what your sources argue and where they disagree, find passages that support a
statement, explain a concept in simpler words, ask you questions, point out assumptions, give
feedback on clarity, and review your saved paper against the assignment.

It **cannot**: write your paper for you on its own, change anything without your approval, reach
the internet, or know anything about your sources that is not in them. When it cannot find
evidence, it says so.

Every statement it makes carries a label:

| Label | Meaning |
|---|---|
| Documented | Stated in a source; the passage is shown and Folio checked the quote word for word. |
| Interpretation | A reading of a source. |
| Synthesis | Drawn from more than one source. |
| Inference | Follows from the sources, but no source says it. |
| Hypothesis | A possibility worth checking. |
| Unverified | Folio could not find support for it. |

## Modes {#assistant-modes}

| Mode | For |
|---|---|
| Research | What your sources say and where they disagree. |
| Reasoning | Assumptions, evidence, what follows. |
| Writing | Feedback on clarity and argument. |
| Citation | Which passages support a statement. |
| Learning | Explains and asks you questions. It makes no suggestions to paste. |
| Review | Reviews your saved paper against the assignment and your evidence. |

A suggestion you accept goes into the paper as a proposal you can still edit; the record keeps
what was suggested, what you accepted, and how you changed it.

## Models {#models}

![Models: the models on this computer and what each one is used for.](img/assistant-models.webp)

Folio uses models on this computer only: its own runtime with a model file (GGUF), or Ollama or LM
Studio running on this computer. Open **Models** in the assistant panel to add a model, test it,
and choose which model does what (answers, embeddings for finding passages, vision). The panel
shows the model's context size and, when the runtime reports them, the tokens each answer used.
A figure the runtime does not report is shown as not reported, never estimated.

### When no model is installed {#no-model}

The assistant panel says that no model is set up and what to do. Everything else in Folio works.
With **strict isolation** on (the default), Folio refuses to talk to anything but this computer.

## AI use in your record {#ai-record}

Every session is recorded: the model, its version and settings, the time, the question, the
answer, and what you accepted, rejected or changed. **Review › AI usage statement** writes this up
for your instructor. See [Your record](#your-record).
