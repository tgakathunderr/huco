// Runs HUCO's WebAssembly build (compiler/playground). Used by worker.js, and by
// the tests in Node.
//
// WebAssembly can't stop and wait for the person to type. When a program asks for
// input that isn't there yet, the run is dropped; once they answer, the program
// runs again from the start with every answer so far. The same seed and the same
// clock readings make the second run repeat the first, and output already shown
// is left out.

/** Thrown out of a run that needs input nobody has typed yet. */
class NeedsInput extends Error {}

const TOO_DEEP = 'The program stopped: phrases called each other too deeply for the browser. (Downloaded HUCO allows 10,000 calls at once.)';
const BROKEN = 'HUCO itself stopped working on this program. That is a bug in HUCO, not in your program: please report it.';

/** What one program run keeps between its attempts. */
export function newSession(source, seed = Math.floor(Math.random() * 2 ** 31)) {
  return { source, seed, answers: [], clocks: [], shown: 0 };
}

/** Browsers have a limit on nested calls; Firefox reports it with an error of its own. */
const isTooDeep = (error) => error instanceof RangeError || /too much recursion/.test(error?.message);

export function createEngine(module, { pause = busyWait } = {}) {
  const encoder = new TextEncoder();

  /** Calls one of HUCO's functions in a fresh instance; gives `{ kind, text }`. */
  function call(name, source, extra, host) {
    let memory;
    let answer = { kind: 1, text: BROKEN };
    const bytes = (ptr, len) => new Uint8Array(memory.buffer, ptr, len);
    const imports = {
      write: (ptr, len) => host.write(bytes(ptr, len)),
      read: (ptr, len) => host.read(bytes(ptr, len)),
      result: (kind, ptr, len) => { answer = { kind, text: new TextDecoder().decode(bytes(ptr, len)) }; },
      clock: () => host.clock(),
      pause: (seconds) => host.pause(seconds),
    };
    const { exports } = new WebAssembly.Instance(module, { huco: imports });
    memory = exports.memory;
    const text = encoder.encode(source);
    const ptr = exports.huco_alloc(text.length);
    bytes(ptr, text.length).set(text);
    exports[name](ptr, text.length, ...extra);
    return answer;
  }

  const silent = { write() {}, read: () => 0, clock: () => Date.now() / 1000, pause() {} };

  return {
    /** The program's problems: `[{ line, column, length, message, help, warning }]`. */
    check: (source) => {
      try {
        return JSON.parse(call('huco_check', source, [], silent).text);
      } catch {
        return [];
      }
    },

    /** `{ ok, text }`: the program laid out the standard way, or why it can't be. */
    format: (source) => {
      const { kind, text } = call('huco_format', source, [], silent);
      return { ok: kind === 0, text };
    },

    /**
     * Runs a session as far as it goes, giving new output to `show`. Gives
     * `{ state: 'finished' | 'problem' | 'input', text }`.
     */
    run(session, show) {
      const decoder = new TextDecoder();
      const typed = encoder.encode(session.answers.map((a) => `${a}\n`).join(''));
      let readTo = 0;
      let ticks = 0;
      let made = 0;
      const host = {
        write(chunk) {
          const text = decoder.decode(chunk, { stream: true });
          const fresh = text.slice(Math.max(0, session.shown - made));
          made += text.length;
          if (fresh) {
            session.shown = made;
            show(fresh);
          }
        },
        read(into) {
          if (readTo >= typed.length) throw new NeedsInput();
          const part = typed.subarray(readTo, readTo + into.length);
          into.set(part);
          readTo += part.length;
          return part.length;
        },
        clock() {
          if (ticks === session.clocks.length) session.clocks.push(Date.now() / 1000);
          return session.clocks[ticks++];
        },
        // Time already waited isn't waited again: only once the output is new.
        pause(seconds) {
          if (made >= session.shown && readTo >= typed.length) pause(seconds);
        },
      };
      try {
        const { kind, text } = call('huco_run', session.source, [session.seed], host);
        return { state: kind === 0 ? 'finished' : 'problem', text };
      } catch (error) {
        if (error instanceof NeedsInput) return { state: 'input', text: '' };
        return { state: 'problem', text: isTooDeep(error) ? TOO_DEEP : BROKEN };
      }
    },
  };
}

function busyWait(seconds) {
  const until = performance.now() + seconds * 1000;
  while (performance.now() < until);
}
