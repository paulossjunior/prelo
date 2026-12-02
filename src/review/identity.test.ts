// Testes da identidade na interface (004, T019; FR-005; contracts/ipc.md "Identidade e
// dono"). O nome é pedido antes do primeiro comentário e pode ser trocado nas preferências; o
// autor de cada ação é sempre decidido pelo núcleo, nunca por esta tela.
import { afterEach, describe, expect, it } from "vitest";
import { fakeCore, settle } from "../testing/fake-core";
import { askDisplayName, ensureDisplayName, mountIdentitySettings } from "./identity";

afterEach(() => {
  document.body.innerHTML = "";
});

function parent() {
  const el = document.createElement("div");
  document.body.append(el);
  return el;
}

const dialog = (root: ParentNode) => root.querySelector<HTMLElement>("[role=dialog]");
const input = (root: ParentNode) => root.querySelector<HTMLInputElement>("input[type=text]");
const button = (root: ParentNode, re: RegExp) =>
  [...root.querySelectorAll<HTMLButtonElement>("button")].find((b) => re.test(b.textContent ?? ""));

function type(field: HTMLInputElement, text: string) {
  field.value = text;
  field.dispatchEvent(new Event("input", { bubbles: true }));
}

describe("askDisplayName", () => {
  it("diálogo acessível com rótulo, foco no campo e o motivo do pedido", () => {
    const p = parent();
    void askDisplayName(p);
    const d = dialog(p)!;
    expect(d.getAttribute("aria-modal")).toBe("true");
    const labelledBy = d.getAttribute("aria-labelledby")!;
    expect(p.querySelector(`#${labelledBy}`)?.textContent).toMatch(/seu nome/i);
    const field = input(p)!;
    expect(field.labels?.[0]?.textContent).toMatch(/nome/i);
    expect(document.activeElement).toBe(field);
    expect(d.textContent).toMatch(/aparece.*coment/i);
  });

  it("devolve o nome digitado (aparado) ao confirmar", async () => {
    const p = parent();
    const result = askDisplayName(p);
    type(input(p)!, "  Ana Souza ");
    button(p, /continuar/i)!.click();
    await expect(result).resolves.toBe("Ana Souza");
    expect(dialog(p)).toBeNull();
  });

  it("Enter confirma; Escape e Cancelar devolvem null", async () => {
    let p = parent();
    let result = askDisplayName(p);
    type(input(p)!, "Ana");
    input(p)!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await expect(result).resolves.toBe("Ana");

    p = parent();
    result = askDisplayName(p);
    dialog(p)!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    await expect(result).resolves.toBeNull();

    p = parent();
    result = askDisplayName(p);
    button(p, /cancelar/i)!.click();
    await expect(result).resolves.toBeNull();
  });

  it("nome com caractere de controle nem chega ao núcleo", () => {
    const p = parent();
    void askDisplayName(p);
    type(input(p)!, "Ana\u0007");
    expect(button(p, /continuar/i)!.disabled).toBe(true);
  });

  it("nome vazio ou longo demais não confirma e explica o limite", async () => {
    const p = parent();
    void askDisplayName(p);
    const ok = button(p, /continuar/i)!;
    type(input(p)!, "   ");
    expect(ok.disabled).toBe(true);
    type(input(p)!, "N".repeat(101));
    expect(ok.disabled).toBe(true);
    expect(p.textContent).toMatch(/100 caracteres/);
    type(input(p)!, "Ana");
    expect(ok.disabled).toBe(false);
  });
});

describe("ensureDisplayName", () => {
  it("com nome já definido não pergunta", async () => {
    const core = fakeCore({
      get_identity: () => ({ displayName: "Ana", owner: null, isOwner: false }),
    });
    const p = parent();
    await expect(ensureDisplayName(core.ipc, p)).resolves.toBe("Ana");
    expect(dialog(p)).toBeNull();
    expect(core.calls("set_display_name")).toEqual([]);
  });

  it("sem nome pergunta, grava no núcleo e devolve o nome gravado", async () => {
    const core = fakeCore({
      get_identity: () => ({ displayName: null, owner: null, isOwner: false }),
      set_display_name: ({ name }) => ({ displayName: String(name).trim() }),
    });
    const p = parent();
    const result = ensureDisplayName(core.ipc, p);
    await settle();
    type(input(p)!, " Bruno ");
    button(p, /continuar/i)!.click();
    await expect(result).resolves.toBe("Bruno");
    expect(core.calls("set_display_name")).toEqual([
      { cmd: "set_display_name", args: { name: "Bruno" } },
    ]);
  });

  it("cancelar não grava e devolve null (o comentário não é criado)", async () => {
    const core = fakeCore({
      get_identity: () => ({ displayName: null, owner: null, isOwner: false }),
    });
    const p = parent();
    const result = ensureDisplayName(core.ipc, p);
    await settle();
    button(p, /cancelar/i)!.click();
    await expect(result).resolves.toBeNull();
    expect(core.calls("set_display_name")).toEqual([]);
  });

  it("nome recusado pelo núcleo mostra o erro e pergunta de novo", async () => {
    let attempts = 0;
    const core = fakeCore({
      get_identity: () => ({ displayName: null, owner: null, isOwner: false }),
      set_display_name: ({ name }) => {
        attempts++;
        if (attempts === 1) throw "invalid_name";
        return { displayName: name };
      },
    });
    const p = parent();
    const result = ensureDisplayName(core.ipc, p);
    await settle();
    // A tela aceita; o núcleo recusa na primeira vez.
    type(input(p)!, "Ana Souza");
    button(p, /continuar/i)!.click();
    await settle();
    expect(p.querySelector("[role=alert]")?.textContent).toMatch(/nome/i);
    expect(dialog(p)).not.toBeNull();
    type(input(p)!, "Ana");
    button(p, /continuar/i)!.click();
    await expect(result).resolves.toBe("Ana");
  });
});

describe("mountIdentitySettings", () => {
  it("mostra o nome atual e grava o novo", async () => {
    const core = fakeCore({
      get_identity: () => ({ displayName: "Ana", owner: "Ana", isOwner: true }),
      set_display_name: ({ name }) => ({ displayName: name }),
    });
    const p = parent();
    await mountIdentitySettings(p, core.ipc);
    const field = input(p)!;
    expect(field.value).toBe("Ana");
    expect(field.labels?.[0]?.textContent).toMatch(/nome/i);
    expect(p.textContent).toMatch(/dono do projeto/i);
    type(field, "Ana S.");
    button(p, /salvar/i)!.click();
    await settle();
    expect(core.calls("set_display_name")).toEqual([
      { cmd: "set_display_name", args: { name: "Ana S." } },
    ]);
    expect(p.querySelector("[role=status]")?.textContent).toMatch(/salvo/i);
  });

  it("erro do núcleo aparece como alerta, sem perder o que foi digitado", async () => {
    const core = fakeCore({
      get_identity: () => ({ displayName: null, owner: null, isOwner: false }),
      set_display_name: () => {
        throw "write_failed";
      },
    });
    const p = parent();
    await mountIdentitySettings(p, core.ipc);
    type(input(p)!, "Ana");
    button(p, /salvar/i)!.click();
    await settle();
    expect(p.querySelector("[role=alert]")?.textContent).toMatch(/gravar/i);
    expect(input(p)!.value).toBe("Ana");
  });

  it("nome entra como texto, nunca como HTML", async () => {
    const core = fakeCore({
      get_identity: () => ({ displayName: "<img src=x onerror=alert(1)>", owner: null, isOwner: false }),
    });
    const p = parent();
    await mountIdentitySettings(p, core.ipc);
    expect(p.querySelector("img")).toBeNull();
    expect(input(p)!.value).toBe("<img src=x onerror=alert(1)>");
  });
});
