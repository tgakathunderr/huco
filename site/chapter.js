// The course page: the list of chapters, and the chapter named in the address.
import { CHAPTERS, PARTS } from './course/index.js';
import { makeFilm } from './film.js';
import './player.js';
import { element, readDone, rich, showSteps } from './steps.js';

const storeOf = (film) => `huco-course-${film.id}`;
const wanted = new URLSearchParams(location.search).get('chapter');
const current = CHAPTERS.find(({ film }) => film.id === wanted) ?? CHAPTERS[0];
const addressOf = ({ film }) => `?chapter=${film.id}`;

function link(text, href) {
  const made = element('a', '', text);
  made.href = href;
  return made;
}

async function showChapter({ film: chapter, number, title }) {
  document.querySelector('h1').textContent = title;
  document.querySelector('.which').textContent = `Chapter ${number} of ${CHAPTERS.length}`;
  document.title = `${title} · Learn HUCO`;
  if (chapter.link) document.querySelector('.below').append(link(...chapter.link));
  const next = CHAPTERS[number];
  if (next) document.querySelector('.next').append('Next: ', link(`${next.number}. ${next.title}`, addressOf(next)));
  const count = document.querySelector('.progress');
  showSteps(document.querySelector('.steps'), chapter.steps, storeOf(chapter), (done) => {
    count.textContent = `${done} of ${chapter.steps.length} done`;
  });
  try {
    const response = await fetch(`course/${chapter.id}.json`);
    if (!response.ok) throw new Error(String(response.status));
    const { lengths } = await response.json();
    await document.fonts.ready;
    document.querySelector('huco-film').show(makeFilm(chapter, lengths), `course/${chapter.id}.m4a`, title);
  } catch {
    document.querySelector('huco-film').textContent = 'The video could not be loaded. Reload the page to try again.';
  }
}

function chapterRow({ film, number, title, learn }) {
  const name = link(title, addressOf({ film }));
  if (number === current.number) name.setAttribute('aria-current', 'page');
  const finished = readDone(storeOf(film)).size >= film.steps.length;
  return element('li', '', element('b', '', String(number)), element('div', '', name, element('p', '', ...rich(learn))), element('span', 'state', finished ? 'Done' : ''));
}

let first = 0;
for (const part of PARTS) {
  const rows = CHAPTERS.slice(first, first += part.chapters.length).map(chapterRow);
  document.querySelector('.parts').append(element('section', 'part', element('div', '', element('h3', '', part.title), element('p', '', part.text)), element('ol', '', ...rows)));
}
showChapter(current);
