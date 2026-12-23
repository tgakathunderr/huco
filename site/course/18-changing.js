// Chapter 18. See course/README.md for how a chapter is written.
const PLAYER = `a Player has:
    a name (Text)
    a score (Integer), default 0

to give points (Integer) to player (changing Player):
    add points to the score of player

set ada to a new Player with name "Ada"`;

export default {
  id: '18-changing',
  title: 'Change what you were given',
  beats: [
    { say: 'You lend a friend your book. Are they allowed to write in it?', do: [{ swap: 'lend book to max' }] },
    { say: 'Welcome to part three. This is where you go from good, to really good. Chapter eighteen. Change what you were given.', do: [{ card: ['Chapter 18', 'Change what you were given'] }] },
    { say: 'Here\'s a phrase that wants to raise a price by one.', do: [{ card: null }, { swap: 'to raise price (Integer):\n    set price to price plus 1\n\nset tea to 3\nraise tea\nsay tea' }] },
    { say: 'And HUCO says no. A phrase can look at what you give it. It can\'t change it.', do: [{ problem: 'price', line: 2, help: 'Mark the input `changing` to change the caller\'s value, or copy it first with `set`.' }] },
    { say: 'That\'s a promise to you. When you hand over a value, you get it back the way it was. Always.', do: [] },
    { say: 'But sometimes, changing it is the whole point. Then you say so. Changing Integer.', do: [{ at: 'Then you', type: 'to raise price (changing Integer):\n    set price to price plus 1\n\nset tea to 3\nraise tea\nsay tea' }, { at: 'Changing Integer', spot: 'changing Integer' }] },
    { say: 'Now the phrase gets the variable itself. Not only its value. And tea becomes four.', do: [{ spot: null }, { keep: [['tea', '3']] }, { at: 'And tea', run: ['4'], keeps: [[['tea', '4']]] }] },
    { say: 'It has to be a variable, though. Raise five makes no sense. Five will always be five.', do: [{ keep: [] }, { at: 'Raise five', type: 'to raise price (changing Integer):\n    set price to price plus 1\n\nraise 5' }, { at: 'makes no', problem: '5', line: 4, help: 'Store the value in a variable first with `set`.' }] },
    { say: 'Here\'s where you\'ll need it most. Things that have a state, like a player with a score.', do: [{ swap: PLAYER }, { spot: 'player (changing Player)' }] },
    { say: 'Give ten to Ada. Give five to Ada. It reads like a game, and the score grows.', do: [{ spot: null }, { type: `${PLAYER}\ngive 10 to ada\ngive 5 to ada\nsay score of ada` }, { at: 'and the score', run: ['15'], keeps: [[['score of ada', '15']]] }] },
    { say: 'It works for lists, too. This phrase goes through all the prices, and raises every one of them.', do: [{ swap: 'to raise prices (changing list of Integer):\n    for each price in prices, with position p:\n        set item p of prices to price plus 1\n\nset menu to a list of 3, 4 and 2\nraise menu\nsay menu' }, { keep: [['menu', ['3', '4', '2']]] }, { at: 'and raises', run: ['list of 4, 5 and 3'], keeps: [[['menu', ['4', '5', '3']]]] }] },
    { say: 'And a little classic. Two variables trade places. For that, you need a third one, to hold one of them for a moment.', do: [{ swap: 'to swap x (changing Text) with y (changing Text):\n    set old to x\n    set x to y\n    set y to old\n\nset left to "tea"\nset right to "jam"\nswap left with right\nsay "{left}, {right}"' }, { at: 'you need', spot: 'set old to x' }, { spot: null }, { run: ['jam, tea'], keeps: [[['left', 'jam'], ['right', 'tea']]] }] },
    { say: 'When should you use it? Rarely. If a phrase can give you an answer instead, let it. Answers are easier to follow.', do: [{ swap: 'to find raised price (Integer):\n    return price plus 1\n\nset tea to 3\nset tea to raised tea\nsay tea' }, { at: 'let it', run: ['4'] }] },
    { say: 'But when something really has a life of its own, an account, a player, a game board, then changing is the honest word.', do: [{ swap: PLAYER }, { at: 'then changing', spot: 'changing' }] },
    { say: 'So whenever you read the word changing, you know. Something will be different afterwards. And without that word, nothing will.', do: [] },
    { say: 'Your turn. After that, it gets a bit strange. A phrase that uses itself.', do: [{ card: ['Next: A phrase that uses itself', 'Your turn'] }] },
  ],
  steps: [
    {
      title: 'Clean it up',
      text: ['This phrase gives an answer, but the program never uses it for `name`.'],
      source: 'to tidy text (Text):\n    say "Tidying…"\n\nset name to "   Ada  "\ntidy name\nsay "[{name}]"',
      task: 'Make `tidy` cut off the spaces, so that the program says `[Ada]`.',
      hint: 'The input must be `(changing Text)`. Then, `set text to trimmed text`.',
      done: ({ source, output }) => /changing Text/.test(source) && /\[Ada\]/.test(output),
      answer: 'to tidy text (changing Text):\n    set text to trimmed text\n\nset name to "   Ada  "\ntidy name\nsay "[{name}]"',
    },
    {
      title: 'Lose a life',
      text: ['Every hero starts with three lives.'],
      source: 'a Hero has:\n    a name (Text)\n    a lives (Integer), default 3\n\nset link to a new Hero with name "Link"\nsay lives of link',
      task: 'Write `to hurt hero (changing Hero)`, which takes away one life, but never goes below 0. Hurt the hero five times: 0 lives are left.',
      hint: '`if lives of hero is more than 0:` and below it, `subtract 1 from the lives of hero`.',
      done: ({ source, output }) => /changing Hero/.test(source) && /\b0\s*$/.test(output.trim()) && !/-/.test(output),
      answer: 'a Hero has:\n    a name (Text)\n    a lives (Integer), default 3\n\nto hurt hero (changing Hero):\n    if lives of hero is more than 0:\n        subtract 1 from the lives of hero\n\nset link to a new Hero with name "Link"\nrepeat 5 times:\n    hurt link\nsay lives of link',
    },
    {
      title: 'Better without',
      text: ['`changing` works here, but the program is harder to follow than it needs to be.'],
      source: 'to double n (changing Integer):\n    set n to n times 2\n\nset x to 4\ndouble x\ndouble x\nsay x',
      task: 'Write it with a phrase that gives an answer, without `changing`. It should still say 16.',
      hint: '`to find double of n (Integer):` and then, `set x to double of x`.',
      done: ({ source, output }) => !/changing/.test(source) && /to find/.test(source) && output.trim() === '16',
      answer: 'to find double of n (Integer):\n    return n times 2\n\nset x to 4\nset x to double of x\nset x to double of x\nsay x',
    },
  ],
};
