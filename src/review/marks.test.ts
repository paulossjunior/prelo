// Testes das marcas de comentário no editor (004, T024; FR-010, FR-012): os `ranges` de
// `ReviewUpdate` viram `Decoration.mark` no CodeMirror, só os do arquivo do editor; a troca é
// pelo conjunto de ids (lista igual não gera transação); conversas sobrepostas ficam as duas
// marcadas; clicar numa marca escolhe a conversa (a mais interna, se sobrepostas).
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ReviewRange } from "../ipc";
import { reviewMarks, reviewMarksOf, setActiveThread, setReviewRanges } from "./marks";

const TEXT = "Este artigo descreve um estudo sobre revisão.";
const at = (word: string) => {
  const from = TEXT.indexOf(word);
  return { from, to: from + word.length };
};
const range = (threadId: string, word: string, path = "main.typ"): ReviewRange => ({
  path,
  threadId,
  ...at(word),
});

let views: EditorView[] = [];

function mount(onSelect?: (id: string) => void): EditorView {
  const parent = document.createElement("div");
  document.body.append(parent);
  const view = new EditorView({
    parent,
    state: EditorState.create({ doc: TEXT, extensions: [reviewMarks({ onSelect })] }),
  });
  views.push(view);
  return view;
}

afterEach(() => {
  for (const v of views) v.destroy();
  views = [];
  document.body.replaceChildren();
});

describe("marcas de comentário", () => {
  it("marca só os trechos do arquivo do editor", () => {
    const view = mount();
    setReviewRanges(view, "main.typ", [
      range("a", "estudo"),
      range("b", "revisão"),
      range("c", "artigo", "cap/metodo.typ"),
    ]);
    expect(reviewMarksOf(view.state)).toEqual([
      { threadId: "a", ...at("estudo"), active: false },
      { threadId: "b", ...at("revisão"), active: false },
    ]);
    const marks = [...view.contentDOM.querySelectorAll<HTMLElement>(".cm-review-mark")];
    expect(marks.map((m) => [m.dataset.threadId, m.textContent])).toEqual([
      ["a", "estudo"],
      ["b", "revisão"],
    ]);
  });

  it("troca pelo conjunto de ids; lista igual não gera transação", () => {
    const view = mount();
    expect(setReviewRanges(view, "main.typ", [range("a", "estudo"), range("b", "revisão")])).toBe(true);
    const state = view.state;
    expect(setReviewRanges(view, "main.typ", [range("b", "revisão"), range("a", "estudo")])).toBe(false);
    expect(view.state).toBe(state);

    expect(setReviewRanges(view, "main.typ", [range("b", "revisão"), range("d", "artigo")])).toBe(true);
    expect(reviewMarksOf(view.state).map((m) => m.threadId)).toEqual(["d", "b"]);
    expect(setReviewRanges(view, "main.typ", [])).toBe(true);
    expect(reviewMarksOf(view.state)).toEqual([]);
  });

  it("conversas sobrepostas ficam as duas marcadas", () => {
    const view = mount();
    setReviewRanges(view, "main.typ", [
      range("fora", "descreve um estudo"),
      range("dentro", "um"),
    ]);
    expect(reviewMarksOf(view.state).map((m) => m.threadId).sort()).toEqual(["dentro", "fora"]);
    const inner = view.contentDOM.querySelector<HTMLElement>('[data-thread-id="dentro"]');
    expect(inner?.textContent).toBe("um");
    expect(inner?.closest('[data-thread-id="fora"]')).not.toBeNull();
  });

  it("edição local desloca as marcas até o próximo ReviewUpdate", () => {
    const view = mount();
    setReviewRanges(view, "main.typ", [range("a", "estudo")]);
    view.dispatch({ changes: { from: 0, insert: "Novo. " } });
    const [mark] = reviewMarksOf(view.state);
    expect(view.state.sliceDoc(mark?.from, mark?.to)).toBe("estudo");
  });

  it("intervalo fora do texto é cortado; vazio é ignorado", () => {
    const view = mount();
    setReviewRanges(view, "main.typ", [
      { path: "main.typ", threadId: "a", from: TEXT.length - 3, to: TEXT.length + 50 },
      { path: "main.typ", threadId: "b", from: 5, to: 5 },
      { path: "main.typ", threadId: "c", from: TEXT.length + 1, to: TEXT.length + 9 },
    ]);
    expect(reviewMarksOf(view.state)).toEqual([
      { threadId: "a", from: TEXT.length - 3, to: TEXT.length, active: false },
    ]);
  });

  it("clicar numa marca escolhe a conversa mais interna", () => {
    const onSelect = vi.fn();
    const view = mount(onSelect);
    setReviewRanges(view, "main.typ", [range("fora", "descreve um estudo"), range("dentro", "um")]);
    view.contentDOM.querySelector('[data-thread-id="dentro"]')?.dispatchEvent(
      new MouseEvent("click", { bubbles: true }),
    );
    expect(onSelect).toHaveBeenLastCalledWith("dentro");
    const outer = [...view.contentDOM.querySelectorAll<HTMLElement>('[data-thread-id="fora"]')].find(
      (el) => el.textContent?.startsWith("descreve"),
    );
    outer?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    expect(onSelect).toHaveBeenLastCalledWith("fora");
  });

  it("a conversa destacada ganha a classe ativa", () => {
    const view = mount();
    setReviewRanges(view, "main.typ", [range("a", "estudo"), range("b", "revisão")]);
    setActiveThread(view, "b");
    expect(reviewMarksOf(view.state).map((m) => [m.threadId, m.active])).toEqual([
      ["a", false],
      ["b", true],
    ]);
    expect(view.contentDOM.querySelector(".cm-review-mark-active")?.textContent).toBe("revisão");
    setActiveThread(view, null);
    expect(view.contentDOM.querySelector(".cm-review-mark-active")).toBeNull();
  });
});
