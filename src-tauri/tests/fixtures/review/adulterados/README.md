# Fixtures adulteradas de `.prelo/review.json` (004, T004)

Cada pasta tem só `.prelo/review.json`; os testes copiam por cima de `../artigo`.
As âncoras válidas são `StickyIndex` v1 do yrs sobre o estado CRDT de `../artigo/.prelo/crdt/`
(cliente 1; `<id>` = 16 primeiros bytes do sha256 do caminho, em hex).

Gerados no próprio teste, não versionados: arquivo > 16 MiB, 5.001 conversas e
`file` que é link simbólico para fora da raiz (links não sobrevivem bem ao git no Windows).

| Pasta | Caso | Esperado |
|---|---|---|
| `json-invalido` | JSON malformado | `review_json_invalid` |
| `truncado` | arquivo cortado no meio | `review_json_invalid` |
| `schema-2` | versão mais nova | `review_json_newer`, só leitura |
| `schema-ausente` | sem `schema` | `review_json_invalid` |
| `id-fora-do-padrao` | chave de conversa fora de `^[0-9a-f]{32}$` | `review_threads_skipped` |
| `file-pontoponto` | `file` com `..` | `review_threads_skipped` |
| `file-absoluto` | `file` absoluto | `review_threads_skipped` |
| `file-contrabarra` | `file` com `\\` | `review_threads_skipped` |
| `file-nulo` | `file` com byte nulo | `review_threads_skipped` |
| `anchor-base64-invalido` | âncora que não é base64 | `review_threads_skipped` |
| `anchor-grande` | âncora > 256 bytes | `review_threads_skipped` |
| `mensagem-grande` | mensagem com 10.001 caracteres | `review_threads_skipped` |
| `nome-grande` | nome com 101 caracteres | `review_threads_skipped` |
| `misturada` | uma conversa válida e uma inválida | `review_threads_skipped` (1); a válida aparece |
| `conteudo-hostil` | `body` com `<script>`, `#import` e caracteres de controle | válido; texto exibido literal |
