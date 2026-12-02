// Testes da caixa de mensagem (004, T026; FR-004, FR-021, FR-023): `@` sugere `known_names`;
// a menção escolhida vira `@{nome}` e aparece destacada; vazio ou só espaços não envia; acima
// de 10.000 caracteres mostra aviso e não corta; erro do núcleo (ex.: `write_failed`) mantém
// o texto na caixa; sucesso limpa a caixa.
import { CompletionContext, type CompletionResult } from "@codemirror/autocomplete";
import { EditorState } from "@codemirror/state";
import { afterEach, describe, expect, it, vi } from "vitest";
import { IpcError } from "../ipc";
import { MAX_BODY_CHARS, mentionSource, mountComposer, type ComposerHandle } from "./composer";

let handles: ComposerHandle[] = [];

function mount(submit = vi.fn(async (_body: string) => {})) {
  const parent = document.createElement("div");
  document.body.append(parent);
  const handle = mountComposer(parent, {
    label: "Comentário",
    knownNames: async () => ["Ana", "Bruno", "Zé Maria"],
    submit,
  });
  handles.push(handle);
  return { handle, submit, parent };
}

function type(handle: ComposerHandle, text: string) {
  handle.view.dispatch({
    changes: { from: 0, to: handle.view.state.doc.length, insert: text },
    selection: { anchor: text.length },
  });
}

const send = (parent: HTMLElement) => parent.querySelector<HTMLButtonElement>(".review-composer-send");

async function complete(doc: string, pos = doc.length): Promise<CompletionResult | null> {
  const state = EditorState.create({ doc });
  const source = mentionSource(async () => ["Ana", "Bruno", "Zé Maria"]);
  return source(new CompletionContext(state, pos, false));
}

afterEach(() => {
  for (const h of handles) h.destroy();
  handles = [];
  document.body.replaceChildren();
});

describe("sugestão de menção", () => {
  it("@ sugere os nomes conhecidos e grava @{nome}", async () => {
    const result = await complete("Oi @Br");
    expect(result?.from).toBe(3);
    expect(result?.options.map((o) => o.label)).toEqual(["@Ana", "@Bruno", "@Zé Maria"]);
    const bruno = result?.options.find((o) => o.label === "@Bruno");
    expect(bruno?.apply).toBe("@{Bruno}");
  });

  it("logo depois do @ já sugere", async () => {
    const result = await complete("Oi @");
    expect(result?.from).toBe(3);
    expect(result?.options).toHaveLength(3);
  });

  it("sem @, em e-mail ou depois de menção pronta não sugere", async () => {
    expect(await complete("Oi Bruno")).toBeNull();
    expect(await complete("ana@exemplo")).toBeNull();
    expect(await complete("@{Ana} ok")).toBeNull();
  });
});

describe("caixa de mensagem", () => {
  it("menção @{nome} aparece destacada", () => {
    const { handle } = mount();
    type(handle, "Oi @{Ana}, veja.");
    const mention = handle.view.contentDOM.querySelector(".cm-mention");
    expect(mention?.textContent).toBe("@{Ana}");
  });

  it("vazio ou só espaços não envia", async () => {
    const { handle, submit, parent } = mount();
    expect(send(parent)?.disabled).toBe(true);
    type(handle, "   \n ");
    expect(send(parent)?.disabled).toBe(true);
    send(parent)?.click();
    await handle.submitting();
    expect(submit).not.toHaveBeenCalled();
  });

  it("acima de 10.000 caracteres avisa e não corta", async () => {
    const { handle, submit, parent } = mount();
    const long = "a".repeat(MAX_BODY_CHARS + 1);
    type(handle, long);
    expect(handle.value()).toBe(long);
    expect(send(parent)?.disabled).toBe(true);
    expect(parent.querySelector('[role="status"]')?.textContent).toContain("10.000");
    send(parent)?.click();
    await handle.submitting();
    expect(submit).not.toHaveBeenCalled();
    type(handle, "a".repeat(MAX_BODY_CHARS));
    expect(send(parent)?.disabled).toBe(false);
  });

  it("enviar chama submit e limpa a caixa", async () => {
    const { handle, submit, parent } = mount();
    type(handle, "Fonte?");
    send(parent)?.click();
    await handle.submitting();
    expect(submit).toHaveBeenCalledWith("Fonte?");
    expect(handle.value()).toBe("");
  });

  it("Ctrl+Enter (ou ⌘+Enter no macOS) envia", async () => {
    const { handle, submit } = mount();
    type(handle, "Fonte?");
    handle.view.contentDOM.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", ctrlKey: true, bubbles: true }),
    );
    await handle.submitting();
    expect(submit).toHaveBeenCalledWith("Fonte?");
  });

  it("erro do núcleo mantém o texto e mostra a mensagem", async () => {
    const submit = vi.fn(async () => {
      throw new IpcError("write_failed");
    });
    const { handle, parent } = mount(submit);
    type(handle, "Texto importante");
    send(parent)?.click();
    await handle.submitting();
    expect(handle.value()).toBe("Texto importante");
    expect(parent.querySelector('[role="alert"]')?.textContent).toContain("Não foi possível gravar");
    expect(send(parent)?.disabled).toBe(false);
  });

  it("não envia duas vezes enquanto espera o núcleo", async () => {
    let release = () => {};
    const submit = vi.fn(() => new Promise<void>((r) => (release = r)));
    const { handle, parent } = mount(submit);
    type(handle, "Uma vez");
    send(parent)?.click();
    expect(send(parent)?.disabled).toBe(true);
    send(parent)?.click();
    release();
    await handle.submitting();
    expect(submit).toHaveBeenCalledTimes(1);
  });
});
