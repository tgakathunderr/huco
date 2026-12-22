// The first lesson: from one sentence to a game. Each step has a program to run and
// a small task; `done` decides from what the program said, and its text, whether
// the task is finished. `answer` is one that works (the tests check every one).

const says = (output, ...words) => words.every((word) => output.toLowerCase().includes(word));
const lines = (output) => output.split('\n').filter(Boolean).length;

export const STEPS = [
  {
    title: 'Say something',
    text: ['A HUCO program is a list of sentences. The computer does them in order, from top to bottom.', '`say` shows whatever is between the quotes. Press **Run**.'],
    source: 'say "Hello!"',
    task: 'Make it say your own name on a second line.',
    hint: 'Add another `say` sentence under the first one.',
    done: ({ output }) => lines(output) >= 2,
    answer: 'say "Hello!"\nsay "I am Ada."',
  },
  {
    title: 'Remember something',
    text: ['`set` gives a value a name, so you can use it later. Inside quotes, `{pet}` means "put the value of pet here".'],
    source: 'set pet to "Biscuit"\nsay "{pet} is asleep."\nsay "Good night, {pet}."',
    task: 'Change the pet\'s name. You only need to change one place.',
    hint: 'Change the word between the quotes on the first line.',
    done: ({ output }) => lines(output) >= 2 && !says(output, 'biscuit'),
    answer: 'set pet to "Momo"\nsay "{pet} is asleep."\nsay "Good night, {pet}."',
  },
  {
    title: 'Ask a question',
    text: ['`the answer to` asks the person running the program, and waits. Run it, type an answer, and press Enter.'],
    source: 'set name to the answer to "What is your name? "\nsay "Nice to meet you, {name}."',
    task: 'Ask a second question, and use its answer in a sentence.',
    hint: 'Copy both lines. Use a new name, like `food`, for the second answer.',
    done: ({ source }) => (source.match(/answer to/g) ?? []).length >= 2,
    answer: 'set name to the answer to "What is your name? "\nsay "Nice to meet you, {name}."\nset food to the answer to "What do you like to eat? "\nsay "{food} is good."',
    typed: ['Ada', 'Soup'],
  },
  {
    title: 'Work with numbers',
    text: ['An answer is always text. `as Integer` turns it into a whole number, so you can count with it.', 'You can use `plus`, `minus`, `times` and `divided by`.'],
    source: 'set age to the answer to "How old are you? " as Integer\nsay "Next year you will be {age plus 1}."',
    task: 'Also say how old they will be in ten years.',
    hint: 'Add a `say` sentence with `{age plus 10}` in it.',
    done: ({ source, output }) => /10|ten/.test(source) && lines(output) >= 3,
    answer: 'set age to the answer to "How old are you? " as Integer\nsay "Next year you will be {age plus 1}."\nsay "In ten years you will be {age plus 10}."',
    typed: ['12'],
  },
  {
    title: 'Decide',
    text: ['`if` does something only when it is true. `otherwise` is for when it is not.', 'The line ends with `:` and the lines that belong to it are moved to the right.', 'You can compare with `is`, `is not`, `is more than`, `is less than`, `is at least` and `is at most`.'],
    source: 'set degrees to 31\n\nif degrees is more than 30:\n    say "It is hot."\notherwise:\n    say "It is fine."',
    task: 'Add a third case: when it is less than 10 degrees, say that it is cold. Then make it cold.',
    hint: 'Before `otherwise:`, add `otherwise if degrees is less than 10:` with an indented `say` under it. Then change 31.',
    done: ({ output }) => says(output, 'cold'),
    answer: 'set degrees to 4\n\nif degrees is more than 30:\n    say "It is hot."\notherwise if degrees is less than 10:\n    say "It is cold."\notherwise:\n    say "It is fine."',
  },
  {
    title: 'Do it again',
    text: ['`repeat` does its lines several times. `for each` goes through numbers, or the things in a list, one at a time.'],
    source: 'repeat 3 times:\n    say "Knock."\n\nset snacks to a list of "tea", "toast" and "jam"\nfor each snack in snacks:\n    say "I would like some {snack}."',
    task: 'Count down: say 5, 4, 3, 2, 1 and then "Lift off!".',
    hint: 'Start with `for each n from 1 to 5:` and say `{6 minus n}`.',
    done: ({ output }) => /5\D*4\D*3\D*2\D*1\D*lift/i.test(output),
    answer: 'for each n from 1 to 5:\n    say "{6 minus n}"\nsay "Lift off!"',
  },
  {
    title: 'Teach it a new phrase',
    text: ['`to` teaches HUCO a phrase of your own. The words in brackets say what kind of value goes there: `Text`, or `Integer` for a whole number.', 'Afterwards your phrase works like any other sentence.'],
    source: 'to greet person (Text):\n    say "Hello, {person}!"\n    say "Come in."\n\ngreet "Ada"\ngreet "Alan"',
    task: 'Teach it to `wave at` someone, then wave at two people.',
    hint: 'Copy the first two lines, and start with `to wave at person (Text):`.',
    done: ({ source, output }) => /to wave at/.test(source) && (source.match(/^wave at/gm) ?? []).length >= 2 && lines(output) >= 2,
    answer: 'to wave at person (Text):\n    say "Bye, {person}!"\n\nwave at "Ada"\nwave at "Alan"',
  },
  {
    title: 'Make a game',
    text: ['Here is a whole game, made only of things you have just used. New here: `random number`, `repeat forever`, and `stop`, which leaves the loop.', 'Read it aloud first. Then play it.'],
    source: 'set secret to a random number from 1 to 20\nset guesses to 0\nsay "I am thinking of a number from 1 to 20."\n\nrepeat forever:\n    set guess to the answer to "Your guess: " as Integer\n    add 1 to guesses\n    if guess is secret:\n        say "Correct! You took {guesses} guesses."\n        stop\n    otherwise if guess is less than secret:\n        say "Higher."\n    otherwise:\n        say "Lower."',
    task: 'Win once. Then make the game yours: a bigger range, a rude computer, or a limit on guesses.',
    hint: 'Try the middle number first: 10. Each answer then rules out half of the numbers.',
    done: ({ state, output }) => state === 'finished' && says(output, 'your guess'),
    answer: 'set secret to 7\nrepeat forever:\n    set guess to the answer to "Your guess: " as Integer\n    if guess is secret:\n        say "Correct!"\n        stop\n    say "No."',
    typed: ['3', '7'],
  },
];
