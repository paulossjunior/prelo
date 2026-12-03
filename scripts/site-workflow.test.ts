// CI do site separado do CI do app: mudar só o site não recompila o Prelo. O site.yml testa o
// site; o job `changes` do ci.yml pula a compilação quando todos os arquivos são do site, sem
// sumir com os checks obrigatórios "verify (<sistema>)".
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { parse } from "yaml";

const root = fileURLToPath(new URL("..", import.meta.url));
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Yaml = any;
const load = (name: string): Yaml => parse(readFileSync(join(root, ".github", "workflows", name), "utf8"));

const SITE_PATHS = [
  "site/**",
  "exemplos/**",
  "scripts/site.test.ts",
  ".github/workflows/site.yml",
  ".github/workflows/pages.yml",
];

describe("site.yml", () => {
  const site = load("site.yml");

  it("roda em PR e push para main e dev só quando o site muda, e pode ser chamado", () => {
    expect(Object.keys(site.on).sort()).toEqual(["pull_request", "push", "workflow_call"]);
    for (const ev of ["pull_request", "push"]) {
      expect(site.on[ev].branches).toEqual(["main", "dev"]);
      expect(site.on[ev].paths).toEqual(SITE_PATHS);
    }
  });

  it("só lê o repositório e roda os testes do site, sem Rust", () => {
    expect(site.permissions).toEqual({ contents: "read" });
    const text = readFileSync(join(root, ".github", "workflows", "site.yml"), "utf8");
    expect(text).toContain("npx vitest run scripts/site.test.ts");
    expect(text).not.toMatch(/cargo|rustup|rust-cache|tauri/);
    for (const step of site.jobs.test.steps as Yaml[]) {
      if (step.uses) expect(step.uses).toMatch(/^[\w.-]+\/[\w.-]+@[0-9a-f]{40}$/);
    }
  });
});

describe("ci.yml: o app não recompila quando só o site muda", () => {
  const ci = load("ci.yml");
  const script = String(ci.jobs.changes.steps.find((s: Yaml) => s.id === "diff").run);
  const pattern = script.match(/grep -Ev '([^']+)'/)![1]!;

  /** O que o job `changes` responde para esta lista de arquivos alterados. */
  function app(files: string[]): boolean {
    let others = "";
    try {
      others = execFileSync("grep", ["-Ev", pattern], { input: files.join("\n") + "\n" }).toString().trim();
    } catch {
      others = ""; // grep sem linha restante sai com 1
    }
    return others !== "";
  }

  it("classifica site, exemplos e o teste do site como só-site", () => {
    expect(app(["site/index.html", "site/estilo.css"])).toBe(false);
    expect(app(["site/tutorial-comentarios.html", "exemplos/1/main.typ", "scripts/site.test.ts"])).toBe(false);
    expect(app([".github/workflows/site.yml", ".github/workflows/pages.yml"])).toBe(false);
  });

  it("qualquer outro arquivo compila o app", () => {
    expect(app(["site/index.html", "src/workspace.ts"])).toBe(true);
    expect(app([".github/workflows/ci.yml"])).toBe(true);
    expect(app(["package.json"])).toBe(true);
    expect(app(["scripts/site.test.tsx"])).toBe(true);
    expect(app(["website/x.html"])).toBe(true);
  });

  it("os mesmos caminhos disparam o site.yml (nada fica sem teste)", () => {
    const prefixes = SITE_PATHS.map((p) => p.replace("/**", "/"));
    for (const p of prefixes) expect(app([p.endsWith("/") ? `${p}x` : p])).toBe(false);
  });

  it("verify continua existindo e pula todos os passos de compilação quando APP != true", () => {
    const verify = ci.jobs.verify;
    expect(verify.needs).toBe("changes");
    expect(verify.env.APP).toBe("${{ needs.changes.outputs.app }}");
    for (const step of verify.steps as Yaml[]) {
      const cond = String(step.if ?? "");
      if (cond.includes("failure()") || cond === "env.APP != 'true'") continue;
      expect(cond, JSON.stringify(step).slice(0, 80)).toMatch(/^env\.APP == 'true'/);
    }
  });

  it("perf e equivalence só rodam quando o app mudou", () => {
    for (const name of ["perf", "equivalence"]) {
      expect(ci.jobs[name].needs).toBe("changes");
      expect(String(ci.jobs[name].if)).toContain("needs.changes.outputs.app == 'true'");
    }
  });

  it("sem base para comparar (release, push novo) compila tudo", () => {
    expect(script).toMatch(/else\s+echo "app=true"/);
  });
});

describe("ci.yml: compilação mais rápida sem mudar o que é testado", () => {
  const ci = load("ci.yml");
  const allSteps = (): Yaml[] => Object.values(ci.jobs).flatMap((j: Yaml) => j.steps ?? []);

  it("cache do Rust só é gravado em push na main e na dev (PR restaura o da base)", () => {
    const caches = allSteps().filter((s) => String(s.uses ?? "").startsWith("Swatinem/rust-cache@"));
    expect(caches).toHaveLength(3);
    for (const c of caches) {
      expect(c.with["save-if"]).toBe("${{ github.ref == 'refs/heads/main' || github.ref == 'refs/heads/dev' }}");
    }
  });

  it("sem informação de depuração nos builds de dev e de teste", () => {
    expect(ci.env).toMatchObject({ CARGO_PROFILE_DEV_DEBUG: "0", CARGO_PROFILE_TEST_DEBUG: "0" });
  });

  it("cargo-deny vem pronto, em versão fixa, por ação fixada por SHA; nada de cargo install dele", () => {
    const deny = allSteps().find((s) => String(s.uses ?? "").startsWith("taiki-e/install-action@"));
    expect(deny?.uses).toMatch(/^taiki-e\/install-action@[0-9a-f]{40}$/);
    expect(deny?.with.tool).toMatch(/^cargo-deny@\d+\.\d+\.\d+$/);
    const runs = allSteps().map((s) => String(s.run ?? "")).join("\n");
    expect(runs).not.toMatch(/cargo install cargo-deny/);
  });

  it("tauri-driver em versão fixa: com o cache do Rust restaurado, cargo install não recompila", () => {
    const runs = allSteps().map((s) => String(s.run ?? "")).join("\n");
    expect(runs).toMatch(/cargo install tauri-driver --locked --version \d+\.\d+\.\d+/);
  });
});
