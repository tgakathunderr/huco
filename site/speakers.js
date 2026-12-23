// Works out which line of a program said each thing it said, so that the film can
// point at the line while it runs.

const escaped = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** A line that says something, or asks: `{ line, asks, fits, exact }`. */
function speaker(source, line) {
  const asks = source.match(/answer to "([^"]*)"/);
  if (asks) return { line, asks: true, ...pattern(asks[1], '.*') };
  const says = source.match(/^(?:.*: )?\s*say (.*?)(?:\s+--.*)?$/);
  if (!says) return null;
  const text = says[1].match(/^"([^"]*)"$/);
  return { line, asks: false, ...(text ? pattern(text[1], '') : { fits: /^/, exact: 0 }) };
}

function pattern(text, rest) {
  const fixed = text.split(/\{[^}]*\}/);
  return { fits: new RegExp(`^${fixed.map(escaped).join('.*')}${rest}$`), exact: fixed.join('').length, prompt: text };
}

/**
 * For each thing said, `{ line, typedFrom }`: the program's line (from 0), and for a
 * question where the typed answer starts. `action.lines` (from 1) is for programs
 * where this can't tell; `action.stopsAt` is the line a failure stops at.
 */
export function speakers(code, action) {
  const lines = code.split('\n');
  const all = lines.map(speaker).filter(Boolean);
  let last = -1;
  const found = action.run.map((text, i) => {
    if (action.lines) return { line: action.lines[i] - 1 };
    const fitting = all.filter(({ fits }) => fits.test(text));
    const most = Math.max(...fitting.map(({ exact }) => exact));
    const best = fitting.filter(({ exact }) => exact === most);
    const next = best.find(({ line }) => line > last) ?? best[0];
    if (!next) return { line: Math.min(i, lines.length - 1) };
    last = next.line;
    return { line: next.line, typedFrom: next.asks ? next.prompt.length : undefined };
  });
  return action.stops ? [...found, { line: action.stopsAt - 1 }] : found;
}
