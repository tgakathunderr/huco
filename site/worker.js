// Runs programs away from the page, so an endless loop never freezes it: the page
// stops a program by ending its worker (see runner.js).
//
// In:  { type: 'load', module }, { type: 'run', source }, { type: 'answer', text },
//      { type: 'check' | 'format', id, source }
// Out: { type: 'output', text }, { type: 'end', state, text }, { type: 'reply', id, value }
import { createEngine, newSession } from './engine.js';

const FLUSH_EVERY_MS = 40;

let engine;
let session;
let pending = '';
let lastFlush = 0;

function flush() {
  if (pending) postMessage({ type: 'output', text: pending });
  pending = '';
  lastFlush = performance.now();
}

function show(text) {
  pending += text;
  if (performance.now() - lastFlush > FLUSH_EVERY_MS) flush();
}

function pause(seconds) {
  flush();
  const until = performance.now() + seconds * 1000;
  while (performance.now() < until);
}

function proceed() {
  const { state, text } = engine.run(session, show);
  flush();
  postMessage({ type: 'end', state, text });
}

const actions = {
  load({ module }) {
    engine = createEngine(module, { pause });
  },
  run({ source }) {
    session = newSession(source);
    proceed();
  },
  answer({ text }) {
    session.answers.push(text);
    proceed();
  },
  check({ id, source }) {
    postMessage({ type: 'reply', id, value: engine.check(source) });
  },
  format({ id, source }) {
    postMessage({ type: 'reply', id, value: engine.format(source) });
  },
};

onmessage = ({ data }) => actions[data.type](data);
