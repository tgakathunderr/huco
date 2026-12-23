// The course: every chapter shows only what HUCO really does.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { CHAPTERS } from '../course/index.js';
import { createEngine, newSession } from '../engine.js';
import { speakers } from '../speakers.js';
import { captionAt, makeFilm, sceneAt, shared, soundsOf, typedText } from '../film.js';

const here = (path) => new URL(`../${path}`, import.meta.url);
const HUCO = here(`../compiler/target/release/huco${process.platform === 'win32' ? '.exe' : ''}`);
const WIDEST = 61; // letters in a line, so that it can be read on a phone
const TALLEST = 16; // lines
const engine = createEngine(new WebAssembly.Module(readFileSync(here('huco.wasm'))), { pause() {} });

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

const isCommand = (code) => /^huco /.test(code);
const isAddress = (code) => /^http:/.test(code);
const plain = (text) => text.replace(/\r/g, '').trimEnd();

/** What a `huco` command says about the chapter's files, or a web page it serves. */
async function real(chapter, code) {
  const folder = mkdtempSync(join(tmpdir(), 'huco-course-'));
  try {
    for (const [name, text] of Object.entries(chapter.files)) writeFileSync(join(folder, name), text);
    const [, ...words] = code.split('\n').at(-1).split(' ');
    const env = { ...process.env, HUCO_SEED: '7' };
    if (isCommand(code)) return plain(spawnSync(fileURLToPath(HUCO), words, { cwd: folder, env, encoding: 'utf8' }).stdout);
    const server = spawn(fileURLToPath(HUCO), ['run', 'main.huco'], { cwd: folder, env, stdio: 'ignore' });
    try {
      for (let i = 0; i < 100; i++) {
        const answer = await fetch(code).catch(() => null);
        if (answer) return plain(await answer.text());
        await new Promise((resolve) => { setTimeout(resolve, 50); });
      }
      return 'no answer';
    } finally {
      server.kill();
      await new Promise((resolve) => { server.on('exit', resolve); });
    }
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

const asNote = (text) => text.replace(/^empty (list|map|set)$/, '').replace(/^(list|map|set) of /, '').replace(/"/g, '').replace(/ to /g, ': ').split(/, | and /).join('|');

/** Every value `name` has while a program runs, found by saying it after each line about it. */
function valuesOf(code, name, typed) {
  const word = name.split(' ').at(-1);
  const about = new RegExp(`(^|[^\\w-])${word}($|[^\\w-])`);
  const lines = code.split('\n').flatMap((line) => {
    const indent = line.match(/^ */)[0];
    if (!about.test(line) || /^\s*(say|return|if|otherwise|while|write|fail)\b/.test(line)) return [line];
    if (line.endsWith(':')) return /^\s*(to|for each)\b/.test(line) ? [line, `${indent}    say "~{${name}}"`] : [line];
    return [line, `${indent}say "~{${name}}"`];
  });
  const { output, state, text } = play(lines.join('\n'), typed);
  assert.ok(output || state === 'finished', text);
  return output.split('\n').filter((line) => line.includes('~')).map((line) => asNote(line.slice(line.indexOf('~') + 1)));
}

function checkNotes(code, keep, typed) {
  for (const [name, value] of keep ?? []) {
    const had = valuesOf(code, name, typed);
    const shown = Array.isArray(value) ? value.join('|') : String(value);
    assert.ok(had.includes(shown), `${name} is never ${shown}, only ${had.join(' / ')}`);
  }
}

async function checkRun(t, chapter, code, action) {
  if (isCommand(code) || isAddress(code)) {
    if (!existsSync(HUCO)) return t.diagnostic(`not checked, HUCO isn't built: ${code}`);
    return assert.equal(await real(chapter, code), action.run.join('\n'));
  }
  const { output, state, text } = play(code, action.typed);
  assert.equal(output, action.run.map((line) => `${line}\n`).join(''));
  assert.equal(state, action.stops ? 'problem' : 'finished', text);
  if (action.stops) {
    assert.ok(text.includes(action.stops), text);
    // Running out of depth is the one stop that names no line.
    if (!text.includes('too deeply')) assert.ok(text.includes(`stopped at line ${action.stopsAt} `), text);
  }
  for (const keep of action.keeps ?? []) checkNotes(code, keep, action.typed);
}

function checkProblem(code, action) {
  const [problem] = engine.check(code);
  assert.ok(problem, `HUCO finds nothing wrong in:\n${code}`);
  const lines = code.split('\n');
  assert.equal(lines[problem.line - 1].slice(problem.column - 1, problem.column - 1 + problem.length), action.problem);
  assert.equal(problem.help ?? problem.message, action.help);
  assert.equal(action.line ?? lines.findIndex((line) => line.includes(action.problem)) + 1, problem.line, 'the line that is marked');
}

for (const { film: chapter } of CHAPTERS.filter(({ film }) => film)) {
  const timing = here(`course/${chapter.id}.json`);
  const spoken = existsSync(timing);
  const lengths = spoken ? JSON.parse(readFileSync(timing, 'utf8')).lengths : chapter.beats.map(({ say }) => say.length / 15);
  const film = makeFilm(chapter, lengths);

  test(`${chapter.id}: what the computer says is what HUCO says`, async (t) => {
    let code = '';
    let last = null;
    for (const action of film.actions) {
      if (action.run) await checkRun(t, chapter, code, action);
      if (action.problem) checkProblem(code, action);
      code = action.type ?? action.swap ?? code;
      if ('type' in action || 'swap' in action) last = null;
      if (action.run) last = action;
      if (action.keep) checkNotes(code, action.keep, action.typed ?? last?.typed);
      if (action.spot) assert.ok(code.includes(action.spot), `${action.spot} is on the screen`);
      assert.ok(code.split('\n').length <= TALLEST, `too many lines:\n${code}`);
      for (const line of code.split('\n')) assert.ok(line.length <= WIDEST, `too long: ${line}`);
    }
  });

  test(`${chapter.id}: the voice and the script belong together`, () => {
    assert.ok(spoken, 'run course/voice.mjs');
    assert.equal(lengths.length, chapter.beats.length);
    assert.ok(lengths.every((length) => length > 0.4 && length < 20));
    assert.ok(existsSync(here(`course/${chapter.id}.m4a`)));
  });

  test(`${chapter.id}: nothing overlaps, and every moment can be shown`, () => {
    for (const [i, action] of film.actions.entries()) assert.ok(i === 0 || action.start >= film.actions[i - 1].end - 1e-9);
    for (let t = 0; t < film.length; t += 0.05) assert.equal(typeof sceneAt(film, t).code, 'string');
    assert.ok(soundsOf(film).every(([at]) => at >= 0 && at < film.length));
    assert.equal(captionAt(film, 0.1), chapter.beats[0].say);
  });

  for (const step of chapter.steps) {
    test(`${chapter.id}, practice: ${step.title}`, () => {
      const answer = play(step.answer, step.typed);
      assert.equal(answer.state, step.stops ? 'problem' : 'finished', answer.text);
      assert.ok(step.done(answer), 'the model answer finishes the task');
      assert.ok(!step.done(play(step.source, step.typed)), 'running it unchanged does not');
    });
  }
}

test('the line that said something is found, also in a loop', () => {
  const code = 'repeat 2 times:\n    say "Hi {name}"\n    say name\nset x to the answer to "Age? " as Integer';
  const run = ['Hi Ada', 'Ada', 'Hi Ada', 'Ada', 'Age? 12'];
  assert.deepEqual(speakers(code, { run }).map(({ line }) => line), [1, 2, 1, 2, 3]);
  assert.equal(speakers(code, { run })[4].typedFrom, 5);
  assert.deepEqual(speakers(code, { run: [], stops: 'No.', stopsAt: 3 }), [{ line: 2 }]);
});

test('typing changes only what is different', () => {
  assert.deepEqual(shared('say "a"', 'say "bc"'), { start: 5, end: 1 });
  assert.equal(typedText('say "a"', 'say "bc"', 0).text, 'say "a"');
  assert.equal(typedText('say "a"', 'say "bc"', 0.04).text, 'say ""');
  assert.equal(typedText('say "a"', 'say "bc"', 9).text, 'say "bc"');
});

test('a cue that is not in the line is a mistake in the script', () => {
  assert.throws(() => makeFilm({ beats: [{ say: 'Hello.', do: [{ at: 'bye', spot: 'x' }] }] }, [1]), /is not in/);
});
