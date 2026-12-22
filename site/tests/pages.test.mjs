// The lesson, the front page's examples, links and colouring.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { createEngine, newSession } from '../engine.js';
import { EXAMPLES } from '../examples.js';
import { tokens } from '../highlight.js';
import { STEPS } from '../lesson.js';
import { programFromLink, programToLink } from '../share.js';

const engine = createEngine(new WebAssembly.Module(readFileSync(new URL('../huco.wasm', import.meta.url))), { pause() {} });

function play(source, typed = []) {
  const session = newSession(source, 7);
  const waiting = [...typed];
  let output = '';
  for (;;) {
    const { state, text } = engine.run(session, (t) => { output += t; });
    if (state !== 'input' || !waiting.length) return { state, text, output, source };
    session.answers.push(waiting[0]);
    output += `${waiting.shift()}\n`;
  }
}

for (const [i, step] of STEPS.entries()) {
  test(`lesson step ${i + 1}: ${step.title}`, () => {
    assert.deepEqual(engine.check(step.source), [], 'its program has no problems');
    const answer = play(step.answer, step.typed);
    assert.equal(answer.state, 'finished', answer.text);
    assert.ok(step.done(answer), 'the model answer finishes the task');
    if (i < STEPS.length - 1) assert.ok(!step.done(play(step.source, step.typed)), 'running it unchanged does not');
  });
}

for (const { name, source } of EXAMPLES) {
  test(`front page example: ${name}`, () => {
    assert.deepEqual(engine.check(source), []);
    assert.notEqual(play(source).state, 'problem');
    assert.deepEqual(engine.format(source), { ok: true, text: `${source}\n` }, 'it is laid out the standard way');
  });
}

test('a program survives a link', () => {
  const source = 'say "Olá, {name}! ✓"\n';
  assert.equal(programFromLink(programToLink(source)), source);
  assert.match(programToLink('?>?>~~~'), /^#program=[\w-]+$/);
});

test('a broken link is ignored', () => {
  for (const hash of ['', '#speed', '#program=%%%', '#program=_w']) assert.equal(programFromLink(hash), null);
});

test('colouring keeps every letter', () => {
  const source = 'set x to 5 -- note\nsay "a {x} b" and Text\nsay "open';
  assert.equal(tokens(source).map(([, text]) => text).join(''), source);
  assert.deepEqual(tokens('say "a{x}"'), [['keyword', 'say'], ['', ' '], ['text', '"a'], ['hole', '{x}'], ['text', '"']]);
});
