// T032/T037 (004, US1 e US2): no app de verdade, com a fixture `artigo-basico`, selecionar um
// trecho, comentar (o nome é pedido antes do primeiro comentário), responder com menção, editar
// antes do trecho e conferir que a marca continua sobre o mesmo texto; depois resolver (a marca
// some e a conversa vai para "Resolvidos") e reabrir (a marca volta). O build de teste grava o nome
// numa pasta temporária, não nas preferências reais (src-tauri/src/self_test.rs).
import { $, $$, browser, expect } from "@wdio/globals";

/** Os 7 primeiros caracteres do `main.typ` da fixture. */
const QUOTE = "#import";

async function typeInto(selector: string, text: string) {
  await $(selector).click();
  await browser.keys(text);
}

async function markText(): Promise<string> {
  const marks = await $$(".ws-editor .cm-review-mark");
  const parts: string[] = [];
  for (const m of marks) parts.push(await m.getText());
  return parts.join("");
}

describe("comentários (004, US1)", () => {
  it("abre a fixture", async () => {
    await expect($("button.pt-file[data-path='main.typ']")).toHaveAttribute("aria-current", "true", {
      wait: 10_000,
    });
    await expect($(".ws-editor .cm-content")).toHaveText(expect.stringContaining("Artigo básico"), {
      wait: 10_000,
    });
  });

  it("selecionar e comentar: pede o nome, marca o trecho e mostra a conversa", async () => {
    await $(".ws-editor .cm-content").click();
    await browser.keys(["Control", "Home"]);
    for (let i = 0; i < QUOTE.length; i++) await browser.keys(["Shift", "ArrowRight"]);
    await expect($(".ws-comment")).toBeEnabled({ wait: 5_000 });
    await $(".ws-comment").click();

    const dialog = $("[role='dialog'][aria-labelledby^='ws-identity']");
    await dialog.waitForDisplayed({ timeout: 5_000 });
    await dialog.$("input").setValue("Ana");
    await dialog.$("button=Continuar").click();

    await $(".review-draft .cm-content").waitForDisplayed({ timeout: 5_000 });
    await expect($(".review-draft .review-quote")).toHaveText(QUOTE);
    await typeInto(".review-draft .cm-content", "Fonte?");
    await $(".review-draft .review-composer-send").click();

    await $(".review-card .review-body").waitForDisplayed({ timeout: 10_000 });
    await expect($(".review-card .review-body")).toHaveText("Fonte?");
    await expect($(".review-card .review-author")).toHaveText("Ana");
    await browser.waitUntil(async () => (await markText()) === QUOTE, {
      timeout: 10_000,
      timeoutMsg: "o trecho comentado não ficou marcado",
    });
    await expect($(".ws-review-toggle .review-count")).toHaveText("1");
  });

  it("responder com menção: a resposta aparece abaixo, com a menção destacada", async () => {
    await $(".review-card .review-reply-open").click();
    await typeInto(".review-card .review-composer .cm-content", "@An");
    const option = $(".cm-tooltip-autocomplete").$("li*=@Ana");
    await option.waitForExist({ timeout: 5_000 });
    // A primeira sugestão já vem selecionada; Enter escolhe, como no teclado.
    await expect(option).toHaveAttribute("aria-selected", "true");
    await browser.keys("Enter");
    await browser.keys(" confere?");
    await $(".review-card .review-composer-send").click();

    await browser.waitUntil(async () => (await $$(".review-card .review-message")).length === 2, {
      timeout: 10_000,
      timeoutMsg: "a resposta não apareceu na conversa",
    });
    await expect($(".review-card .review-mention")).toHaveText("@Ana");
  });

  it("editar antes do trecho: a marca continua sobre o mesmo texto", async () => {
    await $(".ws-editor .cm-content").click();
    await browser.keys(["Control", "Home"]);
    await browser.keys("// nota do e2e\n");
    // Primeiro o mapeamento local; depois o `anchors_moved` do núcleo, que não pode desfazê-lo.
    await browser.waitUntil(async () => (await markText()) === QUOTE, { timeout: 5_000 });
    await browser.pause(1_500);
    expect(await markText()).toBe(QUOTE);
  });

  it("resolver: a marca some e a conversa vai para Resolvidos, com quem resolveu", async () => {
    await $(".review-card .review-resolve").click();
    await browser.waitUntil(async () => (await $$(".ws-editor .cm-review-mark")).length === 0, {
      timeout: 10_000,
      timeoutMsg: "a marca continuou no editor depois de resolver",
    });
    await browser.waitUntil(async () => (await $$(".review-card")).length === 0, { timeout: 10_000 });
    await $("button.review-tab*=Resolvidos").click();
    await $(".review-card .review-status").waitForDisplayed({ timeout: 10_000 });
    await expect($(".review-card .review-status")).toHaveText(expect.stringContaining("Resolvida por Ana"));
    await expect($("button.review-tab*=Resolvidos").$(".review-count")).toHaveText("1");
  });

  it("reabrir: volta às abertas e a marca reaparece no mesmo trecho", async () => {
    await $(".review-card .review-reopen").click();
    await browser.waitUntil(async () => (await $$(".review-card")).length === 0, { timeout: 10_000 });
    await $("button.review-tab*=Abertos").click();
    await $(".review-card").waitForDisplayed({ timeout: 10_000 });
    await expect($$(".review-card .review-message")).toBeElementsArrayOfSize(2);
    await browser.waitUntil(async () => (await markText()) === QUOTE, {
      timeout: 10_000,
      timeoutMsg: "a marca não voltou ao trecho depois de reabrir",
    });
  });
});
