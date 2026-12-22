// Checks the colours on real HUCO, with the engine VS Code uses.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { test } from 'node:test';

const require = createRequire(import.meta.url);
const oniguruma = require('vscode-oniguruma');
const { INITIAL, Registry, parseRawGrammar } = require('vscode-textmate');
const here = (path) => new URL(path, import.meta.url);

await oniguruma.loadWASM(readFileSync(require.resolve('vscode-oniguruma/release/onig.wasm')).buffer);
const registry = new Registry({
  onigLib: Promise.resolve({
    createOnigScanner: (patterns) => new oniguruma.OnigScanner(patterns),
    createOnigString: (text) => new oniguruma.OnigString(text),
  }),
  loadGrammar: async () => parseRawGrammar(readFileSync(here('../syntaxes/huco.tmLanguage.json'), 'utf8'), 'huco.json'),
});
const grammar = await registry.loadGrammar('source.huco');

/** The innermost scope of each piece of a line. */
function scopes(line) {
  return Object.fromEntries(grammar.tokenizeLine(line, INITIAL).tokens.map((t) => [line.slice(t.startIndex, t.endIndex).trim(), t.scopes.at(-1)]));
}

test('sentences', () => {
  const found = scopes('set guess to the answer to "Hi {name}: " as Integer or else 0 -- note');
  assert.equal(found.set, 'keyword.other.huco');
  assert.equal(found.Integer, 'entity.name.type.huco');
  assert.equal(found['or else'], 'keyword.operator.huco');
  assert.equal(found['0'], 'constant.numeric.huco');
  assert.equal(found.name, 'source.huco');
  assert.equal(found['-- note'], 'comment.line.double-dash.huco');
});

test('phrases people define', () => {
  const found = scopes('to decide if n (Integer) is divisible by d (Integer):');
  assert.equal(found['decide if'], 'storage.type.function.huco');
  assert.equal(found.divisible, 'entity.name.function.huco');
  assert.equal(found.d, 'variable.parameter.huco');
});

test('comparisons are one piece', () => {
  assert.equal(scopes('if age is greater than 18:')['is greater than'], 'keyword.operator.comparison.huco');
});

test('names with a dash are names', () => {
  assert.equal(scopes('say days-of-list').hasOwnProperty('of'), false);
});

test('every word HUCO reserves is coloured', () => {
  const source = readFileSync(here('../../../compiler/src/keywords.rs'), 'utf8');
  const list = source.match(/HARD_RESERVED: &\[&str\] = &\[([\s\S]*?)\];/)[1];
  const words = [...list.matchAll(/"(\w+)"/g)].map((m) => m[1]).filter((w) => w !== 'depending');
  assert.ok(words.length > 40);
  for (const word of words) assert.notEqual(scopes(`x ${word} x`)[word], undefined, `${word} is not coloured`);
});

test('the examples are read without text running over lines', () => {
  const folder = here('../../../spec/examples/');
  for (const file of readdirSync(folder)) {
    let state = INITIAL;
    for (const line of readFileSync(new URL(file, folder), 'utf8').split(/\r?\n/)) {
      state = grammar.tokenizeLine(line, state).ruleStack;
      assert.equal(state.depth, 1, `${file}: ${line}`);
    }
  }
});
