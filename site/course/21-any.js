// Chapter 21. See course/README.md for how a chapter is written.
const LAST = `to find last of things (list of any T), giving T:
    return item (length of things) of things`;
const BIGGER = `to find bigger of x (any T) and y (T), giving T:
    if x is more than y: return x
    return y`;

export default {
  id: '21-any',
  title: 'Works for any type',
  beats: [
    { say: 'A box doesn\'t care what you put in it. Shoes, books, or cake.', do: [{ swap: 'put shoes in box\nput cake in box' }] },
    { say: 'Chapter twenty-one. Works for any type.', do: [{ card: ['Chapter 21', 'Works for any type'] }] },
    { say: 'Here\'s a phrase that finds the last number of a list. It works.', do: [{ card: null }, { swap: 'to find last of things (list of Integer), giving Integer:\n    return item (length of things) of things\n\nsay last of (list of 3, 4 and 5)' }, { at: 'It works', run: ['5'] }] },
    { say: 'And now you need the last name of a list. But that\'s a list of texts.', do: [{ type: 'to find last of things (list of Integer), giving Integer:\n    return item (length of things) of things\n\nsay last of (list of "tea" and "jam")' }, { at: 'But that\'s', problem: '(list of "tea" and "jam")', help: 'This is a list of Text, but a list of Integer is needed here.' }] },
    { say: 'You could write the same phrase again, for text. And again, for decimals. And for everything that comes later.', do: [] },
    { say: 'Or you say what you mean. A list of any T.', do: [{ at: 'A list of', type: `${LAST}\n\nsay last of (list of "tea" and "jam")` }, { spot: 'list of any T' }] },
    { say: 'T is a placeholder. It stands for a type that you don\'t know yet. Whatever is in the list, that\'s what T is.', do: [] },
    { say: 'And at the end, giving T. If you hand over texts, you get a text. If you hand over numbers, you get a number.', do: [{ spot: 'giving T' }] },
    { say: 'One phrase, and it works for everything. Even for types that you invent tomorrow.', do: [{ spot: null }, { type: `${LAST}\n\nsay last of (list of "tea" and "jam")\nsay last of (list of 3, 4 and 5)\nsay last of (list of true and false)` }, { run: ['jam', '5', 'false'] }] },
    { say: 'This is called a generic phrase. Length of, contains, sort. You\'ve been using generic phrases since the first list.', do: [{ at: 'Length of', swap: 'length of things\nthings contains x\nsort things' }] },
    { say: 'You can use the same T more than once. The bigger of x, which is any T, and y, which is the same T.', do: [{ swap: `${BIGGER}\n\nsay bigger of 3 and 5\nsay bigger of "tea" and "jam"` }, { at: 'which is any T', spot: 'x (any T)' }, { at: 'which is the', spot: 'y (T)' }, { spot: null }, { run: ['5', 'tea'] }] },
    { say: 'Three against tea? Those are two different types. HUCO catches it, before the program runs.', do: [{ type: `${BIGGER}\n\nsay bigger of 3 and "tea"` }, { at: 'HUCO catches', problem: '"tea"', help: 'This is text, but an Integer is needed here.' }] },
    { say: 'So any doesn\'t mean that anything goes. It means, choose one, and stick to it.', do: [{ spot: 'y (T)' }] },
    { say: 'And there are limits. You can\'t calculate with something you know nothing about. T could be a list of cats.', do: [{ swap: 'to find total of x (any T) and y (T), giving T:\n    return x plus y' }, { at: 'You can\'t', problem: 'x', line: 2, help: '`plus` works on numbers, but `x` is a T.' }] },
    { say: 'When do you need this? When you write the same phrase for the second time, and only the type is different.', do: [{ swap: 'to find last of things (list of Integer), giving Integer:\nto find last of things (list of Text), giving Text:' }, { at: 'and only', swap: 'to find last of things (list of any T), giving T:' }] },
    { say: 'Your turn. Next, how do you know that your program is right? You prove it.', do: [{ card: ['Next: Prove it works', 'Your turn'] }] },
  ],
  steps: [
    {
      title: 'First of anything',
      text: ['This phrase only works for lists of whole numbers.'],
      source: 'to find first of things (list of Integer), giving Integer:\n    return item 1 of things\n\nsay first of (list of 7, 8 and 9)\nsay first of (list of "tea" and "jam")',
      task: 'Make it work for any list.',
      hint: '`list of any T`, and `giving T`.',
      done: ({ output }) => /7\s+tea/.test(output),
      answer: 'to find first of things (list of any T), giving T:\n    return item 1 of things\n\nsay first of (list of 7, 8 and 9)\nsay first of (list of "tea" and "jam")',
    },
    {
      title: 'How often?',
      text: ['How often is something in a list? It should work for texts and for numbers.'],
      source: 'to find count of thing (any T) in things (list of T), giving Integer:\n    return 0\n\nsay count of "tea" in (list of "tea", "jam" and "tea")\nsay count of 5 in (list of 5, 5, 1 and 5)',
      task: 'Fill in the phrase, so that it says 2 and 3.',
      hint: 'Go through the list with `for each other in things:`, and add 1 to a total whenever `other is thing`.',
      done: ({ source, output }) => /for each/.test(source) && /^2\s+3$/.test(output.trim()),
      answer: 'to find count of thing (any T) in things (list of T), giving Integer:\n    set total to 0\n    for each other in things:\n        if other is thing: add 1 to total\n    return total\n\nsay count of "tea" in (list of "tea", "jam" and "tea")\nsay count of 5 in (list of 5, 5, 1 and 5)',
    },
    {
      title: 'What if it\'s empty?',
      text: ['An empty list has no last item, and the program stops.'],
      source: `${LAST}\n\nset todos to an empty list of Text\nsay last of todos`,
      task: 'Make `last of` give nothing for an empty list.',
      hint: 'It has to promise `giving T or nothing:`, and start with `if things is empty: return nothing`.',
      done: ({ source, output }) => /any T/.test(source) && output.trim() === 'nothing',
      answer: 'to find last of things (list of any T), giving T or nothing:\n    if things is empty: return nothing\n    return item (length of things) of things\n\nset todos to an empty list of Text\nsay last of todos',
    },
  ],
};
