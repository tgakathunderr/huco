// Speaks a chapter with Melfield and writes site/course/ID.m4a and ID.json.
//
//   node course/voice.mjs 01-say [voice]
//
// Melfield must be listening: turn on Settings > Advanced > local api in the app, or
// run `melfield serve`. MELFIELD_URL is for another address.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { makeFilm, soundsOf } from '../site/film.js';

const RATE = 48000;
const PACE = 175; // words a minute, before the pauses: calm enough for somebody new to all this
const SLOWEST = 0.8; // slower than this, a voice sounds stretched
const AT_ONCE = 2; // the most Melfield speaks at the same time
const VOLUME = { key: 0.05, pop: 0.16, low: 0.16, whoosh: 0.07 };
const MELFIELD = process.env.MELFIELD_URL ?? 'http://127.0.0.1:5150';
const [id, voice = 'eve'] = process.argv.slice(2);
if (!id) throw new Error('Use: node course/voice.mjs CHAPTER [VOICE]');
const out = (name) => fileURLToPath(new URL(`../site/course/${name}`, import.meta.url));
const { default: chapter } = await import(new URL(`../site/course/${id}.js`, import.meta.url));

/** A sound file as numbers from -1 to 1, without the silence around the words. */
function samples(path, tempo = 1) {
  const trim = 'silenceremove=start_periods=1:start_threshold=-45dB,areverse,silenceremove=start_periods=1:start_threshold=-45dB,areverse';
  const raw = execFileSync('ffmpeg', ['-v', 'error', '-i', path, '-af', `${trim},atempo=${tempo}`, '-ar', RATE, '-ac', '1', '-f', 'f32le', '-'], { maxBuffer: 1 << 28 });
  return new Float32Array(raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.length));
}

async function speak(input) {
  const response = await fetch(`${MELFIELD}/v1/audio/speech`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ model: 'tts-1', voice, input, response_format: 'wav' }),
  }).catch(() => { throw new Error(`Melfield isn't listening on ${MELFIELD}.`); });
  if (!response.ok) throw new Error(`Melfield: ${await response.text()}`);
  return Buffer.from(await response.arrayBuffer());
}

/** How the voice should read a line: it doesn't know every name. */
const aloud = ({ say, voice }) => voice ?? say.replaceAll('HUCO', 'hyooko').replaceAll('JSON', 'Jason');

/** Small sounds, made here so that nobody else's recording is needed. */
const SOUNDS = {
  key: (s, i) => Math.sin(i * 12.9898) * Math.exp(-s * 260),
  pop: (s) => Math.sin(2 * Math.PI * (520 * s + 900 * s * s)) * Math.exp(-s * 22),
  low: (s) => Math.sin(2 * Math.PI * (210 * s - 160 * s * s)) * Math.exp(-s * 9),
  whoosh: (s, i) => Math.sin(i * 78.233 + Math.sin(i) * 43.7) * Math.sin(Math.min(1, s / 0.6) * Math.PI) ** 2 * 0.5,
};

const folder = mkdtempSync(join(tmpdir(), 'huco-voice-'));
const take = (i) => join(folder, `${i}.wav`);
try {
  const waiting = [...chapter.beats.entries()];
  await Promise.all(Array.from({ length: AT_ONCE }, async () => {
    for (let next = waiting.shift(); next; next = waiting.shift()) writeFileSync(take(next[0]), await speak(aloud(next[1])));
  }));
  // Voices talk at different speeds, and not all can be told to slow down.
  const minutes = chapter.beats.reduce((sum, _, i) => sum + samples(take(i)).length, 0) / RATE / 60;
  const words = chapter.beats.reduce((sum, beat) => sum + beat.say.split(' ').length, 0);
  const tempo = Math.min(1, Math.max(SLOWEST, PACE / (words / minutes)));
  const spoken = chapter.beats.map((_, i) => samples(take(i), tempo));
  const lengths = spoken.map((s) => Number((s.length / RATE).toFixed(3)));
  const film = makeFilm(chapter, lengths);
  const mixed = new Float32Array(Math.ceil(film.length * RATE));
  spoken.forEach((s, i) => s.forEach((x, n) => { mixed[Math.round(film.beats[i].start * RATE) + n] += x; }));
  for (const [at, kind] of soundsOf(film)) {
    const from = Math.round(at * RATE);
    for (let n = 0; n < 0.6 * RATE && from + n < mixed.length; n++) mixed[from + n] += SOUNDS[kind](n / RATE, n) * VOLUME[kind];
  }
  const raw = join(folder, 'all.f32');
  writeFileSync(raw, Buffer.from(mixed.buffer));
  execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'f32le', '-ar', RATE, '-ac', '1', '-i', raw, '-af', 'loudnorm=I=-16:TP=-1.5', '-ar', RATE, '-c:a', 'aac', '-b:a', '64k', '-movflags', '+faststart', out(`${id}.m4a`)]);
  writeFileSync(out(`${id}.json`), `${JSON.stringify({ voice, lengths })}\n`);
  process.stdout.write(`${id}: ${film.length.toFixed(1)} s, ${Math.round(words / minutes)} words a minute played at ${tempo.toFixed(2)}, ${readFileSync(out(`${id}.m4a`)).length} bytes\n`);
} finally {
  rmSync(folder, { recursive: true, force: true });
}
