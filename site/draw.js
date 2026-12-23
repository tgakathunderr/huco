// Draws a film's scene on a canvas, 1920 by 1080. The same drawing is played on the
// site and exported as a video, so it depends only on the scene and the time.
import { tokens } from './highlight.js';
import { sceneAt } from './film.js';

export const WIDTH = 1920;
export const HEIGHT = 1080;
const YELLOW = '#ffd21f';
const INK = '#14120b';
const CREAM = '#fff8d6';
const ALARM = '#a81c00';
const HUMAN = 'Georgia, "Iowan Old Style", "Noto Serif", serif';
const MACHINE = '"Cascadia Mono", "SF Mono", Consolas, "DejaVu Sans Mono", monospace';
const COLOURS = { text: '#8c2300', number: '#8c2300', hole: '#14408c', type: '#0f5132', comment: '#6b5b16' };

const HOME = { x: 1170, y: 270, w: 620, h: 560 }; // the computer
const CODE_LEFT = 130;
const CODE_WIDE = 1000;
const CODE_TALL = 900;
const SAID_SIZES = [50, 42, 36, 31]; // the biggest that fits
const NOTE = { x: 1170, y: 858, w: 620, row: 92 };

const clamp = (x) => Math.min(1, Math.max(0, x));
const smooth = (x) => { const c = clamp(x); return c * c * (3 - 2 * c); };
const settle = (x) => { const c = clamp(x); return 1 + 2.2 * (c - 1) ** 3 + 1.2 * (c - 1) ** 2; }; // goes a little too far, then back
const mix = (a, b, p) => a + (b - a) * p;

/** The code's lines, each with its words and where they are. */
function layout(ctx, code) {
  const lines = code.split('\n');
  const widest = (size) => {
    ctx.font = `${size}px ${HUMAN}`;
    return Math.max(...lines.map((line) => ctx.measureText(line).width));
  };
  const size = Math.min(112, Math.floor((112 * CODE_WIDE) / Math.max(CODE_WIDE, widest(112))), CODE_TALL / (lines.length * 1.5));
  ctx.font = `${size}px ${HUMAN}`;
  const height = size * 1.5;
  const top = HEIGHT / 2 - 10 - (lines.length * height) / 2 + height / 2;
  return {
    size,
    height,
    lines: lines.map((line, i) => ({ line, y: top + i * height, at: (n) => CODE_LEFT + ctx.measureText(line.slice(0, n)).width })),
  };
}

/** Where some words are, from line `first` (counted from 1) on: a part of each line they are on. */
function find(place, words, first = 1) {
  const lines = place.lines.map(({ line }) => line);
  const from = lines.join('\n').indexOf(words, lines.slice(0, first - 1).reduce((sum, line) => sum + line.length + 1, 0));
  if (from < 0) return [];
  let start = 0;
  return place.lines.flatMap(({ line, y, at }) => {
    const begin = Math.max(from - start, line.length - line.trimStart().length);
    const end = Math.min(from + words.length - start, line.length);
    start += line.length + 1;
    return end > begin ? [{ x: at(begin), end: at(end), y }] : [];
  });
}

/** Commands and addresses aren't HUCO, so they get no colours. */
const coloured = (line) => (/^(huco |http:)/.test(line) ? [['', line]] : tokens(line));

function drawCode(ctx, scene, place) {
  ctx.textBaseline = 'middle';
  ctx.textAlign = 'left';
  const shift = (1 - smooth(scene.fresh)) * 40;
  for (const [i, { line, y, at }] of place.lines.entries()) {
    const read = scene.reading?.line === i;
    if (read) {
      ctx.fillStyle = 'rgba(255,255,255,0.5)';
      ctx.fillRect(CODE_LEFT - 30, y - place.height / 2, (at(line.length) - CODE_LEFT + 60) * smooth(scene.reading.through * 4), place.height);
    }
    ctx.globalAlpha = smooth(scene.fresh);
    ctx.font = `${place.size}px ${HUMAN}`;
    let done = 0;
    for (const [kind, text] of coloured(line)) {
      ctx.fillStyle = COLOURS[kind] ?? INK;
      ctx.fillText(text, at(done), y + shift);
      done += text.length;
    }
    ctx.globalAlpha = 1;
  }
}

function drawCursor(ctx, scene, place, t) {
  if (scene.cursor < 0 || Math.floor(t * 3) % 2) return;
  const before = scene.code.slice(0, scene.cursor).split('\n');
  const line = place.lines[before.length - 1];
  ctx.fillStyle = INK;
  ctx.fillRect(line.at(before.at(-1).length) + 3, line.y - place.size * 0.5, 7, place.size);
}

/** Fades everything but one part of the code, and draws a line under it. */
function drawSpot(ctx, scene, place) {
  const words = scene.spot ? find(place, scene.spot, scene.spotLine) : [];
  if (!words.length) return;
  const p = smooth(scene.spotAge / 0.4);
  const half = place.height / 2;
  ctx.fillStyle = `rgba(255,210,31,${0.72 * p})`;
  for (const { line, y, at } of place.lines) {
    const own = words.find((word) => word.y === y);
    ctx.fillRect(CODE_LEFT - 10, y - half, (own ? own.x - 4 : at(line.length) + 20) - CODE_LEFT + 10, half * 2);
    if (own) ctx.fillRect(own.end + 4, y - half, at(line.length) + 20 - own.end, half * 2);
  }
  ctx.fillStyle = INK;
  const thick = Math.min(10, place.size * 0.12);
  for (const word of words) ctx.fillRect(word.x, word.y + place.size * 0.58, (word.end - word.x) * settle(scene.spotAge / 0.5), thick);
}

function drawProblem(ctx, scene, place) {
  const [word] = scene.problem ? find(place, scene.problem.word, scene.problem.line) : [];
  if (!word) return;
  const reach = word.x + (word.end - word.x) * smooth(scene.problem.age / 0.6);
  ctx.strokeStyle = ALARM;
  ctx.lineWidth = 9;
  ctx.lineCap = 'round';
  ctx.beginPath();
  for (let x = word.x; x <= reach; x += 3) ctx.lineTo(x, word.y + place.size * 0.62 + Math.sin((x - word.x) / 9) * 8);
  ctx.stroke();
}

/** The words of the line being run, on their way to the computer. */
function drawFlight(ctx, scene, place) {
  if (!scene.reading) return;
  const p = (scene.reading.through - 0.25) / 0.35;
  if (p <= 0 || p >= 1) return;
  const { line, y, at } = place.lines[scene.reading.line];
  const e = smooth(p);
  ctx.save();
  ctx.translate(mix(at(line.indexOf('"') + 1 || line.length - line.trimStart().length), HOME.x + 60, e), mix(y, HOME.y + 250, e) - Math.sin(p * Math.PI) * 130);
  ctx.scale(mix(1, 0.45, e), mix(1, 0.45, e));
  ctx.font = `${place.size}px ${HUMAN}`;
  ctx.fillStyle = COLOURS.text;
  ctx.fillText(scene.reading.text, 0, 0);
  ctx.restore();
}

function drawEyes(ctx, scene, place, box, t) {
  const line = scene.reading ? place.lines[scene.reading.line] : null;
  const typing = scene.cursor >= 0 || line || scene.spot || scene.problem;
  const lookX = typing ? -26 : Math.sin(t * 0.7) * 8;
  const lookY = line ? (line.y - HEIGHT / 2) * 0.07 : 0;
  const blink = t % 3.7 < 0.13 ? 0.1 : 1;
  const just = scene.said.length && scene.said.at(-1).age < 0.5 ? 1.18 : 1; // wide, when it speaks
  const tall = 84 * blink * (scene.problem ? 0.42 : just);
  ctx.fillStyle = YELLOW;
  for (const [i, x] of [box.x + 62, box.x + 152].entries()) {
    const uneven = scene.problem && i ? 1.7 : 1; // one eyebrow up
    ctx.fillRect(x + lookX, box.y + 112 + lookY - (tall * uneven) / 2, 44, tall * uneven);
  }
}

/** Splits text into lines that fit, each with where it starts in the text. */
function wrap(ctx, text, most) {
  const lines = [{ text: '', from: 0 }];
  const wide = (words) => ctx.measureText(words).width > most;
  let at = 0;
  for (const word of text.split(' ')) {
    const last = lines.at(-1);
    const longer = last.text ? `${last.text} ${word}` : word;
    if (last.text && wide(longer)) lines.push({ text: word, from: at });
    else last.text = longer;
    // A word that is too long for a line of its own goes on in the next one.
    for (let line = lines.at(-1); wide(line.text); line = lines.at(-1)) {
      let fits = line.text.length - 1;
      while (fits > 1 && wide(line.text.slice(0, fits))) fits -= 1;
      lines.push({ text: line.text.slice(fits), from: line.from + fits });
      line.text = line.text.slice(0, fits);
    }
    at += word.length + 1;
  }
  return lines;
}

/** What the computer has said, as big as fits; when even the smallest doesn't, the end of it. */
function drawSaid(ctx, scene, box) {
  const room = box.h - 215;
  const laid = (size) => {
    ctx.font = `${size}px ${MACHINE}`;
    return scene.said.flatMap((said) => wrap(ctx, said.text, box.w - 100).map((line) => ({ ...said, ...line })));
  };
  const size = SAID_SIZES.find((s) => laid(s).length * s * 1.5 <= room) ?? SAID_SIZES.at(-1);
  const lines = laid(size).slice(-Math.floor(room / (size * 1.5)));
  for (const [i, { text, from, age, failed, typedFrom = Infinity }] of lines.entries()) {
    const y = box.y + 225 + (i + 0.33) * size * 1.5 + (1 - settle(age / 0.35)) * 24;
    const own = Math.max(0, Math.min(text.length, typedFrom - from)); // the computer's part, before what a person typed
    ctx.globalAlpha = smooth(age / 0.15);
    ctx.fillStyle = scene.problem || failed ? '#ffb39c' : CREAM;
    ctx.fillText(text.slice(0, own), box.x + 56, y);
    ctx.fillStyle = YELLOW;
    ctx.fillText(text.slice(own), box.x + 56 + ctx.measureText(text.slice(0, own)).width, y);
  }
  ctx.globalAlpha = 1;
}

/** Each note's parts: a name, then its value, or a numbered cell for each value in a list. */
function noteParts(ctx, { name, value }, size) {
  const cells = Array.isArray(value) ? value : [value];
  ctx.font = `${size * 0.9}px ${HUMAN}`;
  const nameWide = ctx.measureText(name).width + size;
  ctx.font = `${size}px ${MACHINE}`;
  const parts = cells.map((cell) => ({ text: String(cell), wide: ctx.measureText(String(cell)).width + size * 0.8 }));
  return { nameWide, parts, wide: nameWide + parts.reduce((sum, { wide }) => sum + wide + 6, 0) };
}

/** What the computer remembers, as paper notes stuck under it. */
function drawNotes(ctx, scene, t) {
  if (!scene.notes.length) return;
  const rows = scene.notes.length;
  const tall = Math.min(NOTE.row, (HEIGHT - 24 - NOTE.y) / rows);
  const wanted = tall * 0.5;
  const widest = Math.max(...scene.notes.map((note) => noteParts(ctx, note, wanted).wide));
  const size = Math.min(wanted, (wanted * NOTE.w) / widest);
  for (const [i, note] of scene.notes.entries()) {
    const { nameWide, parts } = noteParts(ctx, note, size);
    const pop = settle((t - note.since) / 0.4);
    const y = NOTE.y + i * tall + tall / 2;
    ctx.fillStyle = INK;
    ctx.font = `${size * 0.9}px ${HUMAN}`;
    ctx.fillText(note.name, NOTE.x, y);
    ctx.font = `${size}px ${MACHINE}`;
    let x = NOTE.x + nameWide - size * 0.4;
    for (const { text, wide } of parts) {
      const high = (tall - 12) * pop;
      ctx.fillStyle = CREAM;
      ctx.fillRect(x, y - high / 2, wide, high);
      ctx.fillStyle = INK;
      ctx.globalAlpha = smooth((t - note.since) / 0.3);
      ctx.fillText(text, x + size * 0.4, y);
      ctx.globalAlpha = 1;
      x += wide + 6;
    }
  }
}

function drawCard(ctx, scene, p, last) {
  if (!scene.card || p < 0.6) return;
  const [small, big] = scene.card;
  ctx.globalAlpha = smooth((p - 0.6) / 0.4);
  ctx.fillStyle = YELLOW;
  ctx.font = `48px ${HUMAN}`;
  ctx.fillText(small, 150, 400);
  ctx.font = `bold 168px ${HUMAN}`;
  ctx.font = `bold ${Math.min(168, (168 * (WIDTH - 300)) / ctx.measureText(big).width)}px ${HUMAN}`;
  ctx.fillText(big, 142, 540);
  if (last) {
    ctx.font = `38px ${HUMAN}`;
    ctx.fillStyle = CREAM;
    ctx.fillText('tgakathunderr.github.io/huco', 150, 880);
    ctx.textAlign = 'right';
    ctx.fillText('Voice by Melfield, from UnikAI Lab', WIDTH - 150, 880);
    ctx.font = `26px ${HUMAN}`;
    ctx.fillText('Pocket TTS by Kyutai, voice from VCTK (CC BY 4.0)', WIDTH - 150, 930);
    ctx.textAlign = 'left';
  }
  ctx.globalAlpha = 1;
}

/** Draws the film at time `t`. */
export function drawFrame(ctx, film, t) {
  const scene = sceneAt(film, t);
  ctx.fillStyle = YELLOW;
  ctx.fillRect(0, 0, WIDTH, HEIGHT);
  const place = layout(ctx, scene.code);
  drawCode(ctx, scene, place);
  drawSpot(ctx, scene, place);
  drawProblem(ctx, scene, place);
  drawCursor(ctx, scene, place, t);
  drawNotes(ctx, scene, t);

  // A title card is the computer itself, grown until it fills the screen.
  const grow = smooth(scene.cardShown);
  const arrive = settle((t - 1.1) / 0.6);
  const nod = Math.sin(t * 1.6) * 5 * (1 - grow);
  const box = { x: mix(HOME.x + (1 - arrive) * 900, 0, grow), y: mix(HOME.y + nod, 0, grow), w: mix(HOME.w, WIDTH, grow), h: mix(HOME.h, HEIGHT, grow) };
  ctx.fillStyle = INK;
  ctx.fillRect(box.x, box.y, box.w, box.h);
  if (grow < 0.25) {
    ctx.save();
    ctx.globalAlpha = 1 - grow * 4;
    drawEyes(ctx, scene, place, box, t);
    ctx.restore();
    if (grow === 0) drawSaid(ctx, scene, box);
  }
  drawFlight(ctx, scene, place);
  drawCard(ctx, scene, scene.cardShown, film.length - t < 12);
}
