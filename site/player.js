// The <huco-film> element: plays a chapter. The sound is the clock, and the picture
// is drawn for wherever the sound is.
import { captionAt } from './film.js';
import { drawFrame, HEIGHT, WIDTH } from './draw.js';

const SKIP = 5;
const TEMPLATE = `
  <canvas width="${WIDTH}" height="${HEIGHT}" role="img"></canvas>
  <p class="caption"></p>
  <div class="controls">
    <button type="button" class="play">Play</button>
    <input type="range" min="0" step="0.1" value="0" aria-label="Where in the video">
    <span class="clock"></span>
  </div>
  <p class="advice" role="status"></p>`;

const clock = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;

class HucoFilm extends HTMLElement {
  #film;
  #sound = new Audio();

  /** `film` is from makeFilm, `sound` the address of its sound. */
  show(film, sound, title) {
    this.#film = film;
    this.innerHTML = TEMPLATE;
    this.canvas = this.querySelector('canvas');
    this.canvas.setAttribute('aria-label', `Video: ${title}. The words below it are what is said.`);
    this.range = this.querySelector('input');
    this.range.max = film.length;
    this.#sound.preload = 'metadata';
    this.#sound.src = sound;
    this.querySelector('.play').addEventListener('click', () => this.#toggle());
    this.canvas.addEventListener('click', () => this.#toggle());
    this.range.addEventListener('input', () => this.#seek(Number(this.range.value)));
    this.addEventListener('keydown', (event) => this.#key(event));
    for (const name of ['play', 'pause', 'ended']) this.#sound.addEventListener(name, () => this.#changed());
    this.#sound.addEventListener('error', () => { this.querySelector('.advice').textContent = 'The sound could not be loaded. Reload the page to try again.'; });
    this.#draw();
  }

  get time() {
    return this.#sound.currentTime;
  }

  #seek(t) {
    this.#sound.currentTime = Math.min(this.#film.length, Math.max(0, t));
    this.#draw(this.#sound.currentTime);
  }

  async #toggle() {
    if (!this.#sound.paused) return this.#sound.pause();
    try {
      await this.#sound.play();
    } catch {
      this.querySelector('.advice').textContent = 'Your browser could not play the sound.';
    }
  }

  #key(event) {
    if (event.target === this.range) return;
    if (event.key === 'ArrowLeft') this.#seek(this.time - SKIP);
    else if (event.key === 'ArrowRight') this.#seek(this.time + SKIP);
  }

  #changed() {
    const { ended, paused } = this.#sound;
    this.querySelector('.play').textContent = ended ? 'Play again' : paused ? 'Play' : 'Pause';
    if (!paused) this.#tick();
    if (ended) this.dispatchEvent(new CustomEvent('huco-film-end', { bubbles: true }));
  }

  #tick() {
    if (this.#sound.paused) return;
    this.#draw();
    requestAnimationFrame(() => this.#tick());
  }

  #draw(t = this.time) {
    // Before it starts, show the end of the second line: the first program, just run.
    const poster = t === 0 && this.#sound.paused ? this.#film.beats[1].end - 0.1 : t;
    drawFrame(this.canvas.getContext('2d'), this.#film, poster);
    const caption = this.querySelector('.caption');
    const words = captionAt(this.#film, t);
    if (caption.textContent !== words) caption.textContent = words;
    this.range.value = t;
    this.querySelector('.clock').textContent = `${clock(t)} / ${clock(this.#film.length)}`;
  }
}

customElements.define('huco-film', HucoFilm);
