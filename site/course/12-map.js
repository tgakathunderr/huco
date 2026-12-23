// Chapter 12. See course/README.md for how a chapter is written.
const COUNT = `set counts to an empty map from Text to Integer
for each word in words of "the cat and the hat":
    if counts contains word:
        add 1 to item word of counts
    otherwise:
        set item word of counts to 1`;

export default {
  id: '12-map',
  title: 'Look it up',
  beats: [
    { say: 'How do you find a number in your phone? You don\'t scroll through a thousand of them. You look up the name.', do: [{ swap: 'set phones to a map of "Ada" to 5512' }] },
    { say: 'Chapter twelve. Look it up.', do: [{ card: ['Chapter 12', 'Look it up'] }] },
    { say: 'A list knows values by their place. First, second, third. A map knows them by a key. Here, the keys are names.', do: [{ card: null }, { swap: 'set ages to a map of "Ada" to 36 and "Max" to 2' }, { at: 'A map knows', keep: [['ages', ['Ada: 36', 'Max: 2']]] }] },
    { say: 'You read it the same way as a list. But instead of item one, you say, item Ada.', do: [{ type: 'set ages to a map of "Ada" to 36 and "Max" to 2\nsay item "Ada" of ages' }, { at: 'item Ada', spot: 'item "Ada" of ages' }, { spot: null }, { run: ['36'] }] },
    { say: 'To put something in, set it. If the key is new, it\'s added. If it\'s there already, the value changes.', do: [{ swap: 'set ages to a map of "Ada" to 36 and "Max" to 2\nset item "Zoe" of ages to 9\nset item "Max" of ages to 3\nsay ages' }, { keep: [['ages', ['Ada: 36', 'Max: 2']]] }, { at: 'If the key', keep: [['ages', ['Ada: 36', 'Max: 2', 'Zoe: 9']]] }, { at: 'the value changes', keep: [['ages', ['Ada: 36', 'Max: 3', 'Zoe: 9']]] }] },
    { say: 'What if you ask for somebody who isn\'t in there? Then the program stops.', do: [{ swap: 'set ages to a map of "Ada" to 36 and "Max" to 2\nsay item "Bob" of ages' }, { at: 'Then the', run: [], stops: 'The map has no key "Bob".', stopsAt: 2 }] },
    { say: 'So give it a plan B. Or else. If there\'s no Bob, take zero.', do: [{ type: 'set ages to a map of "Ada" to 36 and "Max" to 2\nsay item "Bob" of ages or else 0' }, { at: 'Or else', spot: 'or else 0' }, { spot: null }, { run: ['0'] }] },
    { say: 'You can also ask first, with contains. And you can go through all of them, key and value together.', do: [{ swap: 'set ages to a map of "Ada" to 36 and "Max" to 2\nfor each name and age in ages:\n    say "{name} is {age}."' }, { at: 'key and value', spot: 'each name and age in ages' }, { spot: null }, { run: ['Ada is 36.', 'Max is 2.'] }] },
    { say: 'Why is that so useful? Because a map finds things at once. In ten entries, or in ten million.', do: [] },
    { say: 'Now the most famous thing you can do with one. Count words. We start with an empty map, from text, to whole numbers.', do: [{ swap: COUNT }, { at: 'We start', spot: 'set counts to an empty map from Text to Integer' }] },
    { say: 'Then we take one word after another. If we\'ve seen it before, we add one. If not, we write it down, with a one.', do: [{ at: 'If we\'ve', spot: 'add 1 to item word of counts' }, { at: 'If not', spot: 'set item word of counts to 1' }] },
    { say: 'The. New. Cat. New. And. New. And there it is again. The. That makes two. And hat.', do: [{ spot: null }, { keep: [['counts', ['the: 1']]] }, { at: 'Cat', keep: [['counts', ['the: 1', 'cat: 1']]] }, { at: 'And. New', keep: [['counts', ['the: 1', 'cat: 1', 'and: 1']]] }, { at: 'That makes', keep: [['counts', ['the: 2', 'cat: 1', 'and: 1']]] }, { at: 'And hat', keep: [['counts', ['the: 2', 'cat: 1', 'and: 1', 'hat: 1']]] }] },
    { say: 'Give it a whole book instead, and it tells you which words the writer loves. The program stays the same.', do: [] },
    { say: 'Maps work with any kind of key. Numbers to names. Countries to capitals. Words to words. And that is a dictionary.', do: [{ swap: 'set french to a map of "cat" to "chat"\nset item "dog" of french to "chien"\nset word to the answer to "Word: "\nsay item word of french or else "I don\'t know."' }, { at: 'And that is', run: ['Word: dog', 'chien'], typed: ['dog'] }] },
    { say: 'Use a list, when the order matters. Use a map, when you want to look something up.', do: [{ swap: 'set guests to a list of "Ada" and "Max"\nset ages to a map of "Ada" to 36 and "Max" to 2' }, { spot: 'a list of' }, { at: 'Use a map', spot: 'a map of' }] },
    { say: 'Your turn. Next, we describe things. A person, a product, a planet. With everything that belongs to it.', do: [{ card: ['Next: Describe a thing', 'Your turn'] }] },
  ],
  steps: [
    {
      title: 'A small dictionary',
      text: ['`item "cat" of french` looks up a word. `or else` is for words that aren\'t there.'],
      source: 'set french to a map of "cat" to "chat" and "dog" to "chien"\nset word to the answer to "Word: "\nsay item word of french or else "I don\'t know that one."',
      task: 'Add two more words (or use another language), and look one of them up.',
      hint: '`set item "house" of french to "maison"`, before the question.',
      done: ({ source, output }) => ((source.match(/ to "/g) ?? []).length + (source.match(/^set item /gm) ?? []).length >= 4) && !/don't know/.test(output),
      answer: 'set french to a map of "cat" to "chat" and "dog" to "chien"\nset item "house" of french to "maison"\nset item "tea" of french to "thé"\nset word to the answer to "Word: "\nsay item word of french or else "I don\'t know that one."',
      typed: ['house'],
    },
    {
      title: 'Count the votes',
      text: ['Every name in the list is one vote. This program shows them one by one.'],
      source: 'set votes to a list of "Ada", "Max", "Ada", "Zoe", "Ada" and "Max"\nset counts to an empty map from Text to Integer\nfor each name in votes:\n    say name\n\nfor each name and count in counts:\n    say "{name}: {count}"',
      task: 'Count them: Ada 3, Max 2, Zoe 1.',
      hint: '`or else` makes it one line: `set item name of counts to (item name of counts or else 0) plus 1`.',
      done: ({ output }) => /Ada: 3\s+Max: 2\s+Zoe: 1/.test(output),
      answer: 'set votes to a list of "Ada", "Max", "Ada", "Zoe", "Ada" and "Max"\nset counts to an empty map from Text to Integer\nfor each name in votes:\n    set item name of counts to (item name of counts or else 0) plus 1\n\nfor each name and count in counts:\n    say "{name}: {count}"',
    },
    {
      title: 'What does it cost?',
      text: ['Prices in a map, a shopping basket in a list.'],
      source: 'set prices to a map of "tea" to 3, "jam" to 4 and "bread" to 2\nset basket to a list of "tea", "bread", "tea" and "cake"\nset total to 0\nsay "Total: {total}"',
      task: 'Add up what the basket costs. The shop has no cake, so that costs nothing.',
      hint: 'Go through the basket, and add `item thing of prices or else 0` to `total`.',
      done: ({ output }) => /total: 8\b/i.test(output),
      answer: 'set prices to a map of "tea" to 3, "jam" to 4 and "bread" to 2\nset basket to a list of "tea", "bread", "tea" and "cake"\nset total to 0\nfor each thing in basket:\n    add (item thing of prices or else 0) to total\nsay "Total: {total}"',
    },
  ],
};
