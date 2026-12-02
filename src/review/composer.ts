// Caixa de mensagem dos comentários (004, T030; FR-004, FR-021, FR-023): um CodeMirror mínimo
// com sugestão de `@nome` (`@codemirror/autocomplete`) e destaque das menções `@{nome}`.
//
// - menção escolhida é gravada como `@{nome}` (research R7): o núcleo só reconhece menção a
//   nome conhecido; o resto fica como texto;
// - vazio ou só espaços não envia; acima de 10.000 caracteres (contados como o núcleo conta,
//   por caractere Unicode, depois de aparar) mostra aviso e não corta o texto;
// - o texto só sai da caixa depois de o núcleo confirmar a gravação; em erro fica, com a
//   mensagem do erro.
import {
  autocompletion,
  completionKeymap,
  type Completion,
  type CompletionSource,
} from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { EditorState, type Extension } from "@codemirror/state";
import {
  Decoration,
  EditorView,
  keymap,
  MatchDecorator,
  placeholder,
  ViewPlugin,
  type DecorationSet,
  type ViewUpdate,
} from "@codemirror/view";
import { toIpcError } from "../ipc";
import { styleNonce } from "../editor/csp";

/** Limite de FR-021, igual ao do núcleo (`file::MAX_BODY_CHARS`). */
export const MAX_BODY_CHARS = 10_000;

/** Caractere que, logo antes do `@`, indica e-mail ou palavra (não é menção). */
const WORD_BEFORE = /[\p{L}\p{N}_.-]/u;

/** `@` seguido do começo de um nome, até o cursor. */
const TYPED_MENTION = /@[^@{}\n]{0,100}$/u;

/** Sugestões de `@nome` com os nomes conhecidos no projeto (`known_names`). */
export function mentionSource(names: () => Promise<string[]>): CompletionSource {
  return async (context) => {
    const typed = context.matchBefore(TYPED_MENTION);
    if (!typed) return null;
    const before = typed.from > 0 ? context.state.sliceDoc(typed.from - 1, typed.from) : "";
    if (before && WORD_BEFORE.test(before)) return null;
    const list = await names();
    const options: Completion[] = list.map((name) => ({
      label: `@${name}`,
      apply: `@{${name}}`,
      type: "variable",
    }));
    return { from: typed.from, options, validFor: /^@[^@{}\n]*$/u };
  };
}

const mentionMarks = new MatchDecorator({
  regexp: /@\{[^{}\n]+\}/gu,
  decoration: Decoration.mark({ class: "cm-mention" }),
});

const highlightMentions = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = mentionMarks.createDeco(view);
    }
    update(update: ViewUpdate) {
      this.decorations = mentionMarks.updateDeco(update, this.decorations);
    }
  },
  { decorations: (v) => v.decorations },
);

/** Número no formato brasileiro (10.000), sem depender do ICU do ambiente. */
const thousands = (n: number) => String(n).replace(/\B(?=(\d{3})+(?!\d))/g, ".");

export interface ComposerOptions {
  /** Nome acessível da caixa (ex.: "Comentário", "Resposta"). */
  label: string;
  knownNames: () => Promise<string[]>;
  /** Grava a mensagem no núcleo; rejeita com o erro do núcleo. */
  submit: (body: string) => Promise<void>;
  placeholder?: string;
  sendLabel?: string;
}

export interface ComposerHandle {
  readonly element: HTMLElement;
  readonly view: EditorView;
  value(): string;
  focus(): void;
  /** Espera o envio em curso, se houver (testes e quem fecha a caixa). */
  submitting(): Promise<void>;
  destroy(): void;
}

export function mountComposer(parent: HTMLElement, opts: ComposerOptions): ComposerHandle {
  const doc = parent.ownerDocument;
  const element = doc.createElement("div");
  element.className = "review-composer";
  const input = doc.createElement("div");
  input.className = "review-composer-input";
  const bar = doc.createElement("div");
  bar.className = "review-composer-bar";
  const status = doc.createElement("span");
  status.className = "review-composer-status";
  status.setAttribute("role", "status");
  const sendButton = doc.createElement("button");
  sendButton.type = "button";
  sendButton.className = "review-composer-send btn primary sm";
  sendButton.textContent = opts.sendLabel ?? "Enviar";
  const error = doc.createElement("p");
  error.className = "ws-field-error";
  error.setAttribute("role", "alert");
  error.hidden = true;
  bar.append(status, sendButton);
  element.append(input, bar, error);
  parent.append(element);

  let pending: Promise<void> | null = null;
  let destroyed = false;

  const length = (text: string) => [...text.trim()].length;

  function refresh() {
    const n = length(view.state.doc.toString());
    const tooLong = n > MAX_BODY_CHARS;
    status.textContent = tooLong
      ? `A mensagem tem ${thousands(n)} caracteres; o limite é ${thousands(MAX_BODY_CHARS)}.`
      : "";
    status.classList.toggle("is-warning", tooLong);
    sendButton.disabled = pending !== null || n === 0 || tooLong;
  }

  function send(): Promise<void> {
    if (pending) return pending;
    const body = view.state.doc.toString();
    const n = length(body);
    if (n === 0 || n > MAX_BODY_CHARS) return Promise.resolve();
    error.hidden = true;
    pending = (async () => {
      try {
        await opts.submit(body);
        if (!destroyed) {
          view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: "" } });
        }
      } catch (err) {
        error.textContent = toIpcError(err).message;
        error.hidden = false;
      } finally {
        pending = null;
        if (!destroyed) refresh();
      }
    })();
    refresh();
    return pending;
  }

  const sendCommand = () => {
    void send();
    return true;
  };

  const extensions: Extension[] = [
    history(),
    EditorView.lineWrapping,
    EditorView.contentAttributes.of({ "aria-label": opts.label, "aria-multiline": "true" }),
    placeholder(opts.placeholder ?? "Escreva… use @ para mencionar"),
    autocompletion({ override: [mentionSource(opts.knownNames)], icons: false }),
    highlightMentions,
    keymap.of([
      { key: "Mod-Enter", run: sendCommand },
      { key: "Ctrl-Enter", run: sendCommand },
      ...completionKeymap,
      ...defaultKeymap,
      ...historyKeymap,
    ]),
    EditorView.updateListener.of((update) => {
      if (update.docChanged) refresh();
    }),
  ];
  const nonce = styleNonce(doc);
  if (nonce) extensions.push(EditorView.cspNonce.of(nonce));

  const view = new EditorView({ parent: input, state: EditorState.create({ extensions }) });
  sendButton.addEventListener("click", () => void send());
  refresh();

  return {
    element,
    view,
    value: () => view.state.doc.toString(),
    focus: () => view.focus(),
    submitting: () => pending ?? Promise.resolve(),
    destroy() {
      destroyed = true;
      view.destroy();
      element.remove();
    },
  };
}
