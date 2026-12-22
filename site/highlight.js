// Colours HUCO for the editor. Only colours: the letters keep their size, so the
// text drawn here lies exactly under what is typed.

const KEYWORDS = new Set((
  'set let be add subtract multiply divide remove say write if otherwise while repeat for each depending on try fail fails '
  + 'return stop skip check do test use private to find decide giving and or else not is plus minus times divided followed by as of in item '
  + 'new list map empty true false nothing it with from more less greater equal than at least most contains does contain has can '
  + 'forever answer changing default that'
).split(' '));

const TOKENS = /(--[^\n]*)|("(?:\\.|[^"\\\n])*"?)|(\d+(?:\.\d+)?)|([A-Za-z][\w-]*)|([\s\S])/g;

/** Splits a program into `[kind, text]` pairs; kinds are CSS classes, or ''. */
export function tokens(source) {
  const out = [];
  const push = (kind, text) => {
    const last = out[out.length - 1];
    if (last && last[0] === kind) last[1] += text;
    else out.push([kind, text]);
  };
  for (const [, comment, text, number, word, other] of source.matchAll(TOKENS)) {
    if (comment) push('comment', comment);
    else if (text) for (const part of text.split(/(\{[^}]*\})/)) { if (part) push(part.startsWith('{') ? 'hole' : 'text', part); }
    else if (number) push('number', number);
    else if (word) push(KEYWORDS.has(word) ? 'keyword' : /^[A-Z]/.test(word) ? 'type' : '', word);
    else push('', other);
  }
  return out;
}

/** Draws a program into `element`, with a wavy line under each problem. */
export function draw(element, source, problems = []) {
  const marks = problems.map((p) => {
    const lines = source.split('\n');
    const start = lines.slice(0, p.line - 1).reduce((n, line) => n + line.length + 1, 0) + p.column - 1;
    return [start, start + p.length];
  });
  const marked = (at) => marks.some(([from, to]) => at >= from && at < to);
  const nodes = [];
  let at = 0;
  for (const [kind, text] of tokens(source)) {
    let run = '';
    const flush = (wrong) => {
      if (run) {
        const span = document.createElement('span');
        span.className = wrong ? `${kind} wrong` : kind;
        span.textContent = run;
        nodes.push(span);
      }
      run = '';
    };
    for (let i = 0; i < text.length; i++, at++) {
      run += text[i];
      if (i + 1 === text.length || marked(at) !== marked(at + 1)) flush(marked(at));
    }
  }
  // The last line needs something in it to have a height.
  element.replaceChildren(...nodes, document.createTextNode('\n'));
}
