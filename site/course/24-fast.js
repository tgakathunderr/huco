// Chapter 24. See course/README.md for how a chapter is written.
// The times in it were measured with HUCO 1.0.0-alpha.2 (primes up to 200,000).
const PRIME = `to decide if n (Integer) is prime:
    set d to 2
    while d times d is at most n:
        if remainder of n and d is 0: return false
        add 1 to d
    return true

set count to 0
for each n from 2 to`;
const REST = `:
    if n is prime: add 1 to count
say count`;
const primes = (limit) => `${PRIME} ${limit}${REST}`;
const HALVES = `to find total from low (Integer) to high (Integer):
    set total to 0
    for each n from low to high: add n to total
    return total

do these at the same time:
    set left to total from 1 to 5000
    set right to total from 5001 to 10000
say left plus right`;

export default {
  id: '24-fast',
  title: 'Make it fast',
  files: { 'primes.huco': `${primes(20000)}\n` },
  beats: [
    { say: 'A computer can do billions of steps in a second. Are you using them?', do: [{ swap: 'repeat 1000000000 times:' }] },
    { say: 'Chapter twenty-four. Make it fast.', do: [{ card: ['Chapter 24', 'Make it fast'] }] },
    { say: 'Let\'s give it real work. Count the prime numbers. For each number, we try whether something divides it.', do: [{ card: null }, { swap: primes(1000) }, { at: 'For each', spot: 'if remainder of n and d is 0: return false' }, { spot: null }, { run: ['168'] }] },
    { say: 'Up to a thousand, that\'s nothing. Up to two hundred thousand, it took almost eight seconds on our computer.', do: [{ at: 'it took', card: ['huco run', '7.9 seconds'] }] },
    { say: 'Now add one word. Native. And the same program takes a fifth of a second.', do: [{ at: 'And the same', card: ['huco run --native', '0.2 seconds'] }] },
    { say: 'What happened? Normally, HUCO reads your program, and does what it says, line by line. That starts at once, and it\'s good for trying things.', do: [{ card: null }, { swap: 'huco run primes.huco' }] },
    { say: 'With native, it first translates everything into machine code. The language that your processor speaks itself.', do: [{ swap: 'huco run --native primes.huco' }, { spot: '--native' }] },
    { say: 'You don\'t change a single line for that. It says the same thing. Only much sooner. And HUCO build always does it.', do: [{ spot: null }, { run: ['2262'] }] },
    { say: 'The next idea. Your computer has several processors in one. Usually, one of them works, and the others watch.', do: [{ swap: HALVES }] },
    { say: 'Do these at the same time. The first half goes to one of them, the second half to another.', do: [{ spot: 'do these at the same time:' }, { at: 'The first', spot: 'set left to total from 1 to 5000' }, { at: 'the second', spot: 'set right to total from 5001 to 10000' }] },
    { say: 'When both are finished, we add them up. This is good for big jobs. For small ones, it isn\'t worth the trouble.', do: [{ spot: 'say left plus right' }, { spot: null }, { run: ['50005000'] }] },
    { say: 'Two people writing on the same page make a mess. That\'s one of the nastiest mistakes in programming. HUCO doesn\'t let you.', do: [{ swap: 'set total to 0\ndo these at the same time:\n    add 1 to total\n    add 2 to total\nsay total' }, { at: 'HUCO doesn', problem: 'add 2 to total', help: 'Run them one after the other, or give each its own variable.' }] },
    { say: 'And then there\'s the graphics card. It was made for games. It has thousands of small workers, that all do the same thing at once.', do: [{ swap: 'set count to 0\non the graphics card, for each n from 1 to 1000000:\n    if remainder of n and 7 is 0:\n        add 1 to count\nsay count' }, { at: 'thousands of', spot: 'on the graphics card' }] },
    { say: 'In most languages, you\'d need a special one for that. In HUCO, it\'s four more words. If there\'s no graphics card, it simply runs without one.', do: [{ spot: null }, { run: ['142857'] }] },
    { say: 'One more thing, and it\'s the most important one. A better idea beats a faster machine.', do: [{ swap: primes(1000) }] },
    { say: 'Look here. We stop trying as soon as d times d is bigger than n. That one line saves nearly all the work.', do: [{ spot: 'while d times d is at most n:' }] },
    { say: 'First, make it right. Then, measure. Then, make it fast. In that order.', do: [{ spot: null }, { card: ['Make it right. Measure.', 'Then make it fast'] }] },
    { say: 'Your turn. And then comes the last chapter. We put something on the web.', do: [{ card: ['Next: a web service', 'Your turn'] }] },
  ],
  steps: [
    {
      title: 'A better idea',
      text: ['This program adds up the numbers from 1 to a million, one after another.', 'As a boy, the mathematician Gauss is said to have found a shorter way: the first and the last number make 1000001. So do the second, and the one before the last. There are half a million such pairs.'],
      source: 'set total to 0\nfor each n from 1 to 1000000:\n    add n to total\nsay total',
      task: 'Get the same answer, without a loop.',
      hint: '`500000 times 1000001`',
      done: ({ source, output }) => !/for each|repeat|while/.test(source) && /500000500000/.test(output),
      answer: 'say 500000 times 1000001',
    },
    {
      title: 'Share the work',
      text: ['Here, one sum waits for the other, although they have nothing to do with each other.'],
      source: 'to find squares from low (Integer) to high (Integer), giving Integer:\n    set total to 0\n    for each n from low to high: add n times n to total\n    return total\n\nset left to squares from 1 to 500\nset right to squares from 501 to 1000\nsay left plus right',
      task: 'Work both out at the same time.',
      hint: 'Put `do these at the same time:` above the two `set` lines, and move them to the right.',
      done: ({ source, output }) => /at the same time:/.test(source) && /333833500/.test(output),
      answer: 'to find squares from low (Integer) to high (Integer), giving Integer:\n    set total to 0\n    for each n from low to high: add n times n to total\n    return total\n\ndo these at the same time:\n    set left to squares from 1 to 500\n    set right to squares from 501 to 1000\nsay left plus right',
    },
    {
      title: 'On the graphics card',
      text: ['In the browser, this runs on the processor. On your own computer, with `huco run --native`, it uses the graphics card.'],
      source: 'set total to 0\nfor each n from 1 to 100000:\n    if remainder of n and 3 is 0:\n        add 1 to total\nsay total',
      task: 'Move the loop to the graphics card.',
      hint: 'Write `on the graphics card, ` in front of `for each`.',
      done: ({ source, output }) => /on the graphics card, for each/.test(source) && /33333/.test(output),
      answer: 'set total to 0\non the graphics card, for each n from 1 to 100000:\n    if remainder of n and 3 is 0:\n        add 1 to total\nsay total',
    },
  ],
};
