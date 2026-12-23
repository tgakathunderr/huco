// The first lesson's page.
import { STEPS } from './lesson.js';
import { showSteps } from './steps.js';

const progress = document.querySelector('.progress');
const finish = document.querySelector('.finish');

showSteps(document.querySelector('.steps'), STEPS, 'huco-lesson-done', (count) => {
  progress.textContent = `${count} of ${STEPS.length} done`;
  finish.hidden = count < STEPS.length;
});
