// The <huco-playground> element: an editor, a Run button and the program's output.
//
// Events: `huco-end` with `{ state, output, source }` when a program ends, and
// `huco-edit` with `{ source }`.
import { draw } from './highlight.js';
import { checkProgram, formatProgram, startProgram } from './runner.js';

const CHECK_AFTER_MS = 500;
const MOST_OUTPUT = 100_000;
const INDENT = '    ';

const TEMPLATE = `
  <div class="editor">
    <pre class="drawn" aria-hidden="true"></pre>
    <textarea spellcheck="false" autocapitalize="off" autocomplete="off" autocorrect="off" aria-label="Your HUCO program"></textarea>
  </div>
  <p class="advice" role="status"></p>
  <div class="bar">
    <button type="button" class="run">Run</button>
    <button type="button" class="tidy">Tidy up</button>
    <button type="button" class="reset">Start over</button>
    <span class="keys">Ctrl + Enter runs it</span>
  </div>
  <div class="output" hidden>
    <div class="printed" role="log" aria-label="What the program said"></div>
    <form class="reply" hidden><input type="text" autocomplete="off" aria-label="Your answer to the program"><button>Answer</button></form>
    <p class="ending"></p>
  </div>`;

class HucoPlayground extends HTMLElement {
  #program;
  #original = '';
  #problems = [];
  #output = '';
  #checkTimer;

  connectedCallback() {
    if (this.#original) return;
    this.#original = (this.querySelector('script')?.textContent ?? '').replace(/^\n/, '').trimEnd();
    this.innerHTML = TEMPLATE;
    this.area = this.querySelector('textarea');
    this.area.addEventListener('input', () => this.#edited());
    this.area.addEventListener('keydown', (event) => this.#key(event));
    this.querySelector('.run').addEventListener('click', () => (this.#program ? this.stop() : this.run()));
    this.querySelector('.tidy').addEventListener('click', () => this.#tidy());
    this.querySelector('.reset').addEventListener('click', () => this.load(this.#original));
    this.querySelector('.reply').addEventListener('submit', (event) => this.#answer(event));
    this.#setSource(this.#original);
  }

  get source() {
    return this.area.value;
  }

  /** Puts in another program, and clears the output of the last one. */
  load(source) {
    this.#finish();
    this.#original = source;
    this.#setSource(source);
    this.querySelector('.output').hidden = true;
  }

  run() {
    this.#finish();
    this.#output = '';
    this.querySelector('.printed').textContent = '';
    this.#ending('', '');
    this.querySelector('.output').hidden = false;
    this.querySelector('.run').textContent = 'Stop';
    this.#program = startProgram(this.source, {
      onOutput: (text) => this.#print(text),
      onEnd: (state, text) => this.#ended(state, text),
    });
  }

  stop() {
    this.#finish();
    this.#ending('stopped', 'You stopped the program.');
  }

  // ----- the output -----

  #print(text) {
    const room = MOST_OUTPUT - this.#output.length;
    this.#output += text.slice(0, room);
    this.querySelector('.printed').append(text.slice(0, room));
    if (text.length <= room) return;
    this.#finish();
    this.#ending('stopped', 'The program said so much that it was stopped here.');
  }

  #ended(state, text) {
    if (state === 'input') {
      const reply = this.querySelector('.reply');
      reply.hidden = false;
      reply.querySelector('input').focus({ preventScroll: true });
      return;
    }
    this.#finish();
    const silent = state === 'finished' && !this.#output;
    this.#ending(state, silent ? 'It ran, but it never said anything. Try a `say` sentence.' : text);
    this.dispatchEvent(new CustomEvent('huco-end', { bubbles: true, detail: { state, output: this.#output, source: this.source } }));
  }

  #answer(event) {
    event.preventDefault();
    const input = this.querySelector('.reply input');
    const text = input.value;
    input.value = '';
    this.querySelector('.reply').hidden = true;
    const typed = document.createElement('b');
    typed.textContent = `${text}\n`;
    this.querySelector('.printed').append(typed);
    this.#output += `${text}\n`;
    this.#program?.answer(text);
  }

  #ending(state, text) {
    const ending = this.querySelector('.ending');
    ending.className = `ending ${state}`;
    ending.textContent = text;
  }

  #finish() {
    this.#program?.stop();
    this.#program = undefined;
    this.querySelector('.reply').hidden = true;
    this.querySelector('.run').textContent = 'Run';
  }

  // ----- the editor -----

  #setSource(source) {
    this.area.value = source;
    this.#edited();
  }

  #edited() {
    this.#problems = [];
    this.#draw();
    clearTimeout(this.#checkTimer);
    this.#checkTimer = setTimeout(() => this.#check(), CHECK_AFTER_MS);
    this.dispatchEvent(new CustomEvent('huco-edit', { bubbles: true, detail: { source: this.source } }));
  }

  #draw() {
    draw(this.querySelector('.drawn'), this.source, this.#problems);
  }

  async #check() {
    const { source } = this;
    try {
      const problems = await checkProgram(source);
      if (source !== this.source) return;
      this.#problems = problems;
    } catch {
      return; // Not loaded: running says so.
    }
    this.#draw();
    const [first] = this.#problems;
    this.querySelector('.advice').textContent = first ? `Line ${first.line}: ${first.message} ${first.help ?? ''}` : '';
  }

  async #tidy() {
    const { source } = this;
    const { ok, text } = await formatProgram(source).catch(() => ({ ok: false, text: 'HUCO could not be loaded.' }));
    if (source !== this.source) return;
    if (ok) this.#setSource(text.trimEnd());
    else this.querySelector('.advice').textContent = 'Fix the marked problem first, then it can be tidied.';
  }

  #type(text) {
    // Keeps the browser's own undo working, which changing `value` does not.
    if (!document.execCommand('insertText', false, text)) this.area.setRangeText(text, this.area.selectionStart, this.area.selectionEnd, 'end');
    this.#edited();
  }

  #key(event) {
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      this.run();
    } else if (event.key === 'Escape') {
      this.tabLeaves = true; // So the keyboard can always get out of the editor.
    } else if (event.key === 'Tab' && !event.shiftKey && !this.tabLeaves) {
      event.preventDefault();
      this.#type(INDENT);
    } else if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      const line = this.source.slice(0, this.area.selectionStart).split('\n').pop();
      this.#type(`\n${line.match(/^ */)[0]}${/:\s*$/.test(line) ? INDENT : ''}`);
    } else if (event.key === 'Backspace' && this.area.selectionStart === this.area.selectionEnd) {
      this.#outdent(event);
    }
    if (event.key !== 'Escape' && event.key !== 'Tab') this.tabLeaves = false;
  }

  /** Backspace in the spaces that start a line takes a whole step away. */
  #outdent(event) {
    const at = this.area.selectionStart;
    const line = this.source.slice(0, at).split('\n').pop();
    if (!line || line.trim() || line.length % INDENT.length) return;
    event.preventDefault();
    this.area.setSelectionRange(at - INDENT.length, at);
    if (!document.execCommand('delete')) this.area.setRangeText('', at - INDENT.length, at, 'end');
    this.#edited();
  }
}

customElements.define('huco-playground', HucoPlayground);
