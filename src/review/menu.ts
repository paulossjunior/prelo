// Menu "Revisão" na barra superior (004): o painel de comentários começa escondido e o botão
// "Revisão" do cabeçalho do editor passava despercebido. O menu reúne, num lugar fixo da
// janela, mostrar/esconder o painel, comentar a seleção e ir direto às conversas abertas ou
// resolvidas. Padrão "menu button" da WAI-ARIA: Enter/Espaço/clique abre, o foco vai à
// primeira opção, setas andam, Escape fecha e devolve o foco ao botão; clique fora fecha.
import type { ThreadStatus } from "../ipc";

export interface ReviewMenuOptions {
  /** O painel está visível agora? */
  shown: () => boolean;
  /** Mostra (`true`) ou esconde o painel. */
  show: (visible: boolean) => void;
  /** Mostra o painel na aba pedida. */
  showTab: (status: ThreadStatus) => void;
  /** Há trecho selecionado num `.typ`? */
  canComment: () => boolean;
  comment: () => void;
  /** "Exportar PDF com comentários…" (US5): pode agora? e a ação. Sem isso, o item não aparece. */
  exportWithComments?: { can: () => boolean; run: () => void };
}

export interface ReviewMenuHandle {
  /** Botão e lista, para pôr na barra superior. */
  readonly element: HTMLElement;
  /** Contagens de `ReviewUpdate`, mostradas nas opções. */
  setCounts(open: number, resolved: number): void;
  close(): void;
  destroy(): void;
}

let seq = 0;

export function mountReviewMenu(doc: Document, opts: ReviewMenuOptions): ReviewMenuHandle {
  const id = `ws-review-menu-${++seq}`;
  const element = doc.createElement("div");
  element.className = "ws-menu";

  const button = doc.createElement("button");
  button.type = "button";
  button.className = "btn ws-review-menu";
  button.id = `${id}-button`;
  button.setAttribute("aria-haspopup", "menu");
  button.setAttribute("aria-expanded", "false");
  button.setAttribute("aria-controls", id);
  button.textContent = "Revisão ▾";

  const list = doc.createElement("div");
  list.className = "ws-menu-list ws-review-menu-list";
  list.id = id;
  list.setAttribute("role", "menu");
  list.setAttribute("aria-labelledby", button.id);
  list.hidden = true;

  function option(role: "menuitem" | "menuitemcheckbox", label: string, hint?: string) {
    const b = doc.createElement("button");
    b.type = "button";
    b.className = "ws-menu-item";
    b.setAttribute("role", role);
    b.tabIndex = -1;
    const text = doc.createElement("span");
    text.textContent = label;
    b.append(text);
    if (hint) {
      const k = doc.createElement("kbd");
      k.className = "ws-menu-hint";
      k.textContent = hint;
      b.append(k);
    }
    list.append(b);
    return { b, text };
  }

  const toggle = option("menuitemcheckbox", "Mostrar comentários");
  const comment = option("menuitem", "Comentar seleção", "Ctrl+Alt+M");
  const separator = doc.createElement("div");
  separator.setAttribute("role", "separator");
  separator.className = "ws-menu-sep";
  list.append(separator);
  const openItem = option("menuitem", "Conversas abertas (0)");
  const resolvedItem = option("menuitem", "Conversas resolvidas (0)");
  let exportItem: { b: HTMLButtonElement } | null = null;
  if (opts.exportWithComments) {
    const sep = doc.createElement("div");
    sep.setAttribute("role", "separator");
    sep.className = "ws-menu-sep";
    list.append(sep);
    exportItem = option("menuitem", "Exportar PDF com comentários…");
  }
  element.append(button, list);

  const items = () => [...list.querySelectorAll<HTMLButtonElement>("[role^='menuitem']")].filter((b) => !b.disabled);

  function open() {
    toggle.b.setAttribute("aria-checked", String(opts.shown()));
    comment.b.disabled = !opts.canComment();
    if (exportItem) exportItem.b.disabled = !opts.exportWithComments!.can();
    list.hidden = false;
    button.setAttribute("aria-expanded", "true");
    doc.addEventListener("mousedown", onOutside, true);
    items()[0]?.focus();
  }

  function close(returnFocus = false) {
    if (list.hidden) return;
    list.hidden = true;
    button.setAttribute("aria-expanded", "false");
    doc.removeEventListener("mousedown", onOutside, true);
    if (returnFocus) button.focus();
  }

  function onOutside(event: MouseEvent) {
    if (!element.contains(event.target as Node)) close();
  }

  function choose(action: () => void) {
    close();
    action();
  }

  button.addEventListener("click", () => (list.hidden ? open() : close()));
  toggle.b.addEventListener("click", () => choose(() => opts.show(!opts.shown())));
  comment.b.addEventListener("click", () => choose(opts.comment));
  openItem.b.addEventListener("click", () => choose(() => opts.showTab("open")));
  resolvedItem.b.addEventListener("click", () => choose(() => opts.showTab("resolved")));
  exportItem?.b.addEventListener("click", () => choose(() => opts.exportWithComments!.run()));

  list.addEventListener("keydown", (event) => {
    const all = items();
    const at = all.indexOf(doc.activeElement as HTMLButtonElement);
    let next: number | null = null;
    if (event.key === "ArrowDown") next = (at + 1) % all.length;
    else if (event.key === "ArrowUp") next = (at - 1 + all.length) % all.length;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = all.length - 1;
    else if (event.key === "Escape") {
      event.preventDefault();
      close(true);
      return;
    } else if (event.key === "Tab") {
      close();
      return;
    }
    if (next !== null) {
      event.preventDefault();
      all[next]?.focus();
    }
  });

  return {
    element,
    setCounts(openCount, resolved) {
      openItem.text.textContent = `Conversas abertas (${openCount})`;
      resolvedItem.text.textContent = `Conversas resolvidas (${resolved})`;
    },
    close: () => close(),
    destroy() {
      close();
      element.remove();
    },
  };
}
