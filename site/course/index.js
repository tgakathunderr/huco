// The course: every chapter, in order. `film` is there once a chapter is made.
import say from './01-say.js';
import remember from './02-remember.js';
import ask from './03-ask.js';
import numbers from './04-numbers.js';
import decide from './05-decide.js';
import again from './06-again.js';
import list from './07-list.js';
import phrase from './08-phrase.js';
import game from './09-game.js';
import text from './10-text.js';
import answer from './11-answer.js';
import map from './12-map.js';
import record from './13-record.js';
import choice from './14-choice.js';
import nothing from './15-nothing.js';
import fail from './16-fail.js';
import bank from './17-bank.js';
import changing from './18-changing.js';
import itself from './19-itself.js';
import carry from './20-carry.js';
import any from './21-any.js';
import prove from './22-prove.js';
import computer from './23-computer.js';
import fast from './24-fast.js';
import web from './25-web.js';

export const PARTS = [
  {
    title: 'Start here',
    text: 'You have never programmed. By the end you have made a game.',
    chapters: [
      { title: 'Say something', learn: 'Your first program, and what happens when you make a mistake', film: say },
      { title: 'Remember something', learn: 'Give values names with `set`', film: remember },
      { title: 'Ask a question', learn: 'Programs that listen', film: ask },
      { title: 'Work with numbers', learn: 'Whole numbers, decimals and text', film: numbers },
      { title: 'Decide', learn: '`if` and `otherwise`', film: decide },
      { title: 'Do it again', learn: 'Loops that count, and loops that wait', film: again },
      { title: 'Keep a list', learn: 'Many values under one name', film: list },
      { title: 'Teach it a phrase', learn: 'Sentences of your own', film: phrase },
      { title: 'Project: a guessing game', learn: 'Everything so far, in one game', film: game },
    ],
  },
  {
    title: 'Build real things',
    text: 'You can write small programs. Now they get a shape.',
    chapters: [
      { title: 'Take text apart', learn: 'Words, letters and searching', film: text },
      { title: 'Phrases that answer', learn: '`to find` and `to decide if`', film: answer },
      { title: 'Look it up', learn: 'Maps from one thing to another', film: map },
      { title: 'Describe a thing', learn: 'Records with fields', film: record },
      { title: 'One of a few', learn: 'Choices, and `depending on`', film: choice },
      { title: 'Maybe nothing', learn: 'Values that can be missing', film: nothing },
      { title: 'When it fails', learn: '`try`, `fail` and good messages', film: fail },
      { title: 'Project: a bank', learn: 'Records, maps and failures together', film: bank },
    ],
  },
  {
    title: 'Master it',
    text: 'You write programs other people can use and trust.',
    chapters: [
      { title: 'Change what you were given', learn: '`changing` slots', film: changing },
      { title: 'A phrase that uses itself', learn: 'Recursion, without the fear', film: itself },
      { title: 'Choices that carry data', learn: 'Shapes, events and messages', film: carry },
      { title: 'Works for any type', learn: 'Generic phrases', film: any },
      { title: 'Prove it works', learn: 'Tests, and `huco test`', film: prove },
      { title: 'On your own computer', learn: 'Files, projects and packages', film: computer },
      { title: 'Make it fast', learn: 'Machine code, many cores and the graphics card', film: fast },
      { title: 'Project: a web service', learn: 'JSON, the web, and something to show', film: web },
    ],
  },
];

const numbered = PARTS.flatMap((part) => part.chapters).map((chapter, i) => ({ ...chapter, number: i + 1 }));
export const CHAPTERS = numbered;
