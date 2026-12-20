// Painel de revisão (004, T029; FR-011, FR-012, FR-014, FR-009): aba "Abertos" com as
// conversas na ordem do documento (a ordem vem do núcleo, `list_threads`), um cartão por
// conversa com o trecho citado e as mensagens, e "Responder" em cada cartão.
//
// Todo texto vindo de `review.json` (trecho, autor, mensagem) entra como `textContent`; nada é
// interpretado como HTML (FR-014). Menção gravada (`@{nome}` com o nome em `mentions`) aparece
// destacada como `@nome`.
//
// Apagar e excluir (US3, FR-017 a FR-019) só aparecem quando o núcleo diz que a pessoa pode
// (`can.delete`, dono); o núcleo confere de novo e recusa o que chegar sem permissão.
import {
  toIpcError,
  type Identity,
  type Ipc,
  type Thread,
  type ThreadMessage,
  type ThreadStatus,
} from "../ipc";
import { mountComposer, type ComposerHandle } from "./composer";
import { confirmAction } from "./confirm";

export interface ReviewPanelOptions {
  ipc: Pick<
    Ipc,
    | "listThreads"
    | "reply"
    | "knownNames"
    | "setThreadStatus"
    | "deleteMessage"
    | "deleteThread"
    | "deleteResolved"
    | "reanchorThread"
    | "getIdentity"
    | "claimOwnership"
  >;
  /** Clique no cartão: abrir o arquivo e selecionar o trecho (FR-012). */
  onOpenThread: (thread: Thread) => void;
  /** Seleção atual do editor, para "Reancorar na seleção" (FR-009). */
  selection?: () => { path: string; from: number; to: number } | null;
  /** Onde abrir os diálogos de confirmação; padrão `document.body`. */
  dialogParent?: HTMLElement;
  /** Resposta enviada: quem monta o painel devolve o foco ao editor (T055). */
  onSent?: () => void;
}

/** Sufixo único dos ids das abas e da lista (pode haver mais de um painel nos testes). */
let panelSeq = 0;

export interface ReviewPanelHandle {
  readonly element: HTMLElement;
  /** Relê as conversas abertas do núcleo e redesenha. */
  refresh(): Promise<void>;
  /** Mostra a aba "Abertos" ou "Resolvidos" (menu "Revisão"). */
  showTab(status: ThreadStatus): Promise<void>;
  /** Destaca o cartão da conversa (clique numa marca do editor) ou nenhum. */
  highlight(threadId: string | null): void;
  /** Esvazia a lista sem chamar o núcleo (troca de projeto). */
  clear(): void;
  /** Contagens das abas, vindas de `ReviewUpdate` (`open`, `resolved`). */
  setCounts(open: number, resolved: number): void;
  destroy(): void;
}

const MENTION = /@\{([^{}\n]+)\}/gu;

function formatTime(at: string): string {
  const date = new Date(at);
  if (Number.isNaN(date.getTime())) return at;
  try {
    return new Intl.DateTimeFormat("pt-BR", { dateStyle: "short", timeStyle: "short" }).format(date);
  } catch {
    return date.toISOString().replace("T", " ").slice(0, 16);
  }
}

/** Corpo da mensagem como nós de texto, com as menções gravadas destacadas. */
function bodyNodes(doc: Document, m: ThreadMessage): Node[] {
  const nodes: Node[] = [];
  let last = 0;
  for (const match of m.body.matchAll(MENTION)) {
    const name = match[1] ?? "";
    if (!m.mentions.includes(name)) continue;
    const start = match.index ?? 0;
    if (start > last) nodes.push(doc.createTextNode(m.body.slice(last, start)));
    const span = doc.createElement("span");
    span.className = "review-mention";
    span.textContent = `@${name}`;
    nodes.push(span);
    last = start + match[0].length;
  }
  if (last < m.body.length) nodes.push(doc.createTextNode(m.body.slice(last)));
  return nodes;
}

export function mountReviewPanel(container: HTMLElement, opts: ReviewPanelOptions): ReviewPanelHandle {
  const doc = container.ownerDocument;
  const element = doc.createElement("section");
  element.className = "review-panel";
  element.setAttribute("aria-label", "Revisão");

  const seq = ++panelSeq;
  const listId = `review-list-${seq}`;
  const tabs = doc.createElement("div");
  tabs.setAttribute("role", "tablist");
  tabs.setAttribute("aria-label", "Conversas");
  tabs.className = "review-tabs";
  function makeTab(label: string, status: ThreadStatus) {
    const button = doc.createElement("button");
    button.type = "button";
    button.className = "review-tab";
    button.id = `review-tab-${status}-${seq}`;
    button.setAttribute("role", "tab");
    button.setAttribute("aria-controls", listId);
    button.setAttribute("aria-selected", String(status === "open"));
    button.tabIndex = status === "open" ? 0 : -1;
    const count = doc.createElement("span");
    count.className = "review-count";
    count.textContent = "0";
    button.append(doc.createTextNode(`${label} `), count);
    button.addEventListener("click", () => {
      if (current !== status) void showTab(status);
    });
    tabs.append(button);
    return { button, count };
  }
  let current: ThreadStatus = "open";
  const openTab = makeTab("Abertos", "open");
  const resolvedTab = makeTab("Resolvidos", "resolved");
  // Padrão de abas da WAI-ARIA: setas, Home e End movem o foco e trocam de aba.
  tabs.addEventListener("keydown", (e) => {
    const order: ThreadStatus[] = ["open", "resolved"];
    const i = order.indexOf(current);
    const target: ThreadStatus | null =
      e.key === "ArrowRight" || e.key === "ArrowDown"
        ? order[(i + 1) % order.length]!
        : e.key === "ArrowLeft" || e.key === "ArrowUp"
          ? order[(i - 1 + order.length) % order.length]!
          : e.key === "Home"
            ? order[0]!
            : e.key === "End"
              ? order[order.length - 1]!
              : null;
    if (!target) return;
    e.preventDefault();
    (target === "open" ? openTab : resolvedTab).button.focus();
    if (target !== current) void showTab(target);
  });

  const alert = doc.createElement("p");
  alert.className = "ws-field-error";
  alert.setAttribute("role", "alert");
  alert.hidden = true;
  const empty = doc.createElement("p");
  empty.className = "review-empty";
  empty.hidden = true;
  const EMPTY: Record<ThreadStatus, string> = {
    open: "Nenhuma conversa aberta. Selecione um trecho e escolha “Comentar”.",
    resolved: "Nenhuma conversa resolvida.",
  };
  const list = doc.createElement("ol");
  list.className = "review-list";
  list.setAttribute("role", "tabpanel");
  list.id = listId;
  list.setAttribute("aria-labelledby", openTab.button.id);

  // "Excluir todos os resolvidos": só na aba Resolvidos e só para o dono (ou sem dono ainda).
  const bulk = doc.createElement("div");
  bulk.className = "review-bulk";
  bulk.hidden = true;
  const deleteResolved = doc.createElement("button");
  deleteResolved.type = "button";
  deleteResolved.className = "review-delete-resolved btn sm";
  deleteResolved.textContent = "Excluir todos os resolvidos";

  element.append(tabs, alert, bulk, empty, list);
  container.append(element);

  let active: string | null = null;
  let identity: Identity | null = null;
  let generation = 0;
  const dialogParent = () => opts.dialogParent ?? doc.body;

  function showError(err: unknown) {
    alert.textContent = toIpcError(err).message;
    alert.hidden = false;
  }

  /** Chama o núcleo e relê a lista; erro aparece no alerta. */
  async function act(call: () => Promise<unknown>): Promise<void> {
    try {
      await call();
      await refresh();
    } catch (err) {
      showError(err);
    }
  }

  deleteResolved.addEventListener("click", async () => {
    if (identity?.owner === null) {
      const yes = await confirmAction(dialogParent(), {
        title: "Você é o dono deste projeto?",
        body: `O projeto ainda não tem dono registrado. Se você confirmar, “${identity.displayName ?? ""}” passa a ser o dono e pode excluir conversas de outras pessoas.`,
        confirmLabel: "Sou o dono",
      });
      if (!yes) return;
      try {
        await opts.ipc.claimOwnership();
      } catch (err) {
        showError(err);
        return;
      }
    }
    const yes = await confirmAction(dialogParent(), {
      title: "Excluir todas as conversas resolvidas?",
      body: "Todas as conversas da aba Resolvidos serão excluídas, com as respostas. As abertas ficam. Isso não pode ser desfeito.",
      confirmLabel: "Excluir todas",
      danger: true,
    });
    if (yes) await act(() => opts.ipc.deleteResolved(true));
  });
  let composers: ComposerHandle[] = [];

  function clearComposers() {
    for (const c of composers) c.destroy();
    composers = [];
  }

  function card(thread: Thread): HTMLLIElement {
    const li = doc.createElement("li");
    li.className = "review-card";
    li.dataset.threadId = thread.id;
    li.classList.toggle("is-detached", thread.detached);
    li.classList.toggle("is-active", thread.id === active);

    const quote = doc.createElement("button");
    quote.type = "button";
    quote.className = "review-quote";
    quote.title = `${thread.path} — ir ao trecho`;
    quote.setAttribute("aria-label", `Ir ao trecho “${thread.quote}” em ${thread.path}`);
    quote.textContent = thread.quote;
    quote.addEventListener("click", () => opts.onOpenThread(thread));
    li.append(quote);

    if (thread.detached) {
      const detached = doc.createElement("p");
      detached.className = "review-detached";
      detached.textContent = "trecho removido";
      li.append(detached);
    }

    if (thread.status === "resolved" && thread.statusBy) {
      const status = doc.createElement("p");
      status.className = "review-status";
      status.append(`Resolvida por ${thread.statusBy}`);
      if (thread.statusAt) {
        const time = doc.createElement("time");
        time.dateTime = thread.statusAt;
        time.textContent = formatTime(thread.statusAt);
        status.append(" em ", time);
      }
      li.append(status);
    }

    const messages = doc.createElement("ol");
    messages.className = "review-messages";
    for (const m of thread.messages) {
      const item = doc.createElement("li");
      item.className = "review-message";
      const head = doc.createElement("div");
      head.className = "review-message-head";
      const author = doc.createElement("span");
      author.className = "review-author";
      author.textContent = m.author;
      const time = doc.createElement("time");
      time.dateTime = m.at;
      time.textContent = formatTime(m.at);
      head.append(author, time);
      if (m.can.delete && !m.deleted) {
        const del = doc.createElement("button");
        del.type = "button";
        del.className = "review-delete-message btn sm";
        del.textContent = "Apagar";
        del.title = "Apagar esta mensagem";
        del.setAttribute("aria-label", `Apagar a mensagem de ${m.author}`);
        del.addEventListener("click", () => void act(() => opts.ipc.deleteMessage(thread.id, m.id)));
        head.append(del);
      }
      const body = doc.createElement("p");
      body.className = "review-body";
      if (m.deleted) {
        body.classList.add("review-deleted");
        body.textContent = "Mensagem apagada";
      } else {
        body.append(...bodyNodes(doc, m));
      }
      item.append(head, body);
      messages.append(item);
    }
    li.append(messages);

    const slot = doc.createElement("div");
    slot.className = "review-reply";
    const replyButton = doc.createElement("button");
    replyButton.type = "button";
    replyButton.className = "review-reply-open btn sm";
    replyButton.textContent = "Responder";
    const about = `a conversa sobre “${thread.quote.slice(0, 60)}”`;
    replyButton.setAttribute("aria-label", `Responder à conversa sobre “${thread.quote.slice(0, 60)}”`);
    replyButton.addEventListener("click", () => {
      actions.hidden = true;
      const composer = mountComposer(slot, {
        label: `Resposta à conversa sobre “${thread.quote.slice(0, 60)}”`,
        placeholder: "Responder… use @ para mencionar",
        sendLabel: "Responder",
        knownNames: () => opts.ipc.knownNames(),
        submit: async (text) => {
          await opts.ipc.reply(thread.id, text);
          opts.onSent?.();
          void refresh();
        },
      });
      composers.push(composer);
      composer.focus();
    });
    // Comentário é resolvido, não aceito: não há "Aceitar" nem "Rejeitar" (D-03, FR-016).
    const next: ThreadStatus = thread.status === "open" ? "resolved" : "open";
    const statusButton = doc.createElement("button");
    statusButton.type = "button";
    statusButton.className = `${next === "resolved" ? "review-resolve" : "review-reopen"} btn sm`;
    statusButton.textContent = next === "resolved" ? "Resolver" : "Reabrir";
    statusButton.setAttribute("aria-label", `${statusButton.textContent} ${about}`);
    statusButton.addEventListener("click", async () => {
      statusButton.disabled = true;
      try {
        await opts.ipc.setThreadStatus(thread.id, next);
        await refresh();
      } catch (err) {
        alert.textContent = toIpcError(err).message;
        alert.hidden = false;
        statusButton.disabled = false;
      }
    });
    const actions = doc.createElement("div");
    actions.className = "review-actions";
    actions.append(replyButton, statusButton);
    if (thread.detached) {
      const reanchor = doc.createElement("button");
      reanchor.type = "button";
      reanchor.className = "review-reanchor btn sm";
      reanchor.textContent = "Reancorar na seleção";
      reanchor.setAttribute("aria-label", `Reancorar ${about} na seleção`);
      reanchor.addEventListener("click", () => {
        const sel = opts.selection?.();
        if (!sel || sel.from === sel.to) {
          showError("empty_selection");
          return;
        }
        void act(() => opts.ipc.reanchorThread(thread.id, sel.path, sel.from, sel.to));
      });
      actions.append(reanchor);
    }
    if (thread.can.delete) {
      const del = doc.createElement("button");
      del.type = "button";
      del.className = "review-delete-thread btn sm";
      del.textContent = "Excluir conversa";
      del.setAttribute("aria-label", `Excluir ${about}`);
      del.addEventListener("click", async () => {
        const yes = await confirmAction(dialogParent(), {
          title: "Excluir esta conversa?",
          body: "A conversa e todas as respostas serão excluídas. Isso não pode ser desfeito.",
          confirmLabel: "Excluir",
          danger: true,
        });
        if (yes) await act(() => opts.ipc.deleteThread(thread.id, true));
      });
      actions.append(del);
    }
    slot.append(actions);
    li.append(slot);
    return li;
  }

  function render(threads: Thread[]) {
    clearComposers();
    (current === "open" ? openTab : resolvedTab).count.textContent = String(threads.length);
    empty.textContent = EMPTY[current];
    empty.hidden = threads.length > 0;
    list.replaceChildren(...threads.map(card));
  }

  /** Troca de aba e relê; na aba atual, só relê. */
  async function showTab(status: ThreadStatus): Promise<void> {
    if (current !== status) {
      current = status;
      for (const [tab, s] of [
        [openTab, "open"],
        [resolvedTab, "resolved"],
      ] as const) {
        tab.button.setAttribute("aria-selected", String(status === s));
        tab.button.tabIndex = status === s ? 0 : -1;
      }
      list.setAttribute("aria-labelledby", (status === "open" ? openTab : resolvedTab).button.id);
      list.replaceChildren();
      clearComposers();
    }
    await refresh();
  }

  async function refresh(): Promise<void> {
    const mine = ++generation;
    try {
      const threads = await opts.ipc.listThreads(current);
      if (mine !== generation) return;
      if (current === "resolved") {
        identity = await opts.ipc.getIdentity().catch(() => null);
        if (mine !== generation) return;
      }
      alert.hidden = true;
      render(threads);
      // Dono, ou ninguém registrado ainda (a pergunta "Você é o dono?" vem no clique).
      const ownerAction = Boolean(
        current === "resolved" &&
          threads.length > 0 &&
          identity?.displayName &&
          (identity.isOwner || identity.owner === null),
      );
      // Sem permissão o botão nem existe no DOM.
      bulk.replaceChildren(...(ownerAction ? [deleteResolved] : []));
      bulk.hidden = !ownerAction;
    } catch (err) {
      if (mine !== generation) return;
      alert.textContent = toIpcError(err).message;
      alert.hidden = false;
    }
  }

  function highlight(threadId: string | null) {
    active = threadId;
    for (const li of list.querySelectorAll<HTMLElement>(".review-card")) {
      const on = li.dataset.threadId === threadId;
      li.classList.toggle("is-active", on);
      if (on) li.scrollIntoView?.({ block: "nearest" });
    }
  }

  return {
    element,
    refresh,
    showTab,
    highlight,
    setCounts(open, resolved) {
      openTab.count.textContent = String(open);
      resolvedTab.count.textContent = String(resolved);
    },
    clear() {
      generation++;
      identity = null;
      bulk.replaceChildren();
      bulk.hidden = true;
      resolvedTab.count.textContent = "0";
      active = null;
      alert.hidden = true;
      render([]);
      empty.hidden = true;
    },
    destroy() {
      generation++;
      clearComposers();
      element.remove();
    },
  };
}
