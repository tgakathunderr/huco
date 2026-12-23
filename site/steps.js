// Shows steps to practise, each with a playground, and remembers in this browser
// which are done. The first lesson and the course's chapters both use it.
import './playground.js';

/** Text with `code` and **strong** parts, as nodes. */
export function rich(text) {
  return text.split(/(`[^`]+`|\*\*[^*]+\*\*)/).filter(Boolean).map((part) => {
    if (!/^(`|\*\*)/.test(part)) return document.createTextNode(part);
    const element = document.createElement(part[0] === '`' ? 'code' : 'strong');
    element.textContent = part.replace(/^(`|\*\*)|(`|\*\*)$/g, '');
    return element;
  });
}

export function element(tag, className, ...children) {
  const made = document.createElement(tag);
  if (className) made.className = className;
  made.append(...children);
  return made;
}

/** The numbers of the steps that are done. */
export function readDone(store) {
  try {
    return new Set(JSON.parse(localStorage.getItem(store) ?? '[]'));
  } catch {
    return new Set(); // No storage (a private window), or not ours: start afresh.
  }
}

function showStep(step, index, isDone, markDone) {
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
  if (isDone) section.classList.add('done');
  playground.addEventListener('huco-end', ({ detail }) => {
    if (detail.state !== 'finished' || !step.done(detail)) return;
    section.classList.add('done');
    markDone();
  });
  return section;
}

/** Puts `steps` into `place`. `onProgress(count)` is called now, and when one is done. */
export function showSteps(place, steps, store, onProgress) {
  const done = readDone(store);
  const markDone = (index) => {
    done.add(index);
    try {
      localStorage.setItem(store, JSON.stringify([...done]));
    } catch {
      // It is still shown as done until the page closes.
    }
    onProgress(done.size);
  };
  place.append(...steps.map((step, i) => showStep(step, i, done.has(i), () => markDone(i))));
  onProgress(done.size);
}
