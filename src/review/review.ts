// Comentários na área de trabalho (004, T030/T031; FR-001, FR-005, FR-010 a FR-012): liga o
// canal `ReviewUpdate` às marcas do editor e ao painel, a ação "Comentar" (botão no cabeçalho do
// editor e ⌘⌥M / Ctrl+Alt+M), o pedido do nome antes do primeiro comentário, os avisos na barra
// de status e as preferências ("Seu nome nos comentários").
//
// O app não tem menu nativo: "Comentar" fica no cabeçalho do editor, ao lado de "Revisão", e o
// menu "Revisão" da barra superior reúne as mesmas ações num lugar fixo da janela (menu.ts).
import { StateEffect } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import type { EditorHandle } from "../editor/editor";
import { errorMessage, IpcError, toIpcError, type Ipc, type Thread, type ReviewUpdate } from "../ipc";
import { mountComposer, type ComposerHandle } from "./composer";
import { ensureDisplayName, mountIdentitySettings } from "./identity";
import { mountReviewMenu } from "./menu";
import { mountReviewPanel } from "./panel";

export interface ReviewOptions {
  ipc: Ipc;
  /** Onde abrir os diálogos (nome, preferências). */
  dialogParent: HTMLElement;
  editor: () => EditorHandle | null;
  openFile: (path: string) => Promise<void>;
  notify: (text: string | null) => void;
  /** "Exportar PDF com comentários…" no menu "Revisão" (US5). */
  exportWithComments?: { can: () => boolean; run: () => void };
}

export interface ReviewHandle {
  /** "Revisão (n)": mostra ou esconde o painel. */
  readonly toggle: HTMLButtonElement;
  /** "Comentar": ativo com trecho selecionado num `.typ`. */
  readonly commentButton: HTMLButtonElement;
  /** Menu "Revisão" da barra superior. */
  readonly menu: HTMLElement;
  /** "Preferências" da barra superior. */
  readonly settingsButton: HTMLButtonElement;
  /** Coluna do painel, ao lado do editor. */
  readonly aside: HTMLElement;
  /** Avisos de `ReviewUpdate.warnings`, para a barra de status. */
  readonly warnings: HTMLElement;
  onUpdate(update: ReviewUpdate): void;
  /** Editor novo montado: recebe as marcas atuais e passa a habilitar "Comentar". */
  attachEditor(editor: EditorHandle): void;
  /** Clique numa marca do editor. */
  selectThread(threadId: string): void;
  comment(): Promise<void>;
  /** Troca de projeto: sem marcas, painel vazio, sem avisos. */
  reset(): void;
  destroy(): void;
}

const isTypst = (path: string) => /\.typ$/i.test(path);

function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string, text?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

export function mountReview(opts: ReviewOptions): ReviewHandle {
  const { ipc } = opts;

  const toggle = el("button", "btn sm ws-review-toggle");
  toggle.type = "button";
  toggle.setAttribute("aria-pressed", "false");
  toggle.title = "Mostrar ou esconder o painel de revisão";
  const toggleCount = el("span", "review-count", "0");
  toggle.append("Revisão ", toggleCount);

  const commentButton = el("button", "btn sm ws-comment", "Comentar");
  commentButton.type = "button";
  commentButton.title = "Comentar o trecho selecionado (⌘⌥M / Ctrl+Alt+M)";
  commentButton.disabled = true;

  const settingsButton = el("button", "btn", "Preferências");
  settingsButton.type = "button";

  const aside = el("aside", "ws-review");
  aside.setAttribute("aria-label", "Comentários");
  aside.hidden = true;
  const draftSlot = el("div", "ws-review-draft-slot");
  aside.append(draftSlot);

  const warnings = el("span", "ws-review-warn");
  warnings.setAttribute("role", "status");
  warnings.hidden = true;

  let last: ReviewUpdate | null = null;
  let draft: ComposerHandle | null = null;
  let active: string | null = null;

  const panel = mountReviewPanel(aside, {
    ipc,
    onOpenThread: (thread) => void openThread(thread),
    onSent: () => opts.editor()?.view.focus(),
    dialogParent: opts.dialogParent,
    selection: () => {
      const editor = opts.editor();
      if (!editor || !isTypst(editor.path)) return null;
      return { path: editor.path, ...editor.selection() };
    },
  });

  function show(visible: boolean) {
    aside.hidden = !visible;
    toggle.setAttribute("aria-pressed", String(visible));
    if (visible) void panel.refresh();
  }

  const menu = mountReviewMenu(document, {
    shown: () => aside.hidden !== true,
    show,
    showTab: (status) => {
      // Sem `show(true)`: a aba nova já relê a lista, não precisa reler a anterior.
      aside.hidden = false;
      toggle.setAttribute("aria-pressed", "true");
      void panel.showTab(status);
    },
    canComment: () => {
      refreshCommentButton();
      return !commentButton.disabled;
    },
    comment: () => void comment(),
    exportWithComments: opts.exportWithComments,
  });

  function setActive(threadId: string | null) {
    active = threadId;
    panel.highlight(threadId);
    opts.editor()?.setActiveThread(threadId);
  }

  function refreshCommentButton() {
    const editor = opts.editor();
    const sel = editor?.selection();
    commentButton.disabled = !editor || !isTypst(editor.path) || !sel || sel.from === sel.to;
  }

  function closeDraft() {
    draft?.destroy();
    draft = null;
    draftSlot.replaceChildren();
  }

  async function openThread(thread: Thread) {
    let range = thread.range;
    if (opts.editor()?.path !== thread.path) {
      await opts.openFile(thread.path);
      // O trecho só resolve com o arquivo aberto no núcleo: pede a conversa de novo.
      try {
        const fresh = (await ipc.listThreads(thread.status)).find((t) => t.id === thread.id);
        range = fresh?.range ?? null;
      } catch (err) {
        opts.notify(toIpcError(err).message);
      }
    }
    const editor = opts.editor();
    if (editor?.path !== thread.path) return;
    if (range) editor.select(range.from, range.to);
    setActive(thread.id);
  }

  async function comment() {
    const editor = opts.editor();
    if (!editor || !isTypst(editor.path)) return;
    const selected = editor.selection();
    if (selected.from === selected.to) {
      opts.notify(errorMessage("empty_selection"));
      return;
    }
    let name: string | null;
    try {
      name = await ensureDisplayName(ipc, opts.dialogParent);
    } catch (err) {
      opts.notify(toIpcError(err).message);
      return;
    }
    if (!name) return;
    const path = editor.path;
    closeDraft();
    show(true);
    const box = el("div", "review-draft review-card");
    const quote = el("p", "review-quote", editor.view.state.sliceDoc(selected.from, selected.to).slice(0, 500));
    const cancel = el("button", "btn sm", "Cancelar");
    cancel.type = "button";
    cancel.addEventListener("click", closeDraft);
    box.append(el("h4", undefined, "Novo comentário"), quote);
    draftSlot.append(box);
    draft = mountComposer(box, {
      label: "Comentário",
      sendLabel: "Comentar",
      knownNames: () => ipc.knownNames(),
      submit: async (body) => {
        const current = opts.editor();
        if (current?.path !== path) throw new IpcError("not_found");
        // A seleção acompanha as edições no CodeMirror; o núcleo precisa delas antes.
        await current.flush();
        const now = current.selection();
        const range = now.from < now.to ? now : selected;
        const thread = await ipc.createThread(path, range.from, range.to, body);
        closeDraft();
        opts.editor()?.view.focus();
        await panel.refresh();
        setActive(thread.id);
      },
    });
    box.append(cancel);
    draft.focus();
  }

  async function openSettings() {
    const backdrop = el("div", "ws-backdrop");
    const dialog = el("div", "ws-modal");
    dialog.setAttribute("role", "dialog");
    dialog.setAttribute("aria-modal", "true");
    dialog.setAttribute("aria-label", "Preferências");
    dialog.append(el("h2", undefined, "Preferências"));
    const actions = el("div", "ws-modal-actions");
    const close = el("button", "btn", "Fechar");
    close.type = "button";
    close.addEventListener("click", () => {
      backdrop.remove();
      // O nome pode ter mudado: as permissões (`can.delete`, dono) dos cartões também.
      void panel.refresh();
    });
    backdrop.append(dialog);
    opts.dialogParent.append(backdrop);
    try {
      await mountIdentitySettings(dialog, ipc);
    } catch (err) {
      dialog.append(el("p", "ws-field-error", toIpcError(err).message));
    }
    actions.append(close);
    dialog.append(actions);
  }

  function onKey(event: KeyboardEvent) {
    if ((event.ctrlKey || event.metaKey) && event.altKey && event.code === "KeyM") {
      event.preventDefault();
      void comment();
    }
  }
  opts.dialogParent.addEventListener("keydown", onKey);
  toggle.addEventListener("click", () => show(aside.hidden === true));
  commentButton.addEventListener("click", () => void comment());
  settingsButton.addEventListener("click", () => void openSettings());

  return {
    toggle,
    menu: menu.element,
    commentButton,
    settingsButton,
    aside,
    warnings,
    onUpdate(update) {
      last = update;
      opts.editor()?.setReviewRanges(update.ranges);
      toggleCount.textContent = String(update.open);
      panel.setCounts(update.open, update.resolved);
      menu.setCounts(update.open, update.resolved);
      warnings.textContent = update.warnings.map((w) => w.message).join(" · ");
      warnings.hidden = update.warnings.length === 0;
      if (update.reason !== "anchors_moved") void panel.refresh();
    },
    attachEditor(editor) {
      if (last) editor.setReviewRanges(last.ranges);
      if (active) editor.setActiveThread(active);
      editor.view.dispatch({
        effects: StateEffect.appendConfig.of(
          EditorView.updateListener.of((u) => {
            if (u.selectionSet || u.docChanged) refreshCommentButton();
          }),
        ),
      });
      refreshCommentButton();
    },
    selectThread(threadId) {
      show(true);
      setActive(threadId);
    },
    comment,
    reset() {
      last = null;
      active = null;
      closeDraft();
      panel.clear();
      toggleCount.textContent = "0";
      menu.setCounts(0, 0);
      warnings.textContent = "";
      warnings.hidden = true;
      refreshCommentButton();
    },
    destroy() {
      opts.dialogParent.removeEventListener("keydown", onKey);
      closeDraft();
      menu.destroy();
      panel.destroy();
    },
  };
}
