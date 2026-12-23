// Chapter 9. See course/README.md for how a chapter is written.
const ASK = '    set guess to the answer to "Guess: " as Integer';
const LOOP = `set secret to a random number from 1 to 100
repeat forever:
${ASK}
    if guess is secret:
        say "Correct!"
        stop`;
const HINTS = `${LOOP}
    otherwise if guess is less than secret:
        say "Higher."
    otherwise:
        say "Lower."`;
const COUNTED = `set secret to a random number from 1 to 100
set guesses to 0
repeat forever:
${ASK}
    add 1 to guesses
    if guess is secret:
        say "Correct! {guesses} guesses."
        stop
    otherwise if guess is less than secret:
        say "Higher."
    otherwise:
        say "Lower."`;

export default {
  id: '09-game',
  title: 'Project: a guessing game',
  beats: [
    { say: 'I\'m thinking of a number between one and a hundred. Can you guess it?', do: [{ swap: 'set secret to a random number from 1 to 100' }] },
    { say: 'In three minutes, your computer will be able to play this. And you\'ll understand every line.', do: [] },
    { say: 'Chapter nine. Our first project.', do: [{ card: ['Chapter 9: a project', 'A guessing game'] }] },
    { say: 'It starts with a secret. A random number is like throwing a dice. It\'s different every time you run the program.', do: [{ card: null }, { at: 'A random number', spot: 'a random number from 1 to 100' }] },
    { say: 'This time, it happens to be twenty-three. Don\'t tell anybody.', do: [{ spot: null }, { at: 'twenty-three', keep: [['secret', '23']] }] },
    { say: 'Then the player guesses. You know this line. The answer to a question, as Integer.', do: [{ type: 'set secret to a random number from 1 to 100\nset guess to the answer to "Guess: " as Integer' }, { at: 'You know', spot: 'the answer to "Guess: " as Integer' }] },
    { say: 'And if the guess is the secret, we say so.', do: [{ spot: null }, { type: 'set secret to a random number from 1 to 100\nset guess to the answer to "Guess: " as Integer\nif guess is secret:\n    say "Correct!"' }, { keep: [['secret', '23']] }, { run: ['Guess: 50'], typed: ['50'] }] },
    { say: 'Fifty. Wrong. And that was it. One guess isn\'t much of a game.', do: [] },
    { say: 'So, put it in a loop. Repeat forever, and stop when it\'s right.', do: [{ swap: LOOP }, { at: 'Repeat forever', spot: 'repeat forever:' }, { at: 'stop when', spot: 'stop' }] },
    { say: 'Better. But you could be guessing all day. A good game helps you a little.', do: [{ spot: null }] },
    { say: 'If the guess is less than the secret, say higher. Otherwise, say lower.', do: [{ swap: HINTS }, { spot: 'otherwise if guess is less than secret:\n        say "Higher."' }, { at: 'Otherwise', spot: 'otherwise:\n        say "Lower."' }] },
    { say: 'Now let\'s play. Fifty. Lower. Twenty-five. Lower. Twelve. Higher. Eighteen. Higher. Twenty-three.', do: [{ spot: null }, { keep: [['secret', '23']], typed: ['23'] }, { run: ['Guess: 50', 'Lower.', 'Guess: 25', 'Lower.', 'Guess: 12', 'Higher.', 'Guess: 18', 'Higher.', 'Guess: 23', 'Correct!'], typed: ['50', '25', '12', '18', '23'] }] },
    { say: 'Did you see how I guessed? Always the middle. Every answer throws away half of the numbers. That way, seven guesses are always enough.', do: [] },
    { say: 'One thing is missing. The score. A number that starts at zero, and goes up with every guess.', do: [{ swap: COUNTED }, { at: 'starts at zero', spot: 'set guesses to 0' }, { at: 'goes up', spot: 'add 1 to guesses' }] },
    { say: 'And at the end, we show it.', do: [{ spot: '{guesses}' }, { spot: null }, { run: ['Guess: 40', 'Lower.', 'Guess: 20', 'Higher.', 'Guess: 23', 'Correct! 3 guesses.'], typed: ['40', '20', '23'], keeps: [[['guesses', '1']], [['guesses', '1']], [['guesses', '2']], [['guesses', '2']], [['guesses', '3']]] }] },
    { say: 'Read it once more, from top to bottom. A secret. A loop. A question. A decision. There\'s nothing in here that you don\'t know.', do: [{ at: 'A secret', spot: 'set secret to a random number from 1 to 100' }, { at: 'A loop', spot: 'repeat forever:' }, { at: 'A question', spot: ASK.trim() }, { at: 'A decision', spot: 'if guess is secret:' }] },
    { say: 'This is the end of part one. You can program. Really. Everything after this makes your programs bigger, not harder.', do: [{ spot: null }, { at: 'You can program', card: ['End of part 1', 'You can program'] }] },
    { say: 'Now make the game your own. And I\'ll see you in part two.', do: [{ card: ['Next: Take text apart', 'Your turn'] }] },
  ],
  steps: [
    {
      title: 'Play it, then change it',
      text: ['The game from the video. Win it once.', 'It is yours now, so change what it says.'],
      source: COUNTED,
      task: 'Win a game in which the computer is rude, or very polite: change at least "Higher." and "Lower.".',
      hint: 'Only change words between quotes. To win, always guess the middle.',
      done: ({ state, source, output }) => state === 'finished' && !/"Higher\."|"Lower\."/.test(source) && /guess/i.test(output),
      answer: COUNTED.replace('Higher.', 'Higher, please.').replace('Lower.', 'A little lower, if I may.'),
      typed: ['50', '25', '12', '18', '23'],
    },
    {
      title: 'Only seven guesses',
      text: ['Seven guesses are always enough, if you guess well. So let\'s be strict.'],
      source: COUNTED.replace('1 to 100', '1 to 10'),
      task: 'End the game when somebody has used 3 guesses without finding the number, and tell them the secret.',
      hint: 'At the end of the loop, moved as far as the first `if`: `if guesses is 3:`, then say the secret, then `stop`.',
      done: ({ state, source, output }) => state === 'finished' && /guesses is (3|at least 3|more than 2)/.test(source) && /secret|was|number/i.test(output),
      answer: `${COUNTED.replace('1 to 100', '1 to 10')}\n    if guesses is 3:\n        say "The secret was {secret}."\n        stop`,
      typed: ['11', '11', '11'],
    },
    {
      title: 'Turn it around',
      text: ['Now you think of a number, and the computer guesses. It always takes the middle: this is the start.'],
      source: 'say "Think of a number from 1 to 100."\nset low to 1\nset high to 100\nset middle to quotient of (low plus high) and 2\nset reply to the answer to "Is it {middle}? "',
      task: 'Make it go on until it finds your number. The person types `higher`, `lower` or `yes`.',
      hint: 'Put the last two lines in `repeat forever:`. On "higher", set `low` to `middle plus 1`. On "lower", set `high` to `middle minus 1`. On "yes", `stop`.',
      done: ({ state, output }) => state === 'finished' && (output.match(/is it \d+\?/gi) ?? []).length >= 3 && /yes/.test(output),
      answer: 'say "Think of a number from 1 to 100."\nset low to 1\nset high to 100\nrepeat forever:\n    set middle to quotient of (low plus high) and 2\n    set reply to the answer to "Is it {middle}? "\n    if reply is "higher":\n        set low to middle plus 1\n    otherwise if reply is "lower":\n        set high to middle minus 1\n    otherwise:\n        say "I knew it."\n        stop',
      typed: ['lower', 'higher', 'yes'],
    },
  ],
};
