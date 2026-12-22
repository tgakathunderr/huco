// Every example program must give the same output in the browser build as in
// `huco run`. Run with: node --test site/tests/
import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import { createEngine, newSession } from '../engine.js';

const here = (path) => new URL(path, import.meta.url);
const text = (path) => readFileSync(here(path), 'utf8').replaceAll('\r\n', '\n');
const engine = createEngine(new WebAssembly.Module(readFileSync(here('../huco.wasm'))), { pause() {} });

/** Runs a program, typing each answer only when it is asked for. */
function play(source, answers = [], seed = 7) {
  const session = newSession(source, seed);
  const waiting = [...answers];
  let out = '';
  for (;;) {
    const end = engine.run(session, (t) => { out += t; });
    if (end.state !== 'input' || waiting.length === 0) return { ...end, out };
    session.answers.push(waiting.shift());
  }
}

const EXAMPLES = '../../spec/examples/';
const EXPECTED = '../../compiler/tests/expected/';
// These use files, which a browser doesn't have, or test blocks, which `run` skips.
const DIFFERENT = new Set(['21-files', '25-tests']);

for (const file of readdirSync(here(EXAMPLES)).filter((f) => f.endsWith('.huco'))) {
  const name = file.replace('.huco', '');
  test(`example ${name}`, { skip: DIFFERENT.has(name) }, () => {
    const typed = existsSync(here(`${EXPECTED}${name}.in`)) ? text(`${EXPECTED}${name}.in`).trimEnd().split('\n') : [];
    const { out, text: why } = play(text(EXAMPLES + file), typed);
    assert.equal(out, text(`${EXPECTED}${name}.out`), why);
  });
}

test('asks for input one line at a time, showing nothing twice', () => {
  const { out, state } = play('set x to the answer to "One? "\nsay x\nset y to the answer to "Two? "\nsay y\n', ['a', 'é']);
  assert.equal(out, 'One? a\nTwo? é\n');
  assert.equal(state, 'finished');
});

test('random numbers stay the same while a program waits for input', () => {
  const source = 'set n to random number from 1 to 1000000\nsay n\nset x to the answer to "? "\nsay n\n';
  const lines = play(source, ['go'], 99).out.split('\n');
  assert.equal(`? ${lines[0]}`, lines[1]);
});

test('files and web pages are refused with a reason', () => {
  assert.match(play('say contents of file "x.txt"\n').text, /Files don't work in the browser/);
  assert.match(play('use web\nsay contents of url "http://x"\n').text, /doesn't work in the browser/);
});

test('deep recursion ends with a message', () => {
  const source = 'to find depth of n (Integer), giving Integer:\n    if n is 0:\n        return 0\n    return 1 + depth of (n - 1)\n\nsay depth of ';
  assert.equal(play(`${source}200\n`).out, '200\n');
  assert.match(play(`${source}9000\n`).text, /too deeply|9000/);
});

test('checks and formats', () => {
  assert.equal(engine.check('set price to 10\nsay prise\n')[0].help, 'Did you mean `price`?');
  assert.deepEqual(engine.check('say 1\n'), []);
  assert.deepEqual(engine.format('if 1 is 1:\n  say 2\n'), { ok: true, text: 'if 1 is 1:\n    say 2\n' });
});
