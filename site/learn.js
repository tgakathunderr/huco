// Shows the lesson, and remembers in this browser which steps are done.
import './playground.js';
import { STEPS } from './lesson.js';

const STORE = 'huco-lesson-done';

/** Text with `code` and **strong** parts, as nodes. */
function rich(text) {
  return text.split(/(`[^`]+`|\*\*[^*]+\*\*)/).filter(Boolean).map((part) => {
    if (!/^(`|\*\*)/.test(part)) return document.createTextNode(part);
    const element = document.createElement(part[0] === '`' ? 'code' : 'strong');
    element.textContent = part.replace(/^(`|\*\*)|(`|\*\*)$/g, '');
    return element;
  });
}

function element(tag, className, ...children) {
  const made = document.createElement(tag);
  if (className) made.className = className;
  made.append(...children);
  return made;
}

function readDone() {
  try {
    return new Set(JSON.parse(localStorage.getItem(STORE) ?? '[]'));
  } catch {
    return new Set(); // No storage (a private window), or not ours: start afresh.
  }
}

const done = readDone();
const progress = document.querySelector('.progress');
const finish = document.querySelector('.finish');

function showProgress() {
  progress.textContent = `${done.size} of ${STEPS.length} done`;
  finish.hidden = done.size < STEPS.length;
}

function markDone(index, section) {
  section.classList.add('done');
  done.add(index);
  try {
    localStorage.setItem(STORE, JSON.stringify([...done]));
  } catch {
    // It is still shown as done until the page closes.
  }
  showProgress();
}

function showStep(step, index) {
  const section = element('section', 'step');
  section.id = `step-${index + 1}`;
  const playground = document.createElement('huco-playground');
  const program = document.createElement('script');
  program.type = 'text/plain';
  program.textContent = step.source;
  playground.append(program);
  const hint = element('details', '', element('summary', '', 'Show me a hint'), element('p', '', ...rich(step.hint)));
  const task = element('div', 'task', element('h3', '', 'Your turn'), element('p', '', ...rich(step.task)), hint, element('p', 'praise', 'Done. That works.'));
  const words = element('div', 'words', element('h2', '', element('span', 'step-number', String(index + 1)), step.title), ...step.text.map((t) => element('p', '', ...rich(t))), task);
  section.append(words, playground);
  if (done.has(index)) section.classList.add('done');
  playground.addEventListener('huco-end', ({ detail }) => {
    if (detail.state === 'finished' && step.done(detail)) markDone(index, section);
  });
  return section;
}

document.querySelector('.steps').append(...STEPS.map(showStep));
showProgress();
