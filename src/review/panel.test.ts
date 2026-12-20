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
/** Seleção do editor que o painel vê ("Reancorar na seleção"). */
let selection: { path: string; from: number; to: number } | null = null;

async function mount(threads: Thread[], extra: Record<string, (a: Record<string, unknown>) => unknown> = {}) {
  const core = fakeCore({
    list_threads: () => threads,
    known_names: () => ["Ana", "Bruno"],
    ...extra,
  });
  const container = document.createElement("div");
  document.body.append(container);
  const onOpenThread = vi.fn();
  const panel = mountReviewPanel(container, { ipc: core.ipc, onOpenThread, selection: () => selection });
  panels.push(panel);
  await panel.refresh();
  return { core, container, panel, onOpenThread };
}

const cards = (c: HTMLElement) => [...c.querySelectorAll<HTMLElement>(".review-card")];

afterEach(() => {
  for (const p of panels) p.destroy();
  panels = [];
  selection = null;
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

describe("aba Resolvidos e ações de estado (004, T034; FR-011, FR-015, FR-016)", () => {
  const tab = (c: HTMLElement, name: RegExp) =>
    [...c.querySelectorAll<HTMLElement>('[role="tab"]')].find((t) => name.test(t.textContent ?? ""));

  function statusCore() {
    const open = [thread({ id: "a1", quote: "aberta" })];
    const resolved = [
      thread({ id: "r2", quote: "mais recente", status: "resolved", statusBy: "Bruno", statusAt: "2026-12-02T16:00:00Z" }),
      thread({ id: "r1", quote: "mais antiga", status: "resolved", statusBy: "Ana", statusAt: "2026-11-30T09:00:00Z" }),
    ];
    const lists = { open, resolved };
    return {
      lists,
      handlers: {
        list_threads: (a: Record<string, unknown>) => lists[a.status as "open" | "resolved"],
        set_thread_status: (a: Record<string, unknown>) => {
          const id = a.threadId as string;
          const to = a.status as "open" | "resolved";
          const from = to === "open" ? "resolved" : "open";
          const moved = lists[from].find((t) => t.id === id)!;
          lists[from] = lists[from].filter((t) => t.id !== id);
          const changed = { ...moved, status: to, statusBy: "Ana", statusAt: "2026-12-02T17:00:00Z" } as Thread;
          lists[to] = to === "resolved" ? [changed, ...lists[to]] : [...lists[to], changed];
          return changed;
        },
      },
    };
  }

  it("aba Resolvidos lista na ordem do núcleo, com quem resolveu e quando", async () => {
    const { handlers } = statusCore();
    const { core, container } = await mount([], handlers);
    tab(container, /Resolvidos/)!.click();
    await vi.waitFor(() => expect(cards(container).map((c) => c.dataset.threadId)).toEqual(["r2", "r1"]));
    expect(core.calls("list_threads").at(-1)?.args).toEqual({ status: "resolved" });
    expect(tab(container, /Resolvidos/)?.getAttribute("aria-selected")).toBe("true");
    expect(tab(container, /Abertos/)?.getAttribute("aria-selected")).toBe("false");
    const status = cards(container)[0]?.querySelector(".review-status");
    expect(status?.textContent).toContain("Resolvida por Bruno");
    expect(status?.querySelector("time")?.getAttribute("datetime")).toBe("2026-12-02T16:00:00Z");
  });

  it("Resolver tira a conversa de Abertos; ela aparece em Resolvidos", async () => {
    const { handlers } = statusCore();
    const { core, container } = await mount([], handlers);
    cards(container)[0]?.querySelector<HTMLButtonElement>(".review-resolve")?.click();
    await vi.waitFor(() => expect(cards(container)).toHaveLength(0));
    expect(core.calls("set_thread_status")[0]?.args).toEqual({ threadId: "a1", status: "resolved" });
    tab(container, /Resolvidos/)!.click();
    await vi.waitFor(() => expect(cards(container).map((c) => c.dataset.threadId)).toEqual(["a1", "r2", "r1"]));
  });

  it("Reabrir devolve a conversa às abertas", async () => {
    const { handlers } = statusCore();
    const { core, container } = await mount([], handlers);
    tab(container, /Resolvidos/)!.click();
    await vi.waitFor(() => expect(cards(container)).toHaveLength(2));
    cards(container)[1]?.querySelector<HTMLButtonElement>(".review-reopen")?.click();
    await vi.waitFor(() => expect(cards(container).map((c) => c.dataset.threadId)).toEqual(["r2"]));
    expect(core.calls("set_thread_status")[0]?.args).toEqual({ threadId: "r1", status: "open" });
    tab(container, /Abertos/)!.click();
    await vi.waitFor(() => expect(cards(container).map((c) => c.dataset.threadId)).toEqual(["a1", "r1"]));
  });

  it("cartão aberto tem Resolver; resolvido tem Reabrir e Responder; nenhum tem Aceitar/Rejeitar", async () => {
    const { handlers } = statusCore();
    const { container } = await mount([], handlers);
    const labels = () => [...container.querySelectorAll(".review-card button")].map((b) => b.textContent ?? "");
    expect(labels()).toContain("Resolver");
    expect(labels()).not.toContain("Reabrir");
    tab(container, /Resolvidos/)!.click();
    await vi.waitFor(() => expect(cards(container)).toHaveLength(2));
    expect(labels()).toContain("Reabrir");
    expect(labels()).toContain("Responder");
    expect(labels()).not.toContain("Resolver");
    expect(container.textContent).not.toMatch(/Aceitar|Rejeitar/);
  });

  it("setCounts mostra as contagens das duas abas", async () => {
    const { handlers } = statusCore();
    const { container, panel } = await mount([], handlers);
    panel.setCounts(3, 7);
    expect(tab(container, /Abertos/)?.querySelector(".review-count")?.textContent).toBe("3");
    expect(tab(container, /Resolvidos/)?.querySelector(".review-count")?.textContent).toBe("7");
  });

  it("erro ao resolver mostra a mensagem e mantém o cartão", async () => {
    const { handlers } = statusCore();
    const { container } = await mount([], {
      ...handlers,
      set_thread_status: () => {
        throw "review_read_only";
      },
    });
    cards(container)[0]?.querySelector<HTMLButtonElement>(".review-resolve")?.click();
    await vi.waitFor(() =>
      expect(container.querySelector('[role="alert"]')?.textContent).toContain("só para leitura"),
    );
    expect(cards(container)).toHaveLength(1);
  });
});

describe("apagar, excluir e reancorar (004, T043; FR-009, FR-017 a FR-019)", () => {
  const dialog = () => document.querySelector<HTMLElement>('[role="alertdialog"]');
  const dialogButton = (name: RegExp) =>
    [...(dialog()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => name.test(b.textContent ?? ""));
  const me = (name: string | null, owner: string | null) => ({
    get_identity: () => ({ displayName: name, owner, isOwner: name !== null && name === owner }),
  });

  it("Apagar só aparece nas mensagens com can.delete e chama delete_message", async () => {
    const t = thread({
      messages: [message({ id: "m1", can: { delete: false } }), message({ id: "m2", author: "Bruno", can: { delete: true } })],
    });
    const { core, container } = await mount([t], {
      delete_message: () => ({ ...t, messages: [t.messages[0], { ...t.messages[1], deleted: true, body: "" }] }),
    });
    const buttons = [...container.querySelectorAll<HTMLElement>(".review-message")].map(
      (m) => m.querySelector(".review-delete-message") !== null,
    );
    expect(buttons).toEqual([false, true]);
    container.querySelectorAll<HTMLButtonElement>(".review-delete-message")[0]!.click();
    await vi.waitFor(() => expect(core.calls("delete_message")).toHaveLength(1));
    expect(core.calls("delete_message")[0]?.args).toEqual({ threadId: "t1", messageId: "m2" });
  });

  it("Excluir conversa só com can.delete; cancelar não chama o núcleo", async () => {
    const { core, container } = await mount([thread({ id: "t1", can: { delete: true } }), thread({ id: "t2" })], {
      delete_thread: () => ({}),
    });
    expect(cards(container).map((c) => c.querySelector(".review-delete-thread") !== null)).toEqual([true, false]);
    cards(container)[0]!.querySelector<HTMLButtonElement>(".review-delete-thread")!.click();
    expect(dialog()?.textContent).toContain("Excluir esta conversa");
    dialogButton(/Cancelar/)!.click();
    expect(dialog()).toBeNull();
    await settleUi();
    expect(core.calls("delete_thread")).toHaveLength(0);
  });

  it("confirmar a exclusão chama delete_thread com confirm: true", async () => {
    let threads = [thread({ id: "t1", can: { delete: true } })];
    const { core, container } = await mount([], {
      list_threads: () => threads,
      delete_thread: () => {
        threads = [];
        return {};
      },
    });
    cards(container)[0]!.querySelector<HTMLButtonElement>(".review-delete-thread")!.click();
    dialogButton(/^Excluir/)!.click();
    await vi.waitFor(() => expect(cards(container)).toHaveLength(0));
    expect(core.calls("delete_thread")[0]?.args).toEqual({ threadId: "t1", confirm: true });
  });

  it("Excluir todos os resolvidos só aparece para o dono, na aba Resolvidos", async () => {
    const resolved = [thread({ id: "r1", status: "resolved", statusBy: "Ana", statusAt: "2026-12-01T10:00:00Z" })];
    const lists = (a: Record<string, unknown>) => (a.status === "resolved" ? resolved : []);
    const asBruno = await mount([], { list_threads: lists, ...me("Bruno", "Ana") });
    tabOf(asBruno.container, /Resolvidos/)!.click();
    await vi.waitFor(() => expect(cards(asBruno.container)).toHaveLength(1));
    expect(asBruno.container.querySelector(".review-delete-resolved")).toBeNull();

    const asAna = await mount([], { list_threads: lists, ...me("Ana", "Ana"), delete_resolved: () => ({ deleted: 1 }) });
    expect(asAna.container.querySelector(".review-delete-resolved")).toBeNull();
    tabOf(asAna.container, /Resolvidos/)!.click();
    await vi.waitFor(() => expect(asAna.container.querySelector(".review-delete-resolved")).not.toBeNull());
    asAna.container.querySelector<HTMLButtonElement>(".review-delete-resolved")!.click();
    await vi.waitFor(() => expect(dialog()?.textContent).toContain("Excluir todas as conversas resolvidas"));
    dialogButton(/^Excluir/)!.click();
    await vi.waitFor(() => expect(asAna.core.calls("delete_resolved")).toHaveLength(1));
    expect(asAna.core.calls("delete_resolved")[0]?.args).toEqual({ confirm: true });
  });

  it("sem dono registrado, a primeira ação de dono pergunta \"Você é o dono?\"", async () => {
    let owner: string | null = null;
    const resolved = [thread({ id: "r1", status: "resolved", statusBy: "Ana", statusAt: "2026-12-01T10:00:00Z" })];
    const { core, container } = await mount([], {
      list_threads: (a) => (a.status === "resolved" ? resolved : []),
      get_identity: () => ({ displayName: "Ana", owner, isOwner: owner === "Ana" }),
      claim_ownership: () => {
        owner = "Ana";
        return { owner };
      },
      delete_resolved: () => ({ deleted: 1 }),
    });
    tabOf(container, /Resolvidos/)!.click();
    await vi.waitFor(() => expect(container.querySelector(".review-delete-resolved")).not.toBeNull());
    container.querySelector<HTMLButtonElement>(".review-delete-resolved")!.click();
    await vi.waitFor(() => expect(dialog()?.textContent).toContain("Você é o dono"));
    dialogButton(/Sou o dono/)!.click();
    await vi.waitFor(() => expect(core.calls("claim_ownership")).toHaveLength(1));
    await vi.waitFor(() => expect(dialog()?.textContent).toContain("Excluir todas as conversas resolvidas"));
    dialogButton(/^Excluir/)!.click();
    await vi.waitFor(() => expect(core.calls("delete_resolved")).toHaveLength(1));
  });

  it("recusar a pergunta do dono não registra nem exclui", async () => {
    const resolved = [thread({ id: "r1", status: "resolved", statusBy: "Ana", statusAt: "2026-12-01T10:00:00Z" })];
    const { core, container } = await mount([], {
      list_threads: (a) => (a.status === "resolved" ? resolved : []),
      ...me("Ana", null),
    });
    tabOf(container, /Resolvidos/)!.click();
    await vi.waitFor(() => expect(container.querySelector(".review-delete-resolved")).not.toBeNull());
    container.querySelector<HTMLButtonElement>(".review-delete-resolved")!.click();
    await vi.waitFor(() => expect(dialog()).not.toBeNull());
    dialogButton(/Cancelar/)!.click();
    await settleUi();
    expect(core.calls("claim_ownership")).toHaveLength(0);
    expect(core.calls("delete_resolved")).toHaveLength(0);
  });

  it("conversa detached oferece Reancorar na seleção", async () => {
    const t = thread({ detached: true, range: null });
    const { core, container } = await mount([t], {
      reanchor_thread: (a) => ({ ...t, detached: false, range: { from: a.from, to: a.to } }),
    });
    const button = container.querySelector<HTMLButtonElement>(".review-reanchor");
    expect(button?.textContent).toBe("Reancorar na seleção");
    button!.click();
    await settleUi();
    expect(core.calls("reanchor_thread")).toHaveLength(0);
    expect(container.querySelector('[role="alert"]')?.textContent).toContain("Selecione um trecho");

    selection = { path: "main.typ", from: 4, to: 9 };
    button!.click();
    await vi.waitFor(() => expect(core.calls("reanchor_thread")).toHaveLength(1));
    expect(core.calls("reanchor_thread")[0]?.args).toEqual({ threadId: "t1", path: "main.typ", from: 4, to: 9 });
  });

  it("conversa com trecho não oferece reancorar", async () => {
    const { container } = await mount([thread()]);
    expect(container.querySelector(".review-reanchor")).toBeNull();
  });
});

const tabOf = (c: HTMLElement, name: RegExp) =>
  [...c.querySelectorAll<HTMLElement>('[role="tab"]')].find((t) => name.test(t.textContent ?? ""));
const settleUi = () => new Promise((r) => setTimeout(r, 0));

describe("acessibilidade do painel (004, T055)", () => {
  const tabs = (c: HTMLElement) => [...c.querySelectorAll<HTMLButtonElement>("[role=tab]")];
  const key = (el: HTMLElement, k: string) =>
    el.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));

  it("abas ligadas ao painel: tablist com nome, aria-controls e aria-labelledby", async () => {
    const { container } = await mount([thread()]);
    const list = container.querySelector("[role=tablist]")!;
    expect(list.getAttribute("aria-label")).toBe("Conversas");
    const panel = container.querySelector<HTMLElement>("[role=tabpanel]")!;
    const [open, resolved] = tabs(container);
    expect(open!.getAttribute("aria-controls")).toBe(panel.id);
    expect(resolved!.getAttribute("aria-controls")).toBe(panel.id);
    expect(panel.getAttribute("aria-labelledby")).toBe(open!.id);
    expect(panel.id).not.toBe("");
    expect(open!.id).not.toBe(resolved!.id);
  });

  it("só a aba selecionada entra no Tab (tabindex móvel)", async () => {
    const { container, panel } = await mount([thread()]);
    const [open, resolved] = tabs(container);
    expect(open!.tabIndex).toBe(0);
    expect(resolved!.tabIndex).toBe(-1);
    await panel.showTab("resolved");
    expect(open!.tabIndex).toBe(-1);
    expect(resolved!.tabIndex).toBe(0);
    expect(container.querySelector("[role=tabpanel]")!.getAttribute("aria-labelledby")).toBe(resolved!.id);
  });

  it("setas, Home e End trocam de aba, movem o foco e atualizam aria-selected", async () => {
    const { container, core } = await mount([thread()]);
    const [open, resolved] = tabs(container);
    open!.focus();
    key(open!, "ArrowRight");
    await settleAll();
    expect(document.activeElement).toBe(resolved);
    expect(resolved!.getAttribute("aria-selected")).toBe("true");
    expect(open!.getAttribute("aria-selected")).toBe("false");
    expect(core.calls("list_threads").at(-1)?.args).toEqual({ status: "resolved" });

    key(resolved!, "ArrowRight"); // volta ao começo
    await settleAll();
    expect(document.activeElement).toBe(open);
    key(open!, "ArrowLeft");
    await settleAll();
    expect(document.activeElement).toBe(resolved);
    key(resolved!, "Home");
    await settleAll();
    expect(document.activeElement).toBe(open);
    key(open!, "End");
    await settleAll();
    expect(document.activeElement).toBe(resolved);
  });

  it("botões repetidos em cada cartão têm nome que diz qual conversa", async () => {
    const { container } = await mount([
      thread({ id: "t1", quote: "revisão colaborativa", messages: [message({ can: { delete: true } })], can: { delete: true } }),
      thread({ id: "t2", quote: "doze participantes" }),
    ]);
    const [first, second] = cards(container);
    const name = (card: HTMLElement, cls: string) =>
      card.querySelector<HTMLButtonElement>(cls)!.getAttribute("aria-label");
    expect(name(first!, ".review-quote")).toBe("Ir ao trecho “revisão colaborativa” em main.typ");
    expect(name(first!, ".review-reply-open")).toBe("Responder à conversa sobre “revisão colaborativa”");
    expect(name(first!, ".review-resolve")).toBe("Resolver a conversa sobre “revisão colaborativa”");
    expect(name(first!, ".review-delete-message")).toBe("Apagar a mensagem de Ana");
    expect(name(second!, ".review-resolve")).toBe("Resolver a conversa sobre “doze participantes”");
    // O texto visível continua curto.
    expect(first!.querySelector(".review-resolve")!.textContent).toBe("Resolver");
  });

  it("depois de responder, o foco volta ao editor (onSent)", async () => {
    let threads = [thread()];
    const core = fakeCore({
      list_threads: () => threads,
      known_names: () => [],
      reply: () => {
        threads = [thread({ messages: [message(), message({ id: "m2", body: "Ok." })] })];
        return threads[0];
      },
    });
    const container = document.createElement("div");
    document.body.append(container);
    const onSent = vi.fn();
    const panel = mountReviewPanel(container, { ipc: core.ipc, onOpenThread: vi.fn(), selection: () => null, onSent });
    panels.push(panel);
    await panel.refresh();
    container.querySelector<HTMLButtonElement>(".review-reply-open")!.click();
    const view = EditorView.findFromDOM(container.querySelector<HTMLElement>(".review-reply .cm-editor")!)!;
    view.dispatch({ changes: { from: 0, insert: "Ok." } });
    container.querySelector<HTMLButtonElement>(".review-composer-send")!.click();
    await settleAll();
    expect(core.calls("reply")).toHaveLength(1);
    expect(onSent).toHaveBeenCalledTimes(1);
  });
});

async function settleAll() {
  for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r, 0));
}
