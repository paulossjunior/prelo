# Registro de releases

O que cada versão do Prelo contém, da mais nova para a mais antiga. O plano do que cada
release *vai* ter está em [docs/release-plan.md](docs/release-plan.md); aqui fica o que cada
versão *tem* (constituição, "Registro de releases").

Versões seguem [SemVer](https://semver.org/lang/pt-BR/): funcionalidade nova sobe o MINOR,
correção sobe o PATCH. Os instaladores de cada versão estão em
[Releases](https://github.com/paulossjunior/prelo/releases), com o `SHA256SUMS.txt` para
conferir.

## Não lançado

O que já está na `dev` e vai para a próxima versão.

### Correções

- Ferramentas de desenvolvimento sem as vulnerabilidades conhecidas de `cross-spawn` e `tar`
  ([#392](https://github.com/paulossjunior/prelo/pull/392)).
- `pin-project-lite` 0.2.17, retirado do crates.io, trocado pela 0.2.19.

### Processo e infraestrutura (não muda o app)

- CI do site separado do CI do app: mudar só o site não recompila o Prelo; cache do Rust
  reaproveitado entre PRs ([#401](https://github.com/paulossjunior/prelo/pull/401)).

### Em desenvolvimento, fora da `dev`

A feature [004 Comentários](specs/004-comentarios/spec.md) (épico
[#247](https://github.com/paulossjunior/prelo/issues/247), release R2 proposta como `1.1.0`)
está na branch `004-comentarios` e só entra na `dev` depois que a `1.0.0` estiver em produção.
Já tem comentários ancorados no trecho, respostas com menção, resolver e reabrir, apagar e
excluir com permissões, contagem no outline e o menu "Revisão". Falta o PDF com comentários
na margem ([#252](https://github.com/paulossjunior/prelo/issues/252)).

## 1.0.0 — rascunho (tag de 2026-11-26)

> A tag `v1.0.0` existe e os instaladores foram gerados, mas a release ainda é rascunho: não
> foi publicada. O épico [#38](https://github.com/paulossjunior/prelo/issues/38) segue aberto
> até a validação no macOS.

Primeira versão estável: escrever um artigo Typst sozinho, com prévia ao vivo e PDF, sem
`typst` instalado. Feature [003 Editor local](specs/003-editor-local/spec.md), release R1.

### Funcionalidades

- **Escrever com prévia ao vivo**: editor de `.typ` com realce, compilador Typst 0.15.1
  embutido e prévia que acompanha a digitação; botão para compilar na hora
  ([#154](https://github.com/paulossjunior/prelo/issues/154),
  [#231](https://github.com/paulossjunior/prelo/pull/231)).
- **Projeto confinado à própria pasta**: o app não lê nem grava fora do projeto aberto, nem por
  link simbólico ([#155](https://github.com/paulossjunior/prelo/issues/155)).
- **Bibliografia e figuras do projeto**: `.bib` e imagens da pasta do projeto entram no
  documento ([#156](https://github.com/paulossjunior/prelo/issues/156)).
- **Navegar entre código e prévia**: clicar na prévia leva ao código e vice-versa; estrutura
  do artigo (outline) com as seções
  ([#157](https://github.com/paulossjunior/prelo/issues/157)).
- **Exportar o PDF** ([#158](https://github.com/paulossjunior/prelo/issues/158)).
- **Criar um projeto novo** ([#159](https://github.com/paulossjunior/prelo/issues/159)).
- Painel de erros com explicações em português
  ([#227](https://github.com/paulossjunior/prelo/pull/227)); árvore de arquivos com pastas
  recolhíveis ([#226](https://github.com/paulossjunior/prelo/pull/226)).
- Fontes do `typst` de linha de comando embutidas: o PDF sai igual ao do `typst` oficial
  ([#238](https://github.com/paulossjunior/prelo/pull/238)).

### Correções antes da tag

- `.typ` com fim de linha CRLF lido do disco igual ao do editor
  ([#239](https://github.com/paulossjunior/prelo/pull/239)).
- Link trocado é recusado como fora do projeto também no Windows
  ([#242](https://github.com/paulossjunior/prelo/pull/242)).
- Diagnóstico num pacote baixado não tenta abrir o arquivo do pacote
  ([#237](https://github.com/paulossjunior/prelo/pull/237)).
- Compilação que chega enquanto o projeto abre não se perde
  ([#243](https://github.com/paulossjunior/prelo/pull/243)).

### Limitações conhecidas

- Sem colaboração: comentários, histórico e edição simultânea vêm nas releases seguintes
  ([docs/release-plan.md](docs/release-plan.md)).
- Instaladores sem assinatura: macOS e Windows avisam na primeira abertura (instruções nas
  notas da release).

## 0.1.0 — 2026-11-19

Fundação (release R0): um app vazio que abre nos três sistemas, com suíte de testes, auditoria
e instaladores publicados por tag. Features [001](specs/001-app-skeleton/spec.md) e
[002](specs/002-release-pipeline/spec.md).

### Funcionalidades

- Janela "Prelo" com a versão e o sistema informados pelo núcleo, em macOS, Windows e Linux
  ([#1](https://github.com/paulossjunior/prelo/issues/1)).
- Suíte `npm run verify`, auditoria de licenças e vulnerabilidades, hook de pre-push, CI e
  proteção da `main` ([#1](https://github.com/paulossjunior/prelo/issues/1)).
- Tag `vX.Y.Z` na `main` gera os instaladores dos três sistemas numa release rascunho, com
  checksums e verify antes do build (épico
  [#35](https://github.com/paulossjunior/prelo/issues/35)).

### Instaladores

`.dmg` universal (macOS), `.exe` x64 (Windows), `.AppImage` e `.deb` x64 (Linux) e
`SHA256SUMS.txt`.

### Limitações conhecidas

- Não edita nem compila documentos: é só a base para as fases seguintes.
