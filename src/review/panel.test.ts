// Testes do painel de revisão (004, T025; FR-011, FR-012, FR-014, FR-009): aba "Abertos" na
// ordem do documento (a do núcleo), cartão com autor, hora, trecho citado e mensagens; texto
// sempre como `textContent` (corpo com `<script>`/`<img onerror>` aparece literal); menção
// gravada destacada; clique no cartão leva ao trecho; conversa `detached` mostra "trecho
// removido"; responder pelo cartão chama `reply` e atualiza.
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Thread, ThreadMessage } from "../ipc";
import { fakeCore } from "../testing/fake-core";
import { mountReviewPanel, type ReviewPanelHandle } from "./panel";

function message(m: Partial<ThreadMessage> = {}): ThreadMessage {
  return {
    id: "m1",
    author: "Ana",
    at: "2026-12-02T14:05:00Z",
    body: "Qual organização?",
    mentions: [],
    deleted: false,
    can: { delete: false },
    ...m,
  };
}

function thread(t: Partial<Thread> = {}): Thread {
  return {
    id: "t1",
    path: "main.typ",
    quote: "revisão colaborativa",
    status: "open",
    detached: false,
    range: { from: 10, to: 30 },
    openedBy: "Ana",
    openedAt: "2026-12-02T14:05:00Z",
    messages: [message()],
    can: { delete: false },
    ...t,
  };
}

let panels: ReviewPanelHandle[] = [];

async function mount(threads: Thread[], extra: Record<string, (a: Record<string, unknown>) => unknown> = {}) {
  const core = fakeCore({
    list_threads: () => threads,
    known_names: () => ["Ana", "Bruno"],
    ...extra,
  });
  const container = document.createElement("div");
  document.body.append(container);
  const onOpenThread = vi.fn();
  const panel = mountReviewPanel(container, { ipc: core.ipc, onOpenThread });
  panels.push(panel);
  await panel.refresh();
  return { core, container, panel, onOpenThread };
}

const cards = (c: HTMLElement) => [...c.querySelectorAll<HTMLElement>(".review-card")];

afterEach(() => {
  for (const p of panels) p.destroy();
  panels = [];
  document.body.replaceChildren();
});

describe("painel de revisão", () => {
  it("aba Abertos lista na ordem do núcleo, com a contagem", async () => {
    const { core, container } = await mount([
      thread({ id: "t1", quote: "primeiro" }),
      thread({ id: "t2", quote: "segundo" }),
    ]);
    expect(core.calls("list_threads")[0]?.args).toEqual({ status: "open" });
    const tab = container.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]');
    expect(tab?.textContent).toContain("Abertos");
    expect(tab?.textContent).toContain("2");
    expect(cards(container).map((c) => c.dataset.threadId)).toEqual(["t1", "t2"]);
  });

  it("sem conversas mostra o aviso de lista vazia", async () => {
    const { container } = await mount([]);
    expect(cards(container)).toHaveLength(0);
    expect(container.textContent).toContain("Nenhuma conversa aberta");
  });

  it("cartão mostra trecho, autor, hora e mensagens em ordem", async () => {
    const { container } = await mount([
      thread({
        messages: [
          message({ id: "m1", author: "Ana", body: "Qual organização?" }),
          message({ id: "m2", author: "Bruno", at: "2026-12-02T15:00:00Z", body: "A da tabela 2." }),
        ],
      }),
    ]);
    const [card] = cards(container);
    expect(card?.querySelector(".review-quote")?.textContent).toBe("revisão colaborativa");
    const msgs = [...(card?.querySelectorAll<HTMLElement>(".review-message") ?? [])];
    expect(msgs.map((m) => m.querySelector(".review-author")?.textContent)).toEqual(["Ana", "Bruno"]);
    expect(msgs.map((m) => m.querySelector(".review-body")?.textContent)).toEqual([
      "Qual organização?",
      "A da tabela 2.",
    ]);
    const time = msgs[1]?.querySelector("time");
    expect(time?.getAttribute("datetime")).toBe("2026-12-02T15:00:00Z");
    expect(time?.textContent).not.toBe("");
  });

  it("texto da mensagem e do trecho é literal (FR-014)", async () => {
    const evil = '<script>alert(1)</script><img src=x onerror="alert(2)">';
    const { container } = await mount([
      thread({ quote: evil, openedBy: "<b>Eve</b>", messages: [message({ author: "<b>Eve</b>", body: evil })] }),
    ]);
    const [card] = cards(container);
    expect(card?.querySelector("script, img, b")).toBeNull();
    expect(card?.querySelector(".review-body")?.textContent).toBe(evil);
    expect(card?.querySelector(".review-quote")?.textContent).toBe(evil);
    expect(card?.querySelector(".review-author")?.textContent).toBe("<b>Eve</b>");
  });

  it("menção gravada aparece destacada; nome não mencionado fica literal", async () => {
    const { container } = await mount([
      thread({ messages: [message({ body: "@{Ana} e @{Zé}, confere?", mentions: ["Ana"] })] }),
    ]);
    const body = container.querySelector(".review-body");
    expect([...(body?.querySelectorAll(".review-mention") ?? [])].map((m) => m.textContent)).toEqual(["@Ana"]);
    expect(body?.textContent).toBe("@Ana e @{Zé}, confere?");
  });

  it("mensagem apagada mostra só a indicação", async () => {
    const { container } = await mount([
      thread({ messages: [message(), message({ id: "m2", body: "", deleted: true })] }),
    ]);
    const msgs = container.querySelectorAll(".review-message");
    expect(msgs[1]?.textContent).toContain("Mensagem apagada");
  });

  it("clique no cartão leva ao trecho", async () => {
    const t = thread();
    const { container, onOpenThread } = await mount([t]);
    cards(container)[0]?.querySelector<HTMLElement>(".review-quote")?.click();
    expect(onOpenThread).toHaveBeenCalledWith(t);
  });

  it("conversa detached mostra trecho removido", async () => {
    const { container } = await mount([thread({ detached: true, range: null })]);
    const [card] = cards(container);
    expect(card?.classList.contains("is-detached")).toBe(true);
    expect(card?.textContent).toContain("trecho removido");
  });

  it("highlight destaca o cartão e tira o anterior", async () => {
    const { container, panel } = await mount([thread({ id: "t1" }), thread({ id: "t2" })]);
    panel.highlight("t2");
    expect(cards(container).map((c) => c.classList.contains("is-active"))).toEqual([false, true]);
    panel.highlight("t1");
    expect(cards(container).map((c) => c.classList.contains("is-active"))).toEqual([true, false]);
    panel.highlight(null);
    expect(container.querySelector(".review-card.is-active")).toBeNull();
  });

  it("responder pelo cartão chama reply e mostra a resposta", async () => {
    const t = thread();
    const replied = thread({ messages: [message(), message({ id: "m2", author: "Bruno", body: "Feito." })] });
    let current = [t];
    const { core, container } = await mount(current, {
      list_threads: () => current,
      reply: () => {
        current = [replied];
        return replied;
      },
    });
    cards(container)[0]?.querySelector<HTMLButtonElement>(".review-reply-open")?.click();
    const editor = cards(container)[0]?.querySelector<HTMLElement>(".review-composer .cm-editor");
    expect(editor).not.toBeNull();
    const view = EditorView.findFromDOM(editor as HTMLElement);
    view?.dispatch({ changes: { from: 0, insert: "Feito." } });
    cards(container)[0]?.querySelector<HTMLButtonElement>(".review-composer-send")?.click();
    await vi.waitFor(() => expect(core.calls("reply")).toHaveLength(1));
    expect(core.calls("reply")[0]?.args).toEqual({ threadId: "t1", body: "Feito." });
    await vi.waitFor(() => expect(container.querySelectorAll(".review-message")).toHaveLength(2));
  });

  it("clear esvazia a lista e a contagem sem chamar o núcleo", async () => {
    const { core, container, panel } = await mount([thread()]);
    const calls = core.calls("list_threads").length;
    panel.clear();
    expect(cards(container)).toHaveLength(0);
    expect(container.querySelector(".review-count")?.textContent).toBe("0");
    expect(core.calls("list_threads")).toHaveLength(calls);
  });

  it("falha ao listar mostra a mensagem de erro", async () => {
    const { container } = await mount([], {
      list_threads: () => {
        throw "review_read_only";
      },
    });
    expect(container.querySelector('[role="alert"]')?.textContent).toContain("só para leitura");
  });
});
