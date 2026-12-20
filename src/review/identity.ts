// Identidade na interface (004, T019; FR-005; research.md R6). O nome de exibição é pedido
// antes do primeiro comentário e pode ser trocado nas preferências. Esta tela só pede e
// mostra: quem grava e quem decide o autor de cada ação é o núcleo (`set_display_name`,
// `get_identity`). Diálogo na própria página: `prompt`/`alert` são recusados na webview.
import { toIpcError, type Ipc } from "../ipc";

/** Limite do nome (data-model.md, Settings.displayName). */
export const MAX_NAME_CHARS = 100;

type IdentityIpc = Pick<Ipc, "getIdentity" | "setDisplayName">;

let seq = 0;
const uid = (prefix: string) => `${prefix}-${++seq}-${Math.random().toString(36).slice(2, 8)}`;

/** Nome aparado e válido, ou `null`. */
export function cleanName(raw: string): string | null {
  const name = raw.trim();
  const chars = [...name].length;
  // Sem caracteres de controle (o núcleo também recusa).
  // eslint-disable-next-line no-control-regex
  if (chars === 0 || chars > MAX_NAME_CHARS || /[\u0000-\u001f\u007f-\u009f]/.test(name)) return null;
  return name;
}

function nameField(labelText: string, value = "") {
  const id = uid("ws-name");
  const label = document.createElement("label");
  label.htmlFor = id;
  label.textContent = labelText;
  const input = document.createElement("input");
  input.type = "text";
  input.id = id;
  input.autocomplete = "name";
  input.spellcheck = false;
  input.value = value;
  const hint = document.createElement("p");
  hint.className = "ws-field-hint";
  hint.id = uid("ws-name-hint");
  hint.textContent = `De 1 a ${MAX_NAME_CHARS} caracteres.`;
  input.setAttribute("aria-describedby", hint.id);
  return { label, input, hint };
}

function alertBox() {
  const box = document.createElement("p");
  box.className = "ws-field-error";
  box.setAttribute("role", "alert");
  box.hidden = true;
  return {
    box,
    show(text: string) {
      box.textContent = text;
      box.hidden = false;
    },
    clear() {
      box.textContent = "";
      box.hidden = true;
    },
  };
}

/**
 * Pede o nome num diálogo. `submit` recebe o nome válido e devolve uma mensagem de erro para
 * mostrar (e pedir de novo) ou `null` para fechar. Resolve com o nome aceito, ou `null` se a
 * pessoa cancelou.
 */
export function askDisplayName(
  parent: HTMLElement,
  submit: (name: string) => Promise<string | null> = async () => null,
): Promise<string | null> {
  return new Promise((resolve) => {
    const backdrop = document.createElement("div");
    backdrop.className = "ws-backdrop";
    const dialog = document.createElement("div");
    dialog.className = "ws-modal";
    dialog.setAttribute("role", "dialog");
    dialog.setAttribute("aria-modal", "true");
    const title = document.createElement("h2");
    title.id = uid("ws-identity");
    title.textContent = "Qual é o seu nome?";
    dialog.setAttribute("aria-labelledby", title.id);
    const why = document.createElement("p");
    why.textContent =
      "Ele aparece nos seus comentários para os coautores. Você pode trocá-lo depois nas preferências.";
    const { label, input, hint } = nameField("Nome");
    const error = alertBox();

    const actions = document.createElement("div");
    actions.className = "ws-modal-actions";
    const ok = document.createElement("button");
    ok.type = "button";
    ok.className = "btn primary";
    ok.textContent = "Continuar";
    const cancel = document.createElement("button");
    cancel.type = "button";
    cancel.className = "btn";
    cancel.textContent = "Cancelar";
    actions.append(ok, cancel);

    let busy = false;
    const refresh = () => {
      ok.disabled = busy || cleanName(input.value) === null;
    };
    const close = (value: string | null) => {
      backdrop.remove();
      resolve(value);
    };
    const confirm = async () => {
      const name = cleanName(input.value);
      if (name === null || busy) return;
      busy = true;
      refresh();
      error.clear();
      const problem = await submit(name);
      busy = false;
      refresh();
      if (problem === null) {
        close(name);
      } else {
        error.show(problem);
        input.focus();
      }
    };

    input.addEventListener("input", refresh);
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        void confirm();
      }
    });
    dialog.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        close(null);
      }
    });
    ok.addEventListener("click", () => void confirm());
    cancel.addEventListener("click", () => close(null));

    dialog.append(title, why, label, input, hint, error.box, actions);
    backdrop.append(dialog);
    parent.append(backdrop);
    refresh();
    input.focus();
  });
}

/** Mensagem para recusa do núcleo ao gravar o nome. */
function nameProblem(err: unknown): string {
  const e = toIpcError(err);
  if (e.code === "invalid_name") {
    return `Nome inválido: use de 1 a ${MAX_NAME_CHARS} caracteres, sem caracteres especiais de controle.`;
  }
  return e.message;
}

/**
 * Nome de exibição para comentar: o atual, ou pedido agora e gravado pelo núcleo. `null` se a
 * pessoa cancelou (nenhum comentário deve ser criado).
 */
export async function ensureDisplayName(ipc: IdentityIpc, parent: HTMLElement): Promise<string | null> {
  const identity = await ipc.getIdentity();
  if (identity.displayName) return identity.displayName;
  let saved: string | null = null;
  const accepted = await askDisplayName(parent, async (name) => {
    try {
      saved = (await ipc.setDisplayName(name)).displayName;
      return null;
    } catch (err) {
      return nameProblem(err);
    }
  });
  return accepted === null ? null : (saved ?? accepted);
}

/** Seção "Seu nome" das preferências. */
export async function mountIdentitySettings(container: HTMLElement, ipc: IdentityIpc): Promise<void> {
  const identity = await ipc.getIdentity();
  const section = document.createElement("section");
  section.className = "ws-settings-section";
  const heading = document.createElement("h3");
  heading.id = uid("ws-settings-identity");
  heading.textContent = "Seu nome nos comentários";
  section.setAttribute("aria-labelledby", heading.id);

  const { label, input, hint } = nameField("Nome", identity.displayName ?? "");
  const owner = document.createElement("p");
  owner.className = "ws-field-hint";
  owner.textContent = identity.owner
    ? identity.isOwner
      ? "Você é o dono do projeto aberto."
      : `Dono do projeto: ${identity.owner}.`
    : "O projeto aberto não tem dono registrado.";

  const save = document.createElement("button");
  save.type = "button";
  save.className = "btn primary";
  save.textContent = "Salvar";
  const status = document.createElement("p");
  status.setAttribute("role", "status");
  status.className = "ws-field-hint";
  const error = alertBox();

  const refresh = () => {
    save.disabled = cleanName(input.value) === null;
  };
  input.addEventListener("input", () => {
    status.textContent = "";
    refresh();
  });
  save.addEventListener("click", async () => {
    const name = cleanName(input.value);
    if (name === null) return;
    error.clear();
    save.disabled = true;
    try {
      const r = await ipc.setDisplayName(name);
      input.value = r.displayName;
      status.textContent = "Nome salvo.";
    } catch (err) {
      error.show(nameProblem(err));
    } finally {
      refresh();
    }
  });

  section.append(heading, label, input, hint, owner, save, status, error.box);
  container.append(section);
  refresh();
}
