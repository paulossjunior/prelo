# Contexto de sessão (handoff entre máquinas)

Atualizado em 2026-12-02. Para retomar em outra máquina: `git fetch && git checkout
005-git-sincronizacao`, `npm ci`, e peça ao Claude para ler este arquivo.

## Onde paramos

1. **Release v1.0.0 (feature 003, épico #38)**: rascunho pronto no GitHub (tag `v1.0.0` =
   `main` `fa6ddbb`; `.dmg`, `.exe`, `.deb`, AppImage, `SHA256SUMS.txt`). Em 2026-11-30 o dono
   escolheu **publicar a v1.0.0 primeiro** e confirmou que validou o `.dmg` no macOS.
   Ainda **não publicada** porque:
   - CI da `main` em `fa6ddbb`: os 3 `verify` (checks obrigatórios) passaram; `perf
     (macos-latest)` falhou (p95 321 ms > guarda de 250 ms do CI; o mesmo código passou na
     `dev` minutos antes — provável ruído do runner). Reexecução (run 45834123498) foi
     **cancelada** ao fim da sessão. Próximo passo: reexecutar
     `gh api -X POST repos/paulossjunior/prelo/actions/runs/45834123498/rerun-failed-jobs </dev/null`
     e esperar verde.
   - QA (agente `qa`, modo validar) da 1.0.0 não terminou. Rodar de novo.
2. Com perf verde e QA APROVADO: publicar a release
   (`gh api -X PATCH repos/paulossjunior/prelo/releases/459541954 -F draft=false -f make_latest=true </dev/null`),
   comentar evidências e fechar #145, depois #38. Isso cumpre o portão da constituição
   (transição entre features).
3. Depois: implementar a **004** (comentários) a partir da `dev` (gitflow:
   `feature/004-comentarios`), começando pela T001 (spike de PDF). A **005** (git) vem depois
   da 004, começando pela T001 (spike de push do `gix`).

4. **PR #392** (`fix/npm-audit-tar` → `dev`), aguardando merge do dono: `npm audit` passou a
   bloquear o verify (cross-spawn crítico; tar alto via license-checker-rseidelsohn). Correção:
   `npm audit fix` + `overrides: { tar: "8.0.2" }`. Já aplicada também na
   `005-git-sincronizacao`. Sem ela, push de qualquer branch falha no pre-push.

## Planejamento da R2 (1.1.0) — completo, só documentos

| Feature | Branch | Docs | Issues |
|---|---|---|---|
| 004 Comentários | `004-comentarios` | `specs/004-comentarios/` (spec, plan, research, data-model, contracts, quickstart, tasks T001–T058) | Épico #247; US #248–#252; tarefas #253–#310 |
| 005 Git | `005-git-sincronizacao` (sai da 004) | `specs/005-git-sincronizacao/` (idem, tasks T001–T075, analisada e corrigida 2×) | Épico #311; US #312–#316; tarefas #317–#391 |

Todas com labels `release:1.1.0`, `P1`, `agente:speckit`, `agente:qa`; milestone "F2
Comentários e histórico". T002 da 005 (#318) tem `agente:humano`.

## Decisões do dono

- 2026-11-26: Q-07 Yjs já na R2 (âncoras por posição relativa); Q-05 RNF-02 vale só para
  servidores do Prelo (remoto git do grupo aceito); Q-03 PDF com comentários na 1.1.0; R2
  dividida em 004 e 005; exceção à transição entre features **só para spec/plano**.
- 2026-11-27 (005): GitHub App na conta `paulossjunior`, device flow; `.typ` mesclado pelo Yjs;
  abrir clone existente e clonar pelo app (criar repositório fica para depois).
- Suposições aceitas: nome local até R3; dono em `project.json` até R5; mensagem ≤ 10.000.
- 2026-11-29: correções da análise da 005 — Salvar grava no disco antes da rede e **só faz
  commit depois de receber** (Princípio IV); exceções: sem conexão (FR-019) e "Fechar mesmo
  assim" (FR-028); abrir mescla trabalho sem commit, nunca sobrescreve.
- 2026-12-02: registrar o GitHub App (T002) fica para depois; não bloqueia (testes usam
  servidor GitHub falso).

## Regras de trabalho

- Nunca `--no-verify`, `--admin` ou force-push. Push só com `npm run verify -- --quick` verde
  (hook de pre-push; se faltar `node_modules`, rodar `npm ci`).
- Merges em `dev`/`main` precisam de autorização do dono (PR). Publicar release precisa do ok
  explícito do dono.
- `gh pr create/merge/update-branch` travam neste ambiente: usar `gh api` REST com
  `</dev/null` (ex.: `gh api repos/{o}/{r}/pulls -f base=dev -f head=<b> ...`;
  merge `gh api -X PUT repos/{o}/{r}/pulls/N/merge -f merge_method=merge`).
- Sub-issues: `POST /issues/{n}/sub_issues` com o **id numérico** da filha.
- Hook obrigatório `after_tasks` (`.specify/extensions.yml`): criar issues
  Epic → user-story → task.
- Não apagar dados do usuário sem perguntar; se uma ação for negada, perguntar em vez de
  contornar; não capturar a tela inteira; teclas só com o Prelo em primeiro plano.
- Instalar e validar o `.dmg` é tarefa do dono.
- Limpeza opcional pendente: `cargo clean` de `src-tauri/target` (~16 GB) e projetos de teste
  `quickstart-teste`.
