// The front page: picking an example, and links that carry a program.
import './playground.js';
import { EXAMPLES } from './examples.js';
import { programFromLink, programToLink } from './share.js';

const playground = document.querySelector('huco-playground');
const picker = document.querySelector('.examples');
const share = document.querySelector('.share');

function choose(index) {
  playground.load(EXAMPLES[index].source);
  picker.querySelectorAll('button').forEach((button, i) => button.setAttribute('aria-pressed', String(i === index)));
}

EXAMPLES.forEach(({ name }, i) => {
  const button = document.createElement('button');
  button.type = 'button';
  button.textContent = name;
  button.addEventListener('click', () => choose(i));
  picker.append(button);
});

const shared = programFromLink(location.hash);
if (shared === null) choose(0);
else playground.load(shared);

share.addEventListener('click', async () => {
  const link = new URL(programToLink(playground.source), location.href).href;
  history.replaceState(null, '', link);
  try {
    await navigator.clipboard.writeText(link);
    share.textContent = 'Link copied';
  } catch {
    share.textContent = 'The link is in the address bar';
  }
  setTimeout(() => { share.textContent = 'Share this program'; }, 2500);
});
