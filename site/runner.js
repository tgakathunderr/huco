// Loads HUCO once, then runs, checks and formats programs in workers.

let loading;

/** The compiled WebAssembly, fetched on first use. A failed load can be tried again. */
function load() {
  loading ??= fetch(new URL('./huco.wasm', import.meta.url))
    .then((response) => {
      if (!response.ok) throw new Error(`HUCO could not be loaded (${response.status}).`);
      return response.arrayBuffer();
    })
    .then((bytes) => WebAssembly.compile(bytes))
    .catch((error) => {
      loading = undefined;
      throw error;
    });
  return loading;
}

async function startWorker() {
  const module = await load();
  const worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
  worker.postMessage({ type: 'load', module });
  return worker;
}

/**
 * Starts a program. `onOutput(text)` gets its output; `onEnd(state, text)` is called
 * when it finishes (`finished`), stops with a problem (`problem`) or waits for
 * `answer(text)` (`input`). `stop()` ends it at once.
 */
export function startProgram(source, { onOutput, onEnd }) {
  let worker;
  let stopped = false;
  const stop = () => {
    stopped = true;
    worker?.terminate();
  };
  const end = (state, text) => {
    if (state !== 'input') stop();
    onEnd(state, text);
  };
  startWorker().then((started) => {
    worker = started;
    if (stopped) return worker.terminate();
    worker.onmessage = ({ data }) => {
      if (stopped) return;
      if (data.type === 'output') onOutput(data.text);
      if (data.type === 'end') end(data.state, data.text);
    };
    worker.onerror = () => { if (!stopped) end('problem', 'HUCO stopped working. Please try again.'); };
    worker.postMessage({ type: 'run', source });
  }).catch(() => { if (!stopped) end('problem', 'HUCO could not be loaded. Check your connection and try again.'); });
  return { stop, answer: (text) => worker?.postMessage({ type: 'answer', text }) };
}

let checker;
let nextId = 0;
const waiting = new Map();

async function ask(type, source) {
  checker ??= startWorker().then((worker) => {
    worker.onmessage = ({ data }) => {
      waiting.get(data.id)?.(data.value);
      waiting.delete(data.id);
    };
    return worker;
  }).catch((error) => {
    checker = undefined;
    throw error;
  });
  const worker = await checker;
  const id = nextId++;
  return new Promise((resolve) => {
    waiting.set(id, resolve);
    worker.postMessage({ type, id, source });
  });
}

export const checkProgram = (source) => ask('check', source);
export const formatProgram = (source) => ask('format', source);
