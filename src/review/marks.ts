// Marcas de comentário no editor (004, T028; FR-010, FR-012): os `ranges` de `ReviewUpdate`
// (conversas abertas e não destacadas do arquivo do editor) viram `Decoration.mark` com
// `data-thread-id`. Entre dois `ReviewUpdate`, as marcas seguem as edições locais pelo
// mapeamento do CodeMirror; o núcleo manda as posições certas no próximo `anchors_moved`.
//
// Os estilos ficam em workspace.css (a CSP não deixa o CodeMirror injetar tema sem nonce).
import { StateEffect, StateField, type EditorState, type Extension } from "@codemirror/state";
import { Decoration, EditorView, type DecorationSet } from "@codemirror/view";
import type { ReviewRange } from "../ipc";

export interface ReviewMark {
  threadId: string;
  from: number;
  to: number;
  active: boolean;
}

interface Span {
  threadId: string;
  from: number;
  to: number;
}

interface MarksValue {
  decorations: DecorationSet;
  active: string | null;
}

const replaceMarks = StateEffect.define<Span[]>();
const activate = StateEffect.define<string | null>();

function build(spans: Span[], active: string | null): DecorationSet {
  return Decoration.set(
    spans.map((s) =>
      Decoration.mark({
        class: s.threadId === active ? "cm-review-mark cm-review-mark-active" : "cm-review-mark",
        attributes: { "data-thread-id": s.threadId },
        threadId: s.threadId,
      }).range(s.from, s.to),
    ),
    true,
  );
}

function spansOf(decorations: DecorationSet, length: number): Span[] {
  const out: Span[] = [];
  decorations.between(0, length, (from, to, value) => {
    out.push({ threadId: String(value.spec.threadId), from, to });
  });
  return out;
}

const marksField = StateField.define<MarksValue>({
  create: () => ({ decorations: Decoration.none, active: null }),
  update(value, tr) {
    let { decorations, active } = value;
    decorations = decorations.map(tr.changes);
    let rebuild: Span[] | null = null;
    for (const effect of tr.effects) {
      if (effect.is(replaceMarks)) rebuild = effect.value;
      if (effect.is(activate)) {
        active = effect.value;
        rebuild ??= spansOf(decorations, tr.state.doc.length);
      }
    }
    if (rebuild) decorations = build(rebuild, active);
    return { decorations, active };
  },
  provide: (field) => EditorView.decorations.from(field, (v) => v.decorations),
});

export interface ReviewMarksOptions {
  /** Clique numa marca: a conversa mais interna sob o ponteiro. */
  onSelect?: (threadId: string) => void;
}

export function reviewMarks(opts: ReviewMarksOptions = {}): Extension {
  return [
    marksField,
    EditorView.domEventHandlers({
      click(event) {
        const target = event.target instanceof Element ? event.target : null;
        const mark = target?.closest<HTMLElement>("[data-thread-id]");
        const id = mark?.dataset.threadId;
        if (id) opts.onSelect?.(id);
        return false;
      },
    }),
  ];
}

const key = (spans: Span[]) =>
  spans
    .map((s) => `${s.threadId}:${s.from}:${s.to}`)
    .sort()
    .join("\n");

/**
 * Troca as marcas pelas de `ranges` que são de `path` (cortadas ao texto; vazias ignoradas).
 * Devolve `false`, sem transação, quando o conjunto é o mesmo que já está no editor.
 */
export function setReviewRanges(view: EditorView, path: string, ranges: ReviewRange[]): boolean {
  const length = view.state.doc.length;
  const clamp = (n: number) => Math.min(Math.max(0, Math.trunc(n)), length);
  const spans: Span[] = [];
  for (const r of ranges) {
    if (r.path !== path || !Number.isFinite(r.from) || !Number.isFinite(r.to)) continue;
    const from = clamp(r.from);
    const to = clamp(r.to);
    if (from < to) spans.push({ threadId: r.threadId, from, to });
  }
  const current = view.state.field(marksField, false);
  if (!current) return false;
  if (key(spans) === key(spansOf(current.decorations, length))) return false;
  view.dispatch({ effects: replaceMarks.of(spans) });
  return true;
}

/** Destaca as marcas de `threadId` (ou nenhuma, com `null`). */
export function setActiveThread(view: EditorView, threadId: string | null): void {
  if (!view.state.field(marksField, false)) return;
  view.dispatch({ effects: activate.of(threadId) });
}

/** Marcas atuais em ordem do texto (testes e navegação). */
export function reviewMarksOf(state: EditorState): ReviewMark[] {
  const value = state.field(marksField, false);
  if (!value) return [];
  return spansOf(value.decorations, state.doc.length)
    .map((s) => ({ ...s, active: s.threadId === value.active }))
    .sort((a, b) => a.from - b.from || a.to - b.to || a.threadId.localeCompare(b.threadId));
}
