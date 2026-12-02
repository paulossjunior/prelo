// Painel de revisão (004, T029; FR-011, FR-012, FR-014, FR-009): aba "Abertos" com as
// conversas na ordem do documento (a ordem vem do núcleo, `list_threads`), um cartão por
// conversa com o trecho citado e as mensagens, e "Responder" em cada cartão.
//
// Todo texto vindo de `review.json` (trecho, autor, mensagem) entra como `textContent`; nada é
// interpretado como HTML (FR-014). Menção gravada (`@{nome}` com o nome em `mentions`) aparece
// destacada como `@nome`.
import { toIpcError, type Ipc, type Thread, type ThreadMessage, type ThreadStatus } from "../ipc";
import { mountComposer, type ComposerHandle } from "./composer";

export interface ReviewPanelOptions {
  ipc: Pick<Ipc, "listThreads" | "reply" | "knownNames" | "setThreadStatus">;
  /** Clique no cartão: abrir o arquivo e selecionar o trecho (FR-012). */
  onOpenThread: (thread: Thread) => void;
}

export interface ReviewPanelHandle {
  readonly element: HTMLElement;
  /** Relê as conversas abertas do núcleo e redesenha. */
  refresh(): Promise<void>;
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

  const tabs = doc.createElement("div");
  tabs.setAttribute("role", "tablist");
  tabs.className = "review-tabs";
  function makeTab(label: string, status: ThreadStatus) {
    const button = doc.createElement("button");
    button.type = "button";
    button.className = "review-tab";
    button.setAttribute("role", "tab");
    button.setAttribute("aria-selected", String(status === "open"));
    const count = doc.createElement("span");
    count.className = "review-count";
    count.textContent = "0";
    button.append(doc.createTextNode(`${label} `), count);
    button.addEventListener("click", () => {
      if (current === status) return;
      current = status;
      openTab.button.setAttribute("aria-selected", String(status === "open"));
      resolvedTab.button.setAttribute("aria-selected", String(status === "resolved"));
      list.replaceChildren();
      clearComposers();
      void refresh();
    });
    tabs.append(button);
    return { button, count };
  }
  let current: ThreadStatus = "open";
  const openTab = makeTab("Abertos", "open");
  const resolvedTab = makeTab("Resolvidos", "resolved");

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

  element.append(tabs, alert, empty, list);
  container.append(element);

  let active: string | null = null;
  let generation = 0;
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
    replyButton.addEventListener("click", () => {
      actions.hidden = true;
      const composer = mountComposer(slot, {
        label: `Resposta à conversa sobre “${thread.quote.slice(0, 60)}”`,
        placeholder: "Responder… use @ para mencionar",
        sendLabel: "Responder",
        knownNames: () => opts.ipc.knownNames(),
        submit: async (text) => {
          await opts.ipc.reply(thread.id, text);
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

  async function refresh(): Promise<void> {
    const mine = ++generation;
    try {
      const threads = await opts.ipc.listThreads(current);
      if (mine !== generation) return;
      alert.hidden = true;
      render(threads);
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
    highlight,
    setCounts(open, resolved) {
      openTab.count.textContent = String(open);
      resolvedTab.count.textContent = String(resolved);
    },
    clear() {
      generation++;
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
