// Confirmação explícita antes de ações que não se desfazem (004; Princípio V, FR-018, FR-019,
// FR-027). Resolve `true` só com o botão de confirmar; "Cancelar" e Escape resolvem `false`.
// Texto sempre como `textContent`.

export interface ConfirmOptions {
  title: string;
  body: string;
  confirmLabel: string;
  /** Ação destrutiva: o botão de confirmar ganha o estilo de perigo. */
  danger?: boolean;
}

let seq = 0;

export function confirmAction(parent: HTMLElement, opts: ConfirmOptions): Promise<boolean> {
  return new Promise((resolve) => {
    const doc = parent.ownerDocument;
    const backdrop = doc.createElement("div");
    backdrop.className = "ws-backdrop";
    const dialog = doc.createElement("div");
    dialog.className = "ws-modal";
    dialog.setAttribute("role", "alertdialog");
    dialog.setAttribute("aria-modal", "true");
    const title = doc.createElement("h2");
    title.id = `ws-confirm-${++seq}`;
    title.textContent = opts.title;
    dialog.setAttribute("aria-labelledby", title.id);
    const body = doc.createElement("p");
    body.textContent = opts.body;
    const actions = doc.createElement("div");
    actions.className = "ws-modal-actions";
    const ok = doc.createElement("button");
    ok.type = "button";
    ok.className = opts.danger ? "btn primary danger" : "btn primary";
    ok.textContent = opts.confirmLabel;
    const cancel = doc.createElement("button");
    cancel.type = "button";
    cancel.className = "btn";
    cancel.textContent = "Cancelar";
    actions.append(cancel, ok);
    dialog.append(title, body, actions);
    backdrop.append(dialog);

    const close = (value: boolean) => {
      backdrop.remove();
      resolve(value);
    };
    ok.addEventListener("click", () => close(true));
    cancel.addEventListener("click", () => close(false));
    dialog.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        close(false);
      }
    });
    parent.append(backdrop);
    // Foco começa em "Cancelar": Enter sem querer não exclui nada.
    cancel.focus();
  });
}
