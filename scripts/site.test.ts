// Site público (GitHub Pages) em site/: HTML estático, sem terceiros, acessível e leve.
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { extname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { describe, expect, it } from "vitest";

const root = fileURLToPath(new URL("..", import.meta.url));
const SITE = join(root, "site");
const INDEX = "index.html";
const TUTORIAL = "tutorial-comentarios.html";
const REQUISITOS = "requisitos.html";
const ARQUITETURA = "arquitetura.html";
const PAGES = [INDEX, TUTORIAL, REQUISITOS, ARQUITETURA];
const CSS = join(SITE, "estilo.css");
const MAX_IMAGE_BYTES = 600 * 1024;
/** HTML e CSS de uma página, sem imagens (as imagens têm o próprio limite). */
const MAX_PAGE_BYTES = 150 * 1024;
const IMAGE_EXT = new Set([".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".avif"]);
const VOID = new Set(["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"]);
const EXAMPLES_URL = "https://github.com/paulossjunior/prelo/tree/main/exemplos";

function html(page = INDEX): string {
  const path = join(SITE, page);
  expect(existsSync(path), `site/${page} não existe`).toBe(true);
  return readFileSync(path, "utf8");
}

const doc = (page = INDEX) => new JSDOM(html(page)).window.document;
const text = (s: string | null | undefined) => (s ?? "").replace(/\s+/g, " ").trim();

function files(dir: string): string[] {
  if (!existsSync(dir)) return [];
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? files(path) : [path];
  });
}

const isExternal = (url: string) => /^[a-z][a-z0-9+.-]*:/i.test(url) || url.startsWith("//");

/** Pilha de tags sobre o texto bruto: o parser do jsdom corrige erros e não os revela. */
function unbalancedTags(source: string): string[] {
  const body = source
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/<(style|script)\b[^>]*>[\s\S]*?<\/\1>/gi, "")
    .replace(/<!doctype[^>]*>/i, "");
  const stack: string[] = [];
  const errors: string[] = [];
  for (const m of body.matchAll(/<(\/?)([a-zA-Z][a-zA-Z0-9-]*)\b[^>]*?(\/?)>/g)) {
    const [, closing, rawTag] = m;
    const tag = (rawTag ?? "").toLowerCase();
    if (VOID.has(tag)) continue;
    if (!closing) {
      stack.push(tag);
      continue;
    }
    const open = stack.pop();
    if (open !== tag) errors.push(`</${tag}> fecha <${open ?? "nada"}>`);
  }
  return [...errors, ...stack.map((t) => `<${t}> sem fechamento`)];
}

describe.each(PAGES)("site/%s: estrutura", (page) => {
  it("tem todas as tags fechadas na ordem certa", () => {
    expect(unbalancedTags(html(page))).toEqual([]);
  });

  it("declara lang=pt-BR, title, description e um único h1", () => {
    const d = doc(page);
    expect(d.documentElement.getAttribute("lang")).toBe("pt-BR");
    expect(text(d.title)).not.toBe("");
    expect(d.querySelector("meta[name='description']")?.getAttribute("content")?.trim()).toBeTruthy();
    expect(d.querySelectorAll("h1")).toHaveLength(1);
  });

  it("não repete ids", () => {
    const ids = [...doc(page).querySelectorAll("[id]")].map((e) => e.id);
    const repeated = ids.filter((id, i) => ids.indexOf(id) !== i);
    expect(repeated).toEqual([]);
  });

  it("tem os landmarks e o link para pular ao conteúdo", () => {
    const d = doc(page);
    for (const sel of ["header", "nav", "main", "footer"]) expect(d.querySelector(sel), sel).not.toBeNull();
    const skip = d.querySelector('a[href="#conteudo"]');
    expect(skip).not.toBeNull();
    expect(d.getElementById("conteudo")?.tagName).toBe("MAIN");
  });

  it("não pula nível de título (h2 → h4)", () => {
    const levels = [...doc(page).querySelectorAll("main h1, main h2, main h3, main h4, main h5, main h6")].map((h) =>
      Number(h.tagName[1]),
    );
    const jumps = levels.filter((l, i) => i > 0 && l > (levels[i - 1] ?? 1) + 1);
    expect(jumps).toEqual([]);
  });
});

describe.each(PAGES)("site/%s: segurança e privacidade", (page) => {
  it("tem CSP em <meta> com default-src 'self' e sem unsafe-*", () => {
    const csp = doc(page).querySelector("meta[http-equiv='Content-Security-Policy']")?.getAttribute("content") ?? "";
    expect(csp).toMatch(/default-src 'self'/);
    expect(csp).not.toMatch(/unsafe-/);
  });

  it("não tem estilo nem script embutido, que a CSP bloquearia", () => {
    const d = doc(page);
    expect(d.querySelectorAll("style")).toHaveLength(0);
    expect(d.querySelectorAll("[style]")).toHaveLength(0);
    expect(d.querySelectorAll("script:not([src])")).toHaveLength(0);
    const handlers = [...d.querySelectorAll("*")].filter((e) => [...e.attributes].some((a) => /^on/i.test(a.name)));
    expect(handlers).toHaveLength(0);
  });

  it("usa a folha de estilo própria do site", () => {
    const hrefs = [...doc(page).querySelectorAll("link[rel='stylesheet']")].map((l) => l.getAttribute("href"));
    expect(hrefs).toEqual(["estilo.css"]);
  });

  it("HTML e CSS juntos ficam abaixo de 150 KB", () => {
    const bytes = statSync(join(SITE, page)).size + statSync(CSS).size;
    expect(bytes).toBeLessThan(MAX_PAGE_BYTES);
  });
});

describe.each(PAGES)("site/%s: links e arquivos", (page) => {
  it("toda âncora # aponta para um id existente", () => {
    const d = doc(page);
    const missing = [...d.querySelectorAll("a[href^='#']")]
      .map((a) => a.getAttribute("href")!.slice(1))
      .filter((id) => !id || !d.getElementById(decodeURIComponent(id)));
    expect(missing).toEqual([]);
  });

  it("todo src e href local existe em site/, e âncoras para outra página também", () => {
    const d = doc(page);
    const refs = [
      ...[...d.querySelectorAll("[src]")].map((e) => e.getAttribute("src")!),
      ...[...d.querySelectorAll("[href]")].map((e) => e.getAttribute("href")!),
    ].filter((u) => !u.startsWith("#") && !isExternal(u));
    const missing = refs.filter((u) => !existsSync(join(SITE, decodeURIComponent(u.split(/[?#]/)[0] ?? ""))));
    expect(refs.length).toBeGreaterThan(0);
    expect(missing).toEqual([]);
    const parsed = new Map<string, Document>(); // um parse por página: o requisitos.html cita a inicial ~150 vezes
    const badFragments = refs
      .filter((u) => /\.html#/.test(u))
      .filter((u) => {
        const [file, id] = u.split("#") as [string, string];
        if (!parsed.has(file)) parsed.set(file, doc(file));
        return !parsed.get(file)!.getElementById(decodeURIComponent(id));
      });
    expect(badFragments).toEqual([]);
  });

  it("não carrega script nem folha de estilo de fora", () => {
    const d = doc(page);
    const scripts = [...d.querySelectorAll("script[src]")].map((s) => s.getAttribute("src")!).filter(isExternal);
    const styles = [...d.querySelectorAll("link")]
      .filter((l) => /stylesheet|preload|modulepreload/i.test(l.getAttribute("rel") ?? ""))
      .map((l) => l.getAttribute("href")!)
      .filter(isExternal);
    expect(scripts).toEqual([]);
    expect(styles).toEqual([]);
  });

  it("abre links externos com rel=noopener", () => {
    const bad = [...doc(page).querySelectorAll("a[href]")]
      .filter((a) => /^https?:/i.test(a.getAttribute("href")!))
      .filter((a) => !(a.getAttribute("rel") ?? "").split(/\s+/).includes("noopener"))
      .map((a) => a.getAttribute("href"));
    expect(bad).toEqual([]);
  });

  it("toda <img> tem alt não vazio, width e height", () => {
    const bad = [...doc(page).querySelectorAll("img")]
      .filter((i) => !i.getAttribute("alt")?.trim() || !/^\d+$/.test(i.getAttribute("width") ?? "") || !/^\d+$/.test(i.getAttribute("height") ?? ""))
      .map((i) => i.getAttribute("src"));
    expect(bad).toEqual([]);
  });
});

describe("site/estilo.css", () => {
  const css = () => {
    expect(existsSync(CSS), "site/estilo.css não existe").toBe(true);
    return readFileSync(CSS, "utf8");
  };

  it("não importa nada de fora (fonte, estilo ou imagem)", () => {
    expect(css()).not.toMatch(/@import/i);
    const urls = [...css().matchAll(/url\(\s*["']?([^"')]+)/gi)].map((m) => m[1]!);
    expect(urls.filter(isExternal)).toEqual([]);
  });

  it("respeita prefers-reduced-motion e prefers-color-scheme", () => {
    expect(css()).toMatch(/prefers-reduced-motion:\s*reduce/);
    expect(css()).toMatch(/prefers-color-scheme:\s*dark/);
  });

  /** Variáveis do primeiro bloco que casar com `selector`. */
  function tokens(selector: RegExp): Map<string, string> {
    const block = css().match(selector)?.[1] ?? "";
    return new Map([...block.matchAll(/--([a-z0-9-]+):\s*(#[0-9a-f]{6})\b/gi)].map((m) => [m[1]!, m[2]!.toLowerCase()]));
  }

  function luminance(hex: string): number {
    const [r, g, b] = [1, 3, 5].map((i) => {
      const c = parseInt(hex.slice(i, i + 2), 16) / 255;
      return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
    }) as [number, number, number];
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  }

  function ratio(a: string, b: string): number {
    const [l1, l2] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
    return (l1 + 0.05) / (l2 + 0.05);
  }

  // Pares de texto sobre fundo usados nas páginas.
  const PAIRS: [string, string][] = [
    ["fg", "bg"],
    ["fg", "surface"],
    ["fg", "surface-2"],
    ["muted", "bg"],
    ["muted", "surface"],
    ["accent", "bg"],
    ["accent", "surface"],
    ["on-accent", "accent"],
    ["cmt", "cmt-bg"],
    ["ins", "surface"],
    ["del", "surface"],
  ];

  it.each([
    ["claro", /:root\s*\{([^}]*)\}/],
    ["escuro", /@media \(prefers-color-scheme: dark\)\s*\{\s*:root[^{]*\{([^}]*)\}/],
  ])("tema %s: texto com contraste de pelo menos 4,5:1", (_name, selector) => {
    const light = tokens(/:root\s*\{([^}]*)\}/);
    const t = new Map([...light, ...tokens(selector)]);
    const low = PAIRS.map(([fg, bg]) => [fg, bg, ratio(t.get(fg)!, t.get(bg)!)] as const)
      .filter(([, , r]) => !(r >= 4.5))
      .map(([fg, bg, r]) => `${fg} sobre ${bg}: ${r.toFixed(2)}`);
    expect(low).toEqual([]);
  });
});

describe("site/: imagens", () => {
  it("a página inicial tem imagens", () => {
    expect(doc().querySelectorAll("img").length).toBeGreaterThan(0);
  });

  it("nenhuma imagem passa de 600 KB", () => {
    const heavy = files(SITE)
      .filter((f) => IMAGE_EXT.has(extname(f).toLowerCase()))
      .filter((f) => statSync(f).size > MAX_IMAGE_BYTES)
      .map((f) => `${relative(SITE, f)} (${Math.round(statSync(f).size / 1024)} KB)`);
    expect(heavy).toEqual([]);
  });
});

describe("site/index.html: honestidade e licença", () => {
  it("avisa no topo que o projeto está em desenvolvimento", () => {
    const status = doc().querySelector(".status")?.textContent ?? "";
    expect(status).toMatch(/em desenvolvimento/i);
  });

  it("não é mais a proposta de revisão", () => {
    expect(html()).not.toMatch(/Proposta de site para revisão/);
  });

  it("mostra a licença MIT OR Apache-2.0 no rodapé, com links para os arquivos", () => {
    const footer = doc().querySelector("footer")!;
    expect(footer.textContent).toMatch(/MIT OR Apache-2\.0/);
    expect(footer.textContent).not.toMatch(/ainda não escolhida/i);
    const hrefs = [...footer.querySelectorAll("a")].map((a) => a.getAttribute("href") ?? "");
    expect(hrefs.some((h) => h.endsWith("LICENSE-MIT"))).toBe(true);
    expect(hrefs.some((h) => h.endsWith("LICENSE-APACHE"))).toBe(true);
  });

  it("oferece a v1.0.0 publicada, dizendo o que ela não tem e que não é assinada", () => {
    const d = doc();
    const cta = [...d.querySelectorAll("a")].find((a) => /Baixar a v1\.0\.0/.test(a.textContent ?? ""));
    expect(cta?.getAttribute("href")).toBe("https://github.com/paulossjunior/prelo/releases/latest");
    expect(html()).not.toMatch(/Downloads: em breve/);
    const note = d.getElementById("nota-download")?.textContent ?? "";
    expect(note).toMatch(/não tem comentários nem colaboração/);
    expect(note).toMatch(/não é assinado/);
    const notes = d.querySelector("#nota-download a[href$='/releases/tag/v1.0.0']");
    expect(notes).not.toBeNull();
  });

  it("não diz mais que o editor não existe nem fala da v0.1.0 como atual", () => {
    const body = text(doc().body.textContent);
    expect(body).not.toMatch(/editor ainda não existe|Ainda não dá para escrever/);
    expect(body).not.toMatch(/versão publicada hoje \(v0\.1\.0\)/);
    expect(body).not.toMatch(/Prelo 0\.1\.0/);
  });

  it("liga ao tutorial de comentários, marcado como próxima versão", () => {
    const links = [...doc().querySelectorAll(`a[href='${TUTORIAL}']`)];
    expect(links.length).toBeGreaterThan(0);
    for (const a of links) {
      const context = text(a.closest("p, li, div")?.textContent);
      expect(context).toMatch(/próxima versão/i);
    }
  });
});

describe("site/tutorial-comentarios.html: tutorial de comentários", () => {
  const t = () => doc(TUTORIAL);

  it("avisa no topo, antes dos passos, que os comentários ainda não foram lançados", () => {
    const d = t();
    const status = d.querySelector("main .status");
    expect(status).not.toBeNull();
    const msg = text(status!.textContent);
    expect(msg).toMatch(/próxima versão/i);
    expect(msg).toMatch(/ainda não foi lançad|ainda não foram lançad/i);
    expect(msg).toMatch(/1\.0\.0 não tem comentários/);
    const firstStep = d.querySelector("main ol.steps");
    expect(status!.compareDocumentPosition(firstStep!) & 4).toBeTruthy(); // DOCUMENT_POSITION_FOLLOWING
  });

  it("não inventa número de versão: só cita a 1.0.0", () => {
    const versions = new Set(text(t().body.textContent).match(/\bv?\d+\.\d+\.\d+\b/g) ?? []);
    expect([...versions].filter((v) => v.replace(/^v/, "") !== "1.0.0")).toEqual([]);
  });

  it("é um tutorial: diz o que se vai fazer e fecha com o que você aprendeu", () => {
    const d = t();
    expect(text(d.querySelector("h1")?.textContent)).toMatch(/Primeiros passos/i);
    const h2 = [...d.querySelectorAll("main h2")].map((h) => text(h.textContent));
    expect(h2.some((h) => /O que você aprendeu/i.test(h))).toBe(true);
    expect(d.querySelectorAll("main ol.steps").length).toBeGreaterThanOrEqual(3);
    expect(d.querySelectorAll("main .result").length).toBeGreaterThanOrEqual(3);
  });

  it("usa os três projetos de exemplo, que existem em exemplos/", () => {
    const body = text(t().body.textContent);
    for (const name of ["1-revisao-dona-ana", "2-revisao-sem-dono", "3-artigo-novo"]) {
      expect(body).toContain(name);
      expect(existsSync(join(root, "exemplos", name, "main.typ")), name).toBe(true);
    }
  });

  it("aponta para a pasta exemplos/ no GitHub e explica como baixar", () => {
    const d = t();
    expect(d.querySelector(`a[href='${EXAMPLES_URL}']`)).not.toBeNull();
    const body = text(d.body.textContent);
    expect(body).toMatch(/Download ZIP/);
    expect(body).toMatch(/git clone/);
    expect(files(SITE).filter((f) => /\.zip$/i.test(f))).toEqual([]);
  });

  it("cita trechos e mensagens que estão de fato nos exemplos", () => {
    const body = text(t().body.textContent);
    const ana = readFileSync(join(root, "exemplos/1-revisao-dona-ana/.prelo/review.json"), "utf8");
    const novo = readFileSync(join(root, "exemplos/3-artigo-novo/main.typ"), "utf8");
    for (const quote of ["comentários ancorados", "Citar Greenberg (2019) aqui?", "doze participantes", "@Ana cinco de humanas e sete de exatas."]) {
      expect(body).toContain(quote);
      expect(ana).toContain(quote);
    }
    expect(body).toContain("parágrafo de abertura");
    expect(novo).toContain("parágrafo de abertura");
  });

  // Sem `src/review/` (a 004 ainda não chegou a esta branch, ex.: a `main` antes do lançamento),
  // não há código contra o qual conferir os rótulos.
  it.skipIf(!existsSync(join(root, "src/review")))("todo rótulo de interface citado existe no código do app", () => {
    const review = readdirSync(join(root, "src/review"))
      .filter((f) => f.endsWith(".ts") && !f.endsWith(".test.ts"))
      .map((f) => `src/review/${f}`);
    const src = ["src/workspace.ts", ...review].map((f) => readFileSync(join(root, f), "utf8")).join("\n");
    const labels = [...new Set([...t().querySelectorAll(".ui")].map((e) => text(e.textContent)))];
    expect(labels.length).toBeGreaterThan(10);
    const missing = labels.filter((l) => !new RegExp(`["'\`]${l.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}(\\s?["'\`]| \\()`).test(src));
    expect(missing).toEqual([]);
  });

  it("cobre o roteiro: comentar, responder com @, resolver, reabrir, excluir e assumir o projeto", () => {
    const labels = new Set([...t().querySelectorAll(".ui")].map((e) => text(e.textContent)));
    for (const l of [
      "Abrir projeto…",
      "Comentar",
      "Continuar",
      "Revisão",
      "Responder",
      "Resolver",
      "Reabrir",
      "Abertos",
      "Resolvidos",
      "Preferências",
      "Excluir conversa",
      "Cancelar",
      "Apagar",
      "Excluir todos os resolvidos",
      "Sou o dono",
    ]) {
      expect(labels.has(l), l).toBe(true);
    }
  });

  it("avisa que o painel Revisão começa escondido e dá os atalhos", () => {
    const body = text(t().body.textContent);
    expect(body).toMatch(/começa escondido/i);
    expect(body).toContain("Ctrl+Alt+M");
    expect(body).toContain("Ctrl+Enter");
  });

  it("volta para a página inicial", () => {
    expect(t().querySelector("a[href='index.html'], a[href^='index.html#']")).not.toBeNull();
  });
});

describe("site/requisitos.html: requisitos e decisões em página própria", () => {
  const r = () => doc(REQUISITOS);
  const reqIds = (d: Document) => [...d.querySelectorAll("[id^='req-']")].map((e) => e.id);

  it("tem o título Requisitos e decisões e as quatro tabelas com legenda", () => {
    const d = r();
    expect(text(d.querySelector("h1")?.textContent)).toBe("Requisitos e decisões");
    const captions = [...d.querySelectorAll("main table.req-table caption")].map((c) => text(c.textContent));
    expect(captions).toHaveLength(4);
    for (const table of d.querySelectorAll("main table.req-table")) {
      expect(table.querySelectorAll("thead th[scope='col']").length).toBeGreaterThan(0);
      expect(table.querySelectorAll("tbody th[scope='row']").length).toBe(table.querySelectorAll("tbody tr").length);
    }
  });

  it("guarda as linhas RF, RNF, D e Fluxo, que saíram da página inicial", () => {
    const ids = reqIds(r());
    for (const id of ["req-RF-01", "req-RF-54", "req-RNF-01", "req-RNF-05", "req-D-01", "req-D-14", "req-fluxo-6-1", "req-fluxo-6-2"]) {
      expect(ids, id).toContain(id);
    }
    expect(doc().getElementById("requisitos")).not.toBeNull(); // ponteiro curto que ficou no lugar
    expect(reqIds(doc())).toEqual([]);
  });

  it("todo código citado na página inicial aponta para requisitos.html", () => {
    const d = doc();
    expect(d.querySelectorAll("a[href^='#req-']")).toHaveLength(0);
    const codes = [...d.querySelectorAll("a.req")]
      .filter((a) => /^(RF|RNF|D)-\d+$|^fluxo /i.test(text(a.textContent)))
      .map((a) => a.getAttribute("href") ?? "");
    expect(codes.length).toBeGreaterThan(0);
    expect(codes.filter((h) => !h.startsWith(`${REQUISITOS}#req-`))).toEqual([]);
  });

  it("a página inicial leva à página nova pelo menu e pelo ponteiro no lugar da seção", () => {
    const d = doc();
    expect(d.querySelector(`.site-nav a[href='${REQUISITOS}']`)).not.toBeNull();
    expect(d.querySelector("a[href='#requisitos']")).toBeNull();
    expect(d.querySelector(`#requisitos a[href='${REQUISITOS}']`)).not.toBeNull();
  });

  it("a coluna Onde aparece no site volta para seções da página inicial", () => {
    const where = [...r().querySelectorAll("main table.req-table td a[href]")].map((a) => a.getAttribute("href") ?? "");
    expect(where.length).toBeGreaterThan(0);
    expect(where.filter((h) => !h.startsWith(`${INDEX}#`))).toEqual([]);
  });

  it("o menu volta para as seções da página inicial", () => {
    const nav = [...r().querySelectorAll(".site-nav a")].map((a) => a.getAttribute("href"));
    for (const h of [`${INDEX}#inicio`, `${INDEX}#telas`, `${INDEX}#manual`, `${INDEX}#contribuir`]) expect(nav).toContain(h);
  });

  it("aponta para o texto oficial em docs/ no GitHub", () => {
    const hrefs = [...r().querySelectorAll("main a")].map((a) => a.getAttribute("href") ?? "");
    expect(hrefs.some((h) => h.endsWith("/docs/requisitos.md"))).toBe(true);
    expect(hrefs.some((h) => h.endsWith("/docs/adrs.md"))).toBe(true);
  });
});

describe("site/arquitetura.html: diagrama da arquitetura atual", () => {
  const a = () => doc(ARQUITETURA);

  it("mostra o diagrama SVG com texto alternativo que cita as fronteiras", () => {
    const img = a().querySelector("main figure img[src='img/arquitetura-atual.svg']");
    expect(img).not.toBeNull();
    expect(img?.getAttribute("alt")).toMatch(/Webview não confiável/);
    expect(img?.getAttribute("alt")).toMatch(/Núcleo Rust/);
  });

  it("o SVG não carrega nada de fora nem tem script", () => {
    const svg = readFileSync(join(SITE, "img/arquitetura-atual.svg"), "utf8");
    expect(svg).not.toMatch(/<script/i);
    expect(svg).not.toMatch(/(href|src)="(https?:)?\/\//i);
  });

  it("a página inicial e a de requisitos levam a ela pelo menu", () => {
    for (const page of [INDEX, REQUISITOS]) {
      expect(doc(page).querySelector(`.site-nav a[href='${ARQUITETURA}']`), page).not.toBeNull();
    }
    expect(a().querySelector(`.site-nav a[href='${ARQUITETURA}'][aria-current='page']`)).not.toBeNull();
  });

  it("aponta para docs/arquitetura.md no GitHub", () => {
    const hrefs = [...a().querySelectorAll("main a")].map((x) => x.getAttribute("href") ?? "");
    expect(hrefs.some((h) => h.endsWith("/docs/arquitetura.md"))).toBe(true);
  });
});
