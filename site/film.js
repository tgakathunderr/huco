// Turns a chapter's script and the length of each spoken line into a timeline, and
// says what is on the screen at any moment. No drawing here: see draw.js.
import { speakers } from './speakers.js';

export const GAP = 0.6; // silence after each spoken line, in seconds
const LINE_TIME = 0.75; // how long running one line takes
const RUN_MOST = 6; // a program that says a lot says it faster
const TYPE_MOST = 4; // and a long edit is typed faster
const SWAP_TIME = 0.5;
const CARD_TIME = 0.7;
const END_HOLD = 3.5;
const TYPE_EACH = 0.05;
const DELETE_EACH = 0.03;

/** Where two texts differ: the length they share at the start and at the end. */
export function shared(from, to) {
  const most = Math.min(from.length, to.length);
  let start = 0;
  while (start < most && from[start] === to[start]) start++;
  let end = 0;
  while (end < most - start && from[from.length - 1 - end] === to[to.length - 1 - end]) end++;
  return { start, end };
}

function typingTime(from, to) {
  const { start, end } = shared(from, to);
  return (from.length - start - end) * DELETE_EACH + (to.length - start - end) * TYPE_EACH;
}

const saidCount = (action) => action.run.length + (action.stops ? 1 : 0);
const lineTime = (action) => Math.min(LINE_TIME, RUN_MOST / saidCount(action));

/** The text part-way through being edited, and where the cursor is. */
export function typedText(from, to, elapsed) {
  const { start, end } = shared(from, to);
  const removed = from.length - start - end;
  const tail = to.slice(to.length - end);
  const deleted = Math.min(removed, Math.floor(elapsed / DELETE_EACH));
  if (deleted < removed) {
    const cursor = start + removed - deleted;
    return { text: from.slice(0, cursor) + tail, cursor };
  }
  const typed = Math.max(0, Math.floor((elapsed - removed * DELETE_EACH) / TYPE_EACH));
  const cursor = Math.min(to.length - end, start + typed);
  return { text: to.slice(0, cursor) + tail, cursor };
}

function lengthOf(action, code) {
  if ('type' in action) return Math.min(TYPE_MOST, typingTime(code, action.type));
  if ('swap' in action) return SWAP_TIME;
  if (action.run) return saidCount(action) * lineTime(action);
  if ('card' in action) return CARD_TIME;
  return 0.4;
}

/** When, in a spoken line, an action's words come up: by how much text is before them. */
function cue(beat, action, spoken) {
  if (!action.at) return 0;
  const index = beat.say.indexOf(action.at);
  if (index < 0) throw new Error(`"${action.at}" is not in "${beat.say}"`);
  return (index / beat.say.length) * spoken;
}

/** `lengths` has the seconds each beat's spoken line takes. */
export function makeFilm(chapter, lengths) {
  let start = 0;
  let code = '';
  const actions = [];
  const beats = chapter.beats.map((beat, i) => {
    let free = start;
    for (const action of beat.do ?? []) {
      const from = Math.max(free, start + cue(beat, action, lengths[i]));
      const time = lengthOf(action, code);
      const spoken = action.run && { speakers: speakers(code, action) };
      actions.push({ ...action, ...spoken, start: from, end: from + time, before: code });
      code = action.type ?? action.swap ?? code;
      free = from + time;
    }
    const made = { say: beat.say, start, spoken: lengths[i] };
    start = Math.max(start + lengths[i], free) + GAP;
    return { ...made, end: start };
  });
  return { beats, actions, length: start - GAP + END_HOLD };
}

/** The notes after `keep`, a list of `[name, value]`: those that changed are new at `t`. */
function noted(notes, keep, t) {
  return (keep ?? []).map(([name, value]) => {
    const old = notes.find((note) => note.name === name);
    return old && String(old.value) === String(value) ? old : { name, value, since: t };
  });
}

/** A program part-way through running: what it has said, and the line it is on. */
function running(scene, action, t) {
  const each = lineTime(action);
  const count = saidCount(action);
  const line = Math.min(count - 1, Math.floor((t - action.start) / each));
  const through = (t - action.start) / each - line;
  const all = action.stops ? [...action.run, action.stops] : action.run;
  const shown = through > 0.6 ? line + 1 : line;
  scene.reading = t < action.end ? { line: action.speakers[line].line, text: all[line], through } : null;
  scene.said = all.slice(0, shown).map((text, i) => ({ text, typedFrom: action.speakers[i].typedFrom, failed: i === action.run.length, age: t - action.start - (i + 0.6) * each }));
  scene.problem = null;
  for (const [i, keep] of (action.keeps ?? []).slice(0, shown).entries()) scene.notes = noted(scene.notes, keep, action.start + (i + 0.6) * each);
}

const part = (t, action) => Math.min(1, Math.max(0, (t - action.start) / Math.max(0.001, action.end - action.start)));

/** Everything on the screen at time `t`. */
export function sceneAt(film, t) {
  const scene = { code: '', cursor: -1, fresh: 1, said: [], spot: null, spotAge: 0, reading: null, problem: null, card: null, cardShown: 0, notes: [] };
  for (const action of film.actions) {
    if (action.start > t) break;
    const p = part(t, action);
    if ('type' in action) {
      const { text, cursor } = typedText(action.before, action.type, (t - action.start) * Math.max(1, typingTime(action.before, action.type) / TYPE_MOST));
      Object.assign(scene, { code: text, cursor: p < 1 || t - action.end < 0.8 ? cursor : -1, fresh: 1, said: [], problem: null, reading: null });
    } else if ('swap' in action) {
      Object.assign(scene, { code: action.swap, cursor: -1, fresh: p, said: [], problem: null, spot: null, reading: null, notes: [] });
    } else if (action.run) {
      running(scene, action, t);
    } else if (action.problem) {
      scene.problem = { word: action.problem, line: action.line, age: t - action.start };
      scene.said = t - action.start > 0.9 ? [{ text: action.help, age: t - action.start - 0.9 }] : [];
    } else if ('keep' in action) {
      scene.notes = noted(scene.notes, action.keep, action.start);
    } else if ('spot' in action) {
      scene.spot = action.spot;
      scene.spotLine = action.line;
      scene.spotAge = t - action.start;
    } else if ('card' in action) {
      scene.cardShown = action.card ? p : 1 - p;
      if (action.card) scene.card = action.card;
    }
  }
  return scene;
}

/** The moments that make a sound, as `[seconds, kind]`. */
export function soundsOf(film) {
  return film.actions.flatMap((action) => {
    if ('type' in action) {
      const count = Math.round((action.end - action.start) / 0.09);
      return Array.from({ length: count }, (_, i) => [action.start + i * 0.09, 'key']);
    }
    if (action.run) return action.speakers.map((_, i) => [action.start + (i + 0.6) * lineTime(action), i < action.run.length ? 'pop' : 'low']);
    if (action.keep) return [[action.start, 'pop']];
    if (action.problem) return [[action.start + 0.9, 'low']];
    if ('card' in action) return [[action.start, 'whoosh']];
    return [];
  });
}

export const captionAt = (film, t) => film.beats.find((beat) => t >= beat.start && t < beat.end)?.say ?? '';
