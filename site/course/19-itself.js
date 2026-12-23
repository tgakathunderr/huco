// Chapter 19. See course/README.md for how a chapter is written.
const COUNT = `to count down from n (Integer):
    if n is 0:
        say "Lift off!"
        return
    say n
    count down from n minus 1

count down from 3`;
const FACT = `to find factorial of n (Integer), giving Integer:
    if n is at most 1: return 1
    return n times factorial of (n minus 1)

say factorial of 4`;
const FOLDER = `a Folder has:
    a name (Text)
    a folders (list of Folder)

to show folder (Folder) after gap (Text):
    say "{gap}{name of folder}"
    for each inner in folders of folder:
        show inner after "{gap}--"

set cats to new Folder with name "cats", folders empty list
set pics to new Folder with name "pics", folders list of cats
set home to new Folder with name "home", folders list of pics
show home after ""`;

export default {
  id: '19-itself',
  title: 'A phrase that uses itself',
  beats: [
    { say: 'Open a Russian doll. Inside, there\'s a doll. Open that one. Inside, there\'s a doll.', do: [{ swap: 'to open doll (Doll):\n    open the doll inside doll' }] },
    { say: 'Chapter nineteen. A phrase that uses itself.', do: [{ card: ['Chapter 19', 'A phrase that uses itself'] }] },
    { say: 'It has a famous name. Recursion. And it\'s easier than people say, if you ask two questions.', do: [{ card: null }] },
    { say: 'Let\'s count down for a rocket. Question one. When is it finished? At zero. Then we lift off, and return.', do: [{ swap: COUNT }, { at: 'When is', spot: 'if n is 0:\n        say "Lift off!"\n        return' }] },
    { say: 'Question two. How do I make the problem a bit smaller? Say one number, and count down from the number below it.', do: [{ spot: 'say n\n    count down from n minus 1' }] },
    { say: 'Count down from three says three, and leaves the rest to count down from two. And so on, until nothing is left.', do: [{ spot: null }, { run: ['3', '2', '1', 'Lift off!'] }] },
    { say: 'If you forget question one, it never ends. A doll in a doll in a doll. HUCO stops that at some point.', do: [{ swap: 'to count from n (Integer):\n    count from n plus 1\n\ncount from 1' }, { at: 'HUCO stops', run: [], stops: 'phrases called each other too deeply', stopsAt: 2 }] },
    { say: 'It works for answers, too. In how many ways can four people line up? Four, times the ways for three people.', do: [{ swap: FACT }, { at: 'Four, times', spot: 'n times factorial of (n minus 1)' }] },
    { say: 'And one person can only line up in one way. That\'s where it ends.', do: [{ spot: 'if n is at most 1: return 1' }] },
    { say: 'Four, times three, times two, times one. Twenty-four.', do: [{ spot: null }, { at: 'Twenty-four', run: ['24'] }] },
    { say: 'Did you see the word giving, in the first line? When a phrase uses itself, you say what kind of answer it gives. Otherwise, HUCO would be going round in circles.', do: [{ spot: 'giving Integer' }] },
    { say: 'You could have done both of these with a loop. So, what is recursion really for? For things that are built like that doll.', do: [{ spot: null }] },
    { say: 'Folders, for example. A folder has a name, and a list of folders. They have folders of their own. How deep does it go? Nobody knows.', do: [{ swap: FOLDER }, { at: 'and a list', spot: 'a folders (list of Folder)' }] },
    { say: 'But the phrase doesn\'t need to know. It shows this folder. And then it shows every folder inside, with itself.', do: [{ spot: 'say "{gap}{name of folder}"' }, { at: 'And then', spot: 'show inner after "{gap}--"' }] },
    { say: 'Three folders deep, or three hundred. The program is the same.', do: [{ spot: null }, { run: ['home', '--pics', '----cats'] }] },
    { say: 'Family trees. Comments under comments. Web pages. All of them are dolls, and now you can open them.', do: [] },
    { say: 'When does it stop? And how does it get smaller? With those two, you\'ve understood recursion.', do: [{ swap: COUNT }, { spot: 'if n is 0:' }, { at: 'And how', spot: 'count down from n minus 1', line: 6 }] },
    { say: 'Your turn. Next, choices learn to carry something with them.', do: [{ card: ['Next: Choices that carry data', 'Your turn'] }] },
  ],
  steps: [
    {
      title: 'Up instead of down',
      text: ['If a phrase does its own part first, and then calls itself, you see the numbers going down.'],
      source: 'to count from n (Integer):\n    if n is 0: return\n    say n\n    count from n minus 1\n\ncount from 4',
      task: 'Swap two lines so that it counts up: 1, 2, 3, 4.',
      hint: 'First let the smaller problem be solved, and then say `n`.',
      done: ({ source, output }) => /count from n minus 1/.test(source) && /^1\s+2\s+3\s+4$/.test(output.trim()),
      answer: 'to count from n (Integer):\n    if n is 0: return\n    count from n minus 1\n    say n\n\ncount from 4',
    },
    {
      title: 'Rabbits',
      text: ['Fibonacci numbers: each one is the sum of the two before it. 1, 1, 2, 3, 5, 8, 13, 21…'],
      source: 'to find fib of n (Integer), giving Integer:\n    return 1\n\nfor each n from 1 to 10:\n    say fib of n',
      task: 'Make the phrase right. The tenth number is 55.',
      hint: 'When `n is at most 2`, it is 1. Otherwise, `return fib of (n minus 1) plus fib of (n minus 2)`.',
      done: ({ output }) => /^1\s+1\s+2\s+3\s+5\s+8\s+13\s+21\s+34\s+55$/.test(output.trim()),
      answer: 'to find fib of n (Integer), giving Integer:\n    if n is at most 2: return 1\n    return fib of (n minus 1) plus fib of (n minus 2)\n\nfor each n from 1 to 10:\n    say fib of n',
    },
    {
      title: 'How many folders?',
      text: ['The folders from the video, without the phrase that shows them.'],
      source: 'a Folder has:\n    a name (Text)\n    a folders (list of Folder)\n\nto find size of folder (Folder), giving Integer:\n    return 1\n\nset cats to a new Folder with name "cats", folders empty list\nset dogs to a new Folder with name "dogs", folders empty list\nset pics to a new Folder with name "pics", folders list of cats and dogs\nset home to a new Folder with name "home", folders list of pics\nsay size of home',
      task: 'Make `size of` count a folder and everything inside it. For `home`, that is 4.',
      hint: 'Start with `set total to 1`. Then for each inner folder, `add size of inner to total`.',
      done: ({ source, output }) => /for each/.test(source) && output.trim() === '4',
      answer: 'a Folder has:\n    a name (Text)\n    a folders (list of Folder)\n\nto find size of folder (Folder), giving Integer:\n    set total to 1\n    for each inner in folders of folder:\n        add size of inner to total\n    return total\n\nset cats to a new Folder with name "cats", folders empty list\nset dogs to a new Folder with name "dogs", folders empty list\nset pics to a new Folder with name "pics", folders list of cats and dogs\nset home to a new Folder with name "home", folders list of pics\nsay size of home',
    },
  ],
};
