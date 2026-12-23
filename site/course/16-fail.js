// Chapter 16. See course/README.md for how a chapter is written.
const TRY = `try:
    set age to the answer to "Age? " as Integer
    say "Next year: {age plus 1}"
if it fails with problem:
    say "Hm. {problem}"
say "Goodbye."`;
const PAY = `to pay amount (Integer) from purse (Integer):
    if amount is more than purse:
        fail with "You only have {purse}."
    say "Paid {amount}."

pay 5 from 20
pay 50 from 20
say "Thank you!"`;

export default {
  id: '16-fail',
  title: 'When it fails',
  beats: [
    { say: 'Files disappear. Networks go down. People type twelve in letters. Your program will meet all of that.', do: [{ swap: 'set age to the answer to "Age? " as Integer\nsay "Next year: {age plus 1}"\nsay "Goodbye."' }] },
    { say: 'And so far, it falls over. It didn\'t even say goodbye.', do: [{ run: ['Age? twelve'], typed: ['twelve'], stops: '"twelve" is not a whole number', stopsAt: 1 }] },
    { say: 'Chapter sixteen. When it fails.', do: [{ card: ['Chapter 16', 'When it fails'] }] },
    { say: 'You tell HUCO to try something. And below that, what to do if it fails.', do: [{ card: null }, { swap: TRY }, { spot: 'try:' }, { at: 'And below', spot: 'if it fails with problem:' }] },
    { say: 'Same mistake. But now the program catches it, explains it, and carries on.', do: [{ spot: null }, { at: 'But now', run: ['Age? twelve', 'Hm. "twelve" is not a whole number, so it can\'t be turned into an Integer.', 'Goodbye.'], typed: ['twelve'] }] },
    { say: 'Problem is a name you choose. In there is the message, in plain English.', do: [{ spot: 'problem', line: 4 }, { at: 'In there', spot: '{problem}' }] },
    { say: 'And when nothing goes wrong, that part is simply skipped.', do: [{ spot: null }, { run: ['Age? 12', 'Next year: 13', 'Goodbye.'], typed: ['12'] }] },
    { say: 'Together with a loop, it becomes something you\'ve seen a thousand times. It asks, until the answer makes sense.', do: [{ swap: 'repeat forever:\n    try:\n        set age to the answer to "Age? " as Integer\n        say "Next year: {age plus 1}"\n        stop\n    if it fails:\n        say "A number, please."' }, { at: 'It asks', run: ['Age? twelve', 'A number, please.', 'Age? old', 'A number, please.', 'Age? 12', 'Next year: 13'], typed: ['twelve', 'old', '12'] }] },
    { say: 'You can also fail on purpose. That sounds strange, but it\'s one of the best habits you can have.', do: [{ swap: PAY }, { at: 'on purpose', spot: 'fail with "You only have {purse}."' }] },
    { say: 'Paying fifty out of twenty makes no sense. So the phrase refuses, and says why.', do: [{ spot: null }, { at: 'So the phrase', run: ['Paid 5.'], stops: 'You only have 20.', stopsAt: 3 }] },
    { say: 'Thank you never came. After a failure, nothing below it runs. Not with wrong numbers, and not by accident.', do: [{ spot: 'say "Thank you!"' }] },
    { say: 'And whoever uses your phrase can decide what happens next.', do: [{ spot: null }, { swap: PAY.replace('pay 5 from 20\npay 50 from 20\nsay "Thank you!"', 'try:\n    pay 50 from 20\n    say "Thank you!"\nif it fails with problem:\n    say "Sorry. {problem}"') }, { run: ['Sorry. You only have 20.'] }] },
    { say: 'For small things, you don\'t need all that. You know the short way. Or else. It catches failures, too.', do: [{ swap: 'set n to the answer to "How many? " as Integer or else 1\nsay "{n}, coming up."' }, { at: 'Or else', spot: 'or else 1' }, { spot: null }, { run: ['How many? some', '1, coming up.'], typed: ['some'] }] },
    { say: 'A good message says what happened, and what you can do about it. Compare these two. Which one helps you?', do: [{ swap: 'fail with "Error 17."\nfail with "You only have 20. Pay less, or save up."' }, { at: 'Which one', spot: 'You only have 20. Pay less, or save up.' }] },
    { say: 'Try, and if it fails. Fail with, when something makes no sense. And or else, for a quick plan B.', do: [{ swap: 'try:\nif it fails with problem:\nfail with "You only have 20."\nset n to answer or else 1' }, { spot: 'try:\nif it fails with problem:' }, { at: 'Fail with', spot: 'fail with "You only have 20."' }, { at: 'And or else', spot: 'or else 1' }] },
    { say: 'Now you know enough to be trusted with other people\'s money. We\'re building a bank.', do: [{ card: ['Next: a bank', 'Your turn'] }] },
  ],
  steps: [
    {
      title: 'Never give up',
      text: ['Type something that isn\'t a number, and this program stops.'],
      source: 'set n to the answer to "Pick a number: " as Integer\nsay "Twice that is {n times 2}."',
      task: 'Make it ask again until it gets a number.',
      hint: 'Put both lines in `try:`, with a `stop` after them, and all of that in `repeat forever:`. Under `if it fails:`, say what you want.',
      done: ({ state, source, output }) => state === 'finished' && /if it fails/.test(source) && /twice that is/i.test(output),
      answer: 'repeat forever:\n    try:\n        set n to the answer to "Pick a number: " as Integer\n        say "Twice that is {n times 2}."\n        stop\n    if it fails:\n        say "Digits, please, like 12."',
      typed: ['ten', '10'],
    },
    {
      title: 'Refuse politely',
      text: ['A negative age makes no sense, but this phrase accepts everything.'],
      source: 'to register name (Text) aged age (Integer):\n    say "Welcome, {name}, {age} years old."\n\ntry:\n    register "Ada" aged 36\n    register "Max" aged -4\nif it fails with problem:\n    say "Not registered: {problem}"',
      task: 'Make the phrase fail with a good message when the age is less than 0.',
      hint: 'At the start of the phrase: `if age is less than 0:` and below it, `fail with "…"`.',
      done: ({ source, output }) => /fail with/.test(source) && /welcome, ada/i.test(output) && !/welcome, max/i.test(output) && /not registered: \S/i.test(output),
      answer: 'to register name (Text) aged age (Integer):\n    if age is less than 0:\n        fail with "{name} can\'t be {age} years old."\n    say "Welcome, {name}, {age} years old."\n\ntry:\n    register "Ada" aged 36\n    register "Max" aged -4\nif it fails with problem:\n    say "Not registered: {problem}"',
    },
    {
      title: 'One bad apple',
      text: ['Four answers from a form, and one of them isn\'t a number. The program stops there.'],
      source: 'set answers to a list of "12", "7", "lots" and "3"\nset total to 0\nfor each text in answers:\n    add (text as Integer) to total\nsay "Total: {total}"',
      task: 'Skip what isn\'t a number, and add up the rest.',
      hint: '`(text as Integer or else 0)` is enough.',
      done: ({ output }) => /total: 22\b/i.test(output),
      answer: 'set answers to a list of "12", "7", "lots" and "3"\nset total to 0\nfor each text in answers:\n    add (text as Integer or else 0) to total\nsay "Total: {total}"',
    },
  ],
};
