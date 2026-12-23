// Chapter 15. See course/README.md for how a chapter is written.
const GUESTS = 'set guests to a list of "Ada" and "Alan"';
const LONG = `to find long word in t (Text), giving Text or nothing:
    for each word in words of t:
        if length of word is more than 5: return word
    return nothing

say long word in "a small elephant"
say long word in "a cat"`;

export default {
  id: '15-nothing',
  title: 'Maybe nothing',
  beats: [
    { say: 'Where\'s Bob sitting? There are two possible answers. A place. Or, Bob isn\'t here.', do: [{ swap: `${GUESTS}\nset place to position of "Bob" in guests` }] },
    { say: 'That second answer has a name in HUCO. Nothing.', do: [{ at: 'Nothing', type: `${GUESTS}\nset place to position of "Bob" in guests\nsay place` }, { run: ['nothing'], keeps: [[['place', 'nothing']]] }] },
    { say: 'Chapter fifteen. Maybe nothing.', do: [{ card: ['Chapter 15', 'Maybe nothing'] }] },
    { say: 'In many languages, you only find out about this when the program crashes. The man who invented it calls it his billion dollar mistake.', do: [{ card: null }] },
    { say: 'HUCO does it another way. Let\'s add one to that place.', do: [{ at: 'Let\'s add', type: `${GUESTS}\nset place to position of "Bob" in guests\nsay place plus 1` }] },
    { say: 'It won\'t even start. Place might be nothing, and you haven\'t said what to do then.', do: [{ problem: 'place', line: 3, help: 'Check it with `is not nothing` first, or write `place or else 0`.' }] },
    { say: 'So you ask first. If place is nothing.', do: [{ swap: `${GUESTS}\nset place to position of "Bob" in guests\nif place is nothing:\n    say "Not invited."\notherwise:\n    say "Seat {place plus 1}."` }, { at: 'If place', spot: 'if place is nothing:' }, { spot: null }, { run: ['Not invited.'] }] },
    { say: 'And after otherwise, HUCO knows that there is a place. There, you can calculate with it.', do: [{ spot: '{place plus 1}' }] },
    { say: 'Let\'s look for Alan. He\'s number two. So, seat three.', do: [{ spot: null }, { type: `${GUESTS}\nset place to position of "Alan" in guests\nif place is nothing:\n    say "Not invited."\notherwise:\n    say "Seat {place plus 1}."` }, { run: ['Seat 3.'], keeps: [[['place', '2']]] }] },
    { say: 'Often, a plan B is enough. You know it already. Or else.', do: [{ swap: `${GUESTS}\nset place to position of "Bob" in guests or else 0\nsay place` }, { at: 'Or else', spot: 'or else 0' }, { spot: null }, { run: ['0'] }] },
    { say: 'Your own phrases can answer with nothing, too. This one looks for a long word. You promise, text, or nothing.', do: [{ swap: LONG }, { at: 'You promise', spot: 'giving Text or nothing' }] },
    { say: 'If it finds one, it returns it. If the loop ends without one, it returns nothing.', do: [{ spot: 'return word' }, { at: 'If the loop', spot: 'return nothing' }, { spot: null }, { run: ['elephant', 'nothing'] }] },
    { say: 'And a field can be empty as well. Not everybody has a phone.', do: [{ swap: 'a Person has:\n    a name (Text)\n    a phone (Text or nothing), default nothing\n\nset max to a new Person with name "Max"\nsay phone of max or else "no phone"' }, { spot: '(Text or nothing), default nothing' }, { spot: null }, { run: ['no phone'] }] },
    { say: 'Why not simply write zero, or an empty text? Because zero is a real number. A temperature of zero, and no thermometer, aren\'t the same.', do: [{ at: 'A temperature', swap: 'set outside to 0          -- it is freezing\nset inside to nothing     -- we don\'t know' }] },
    { say: 'So, nothing means that there is no answer. Check for it, or give a plan B. And HUCO makes sure that you do.', do: [{ swap: 'if place is nothing:\nplace or else 0' }, { at: 'Check for it', spot: 'if place is nothing:' }, { at: 'or give', spot: 'place or else 0' }] },
    { say: 'Your turn. Next, things go properly wrong. And we stay calm.', do: [{ card: ['Next: When it fails', 'Your turn'] }] },
  ],
  steps: [
    {
      title: 'Is anybody there?',
      text: ['`position of … in …` gives a number, or `nothing`.'],
      source: 'set queue to a list of "Ada", "Max" and "Zoe"\nset name to "Bob"\nset place to position of name in queue\nsay "{name}: {place}"',
      task: 'If the name is in the queue, say how many people are in front of them. If not, say that they aren\'t in the queue. Try it with both "Zoe" and "Bob".',
      hint: '`if place is nothing:` … `otherwise:` and there, `{place minus 1}`.',
      done: ({ source, output }) => /is (not )?nothing/.test(source) && /otherwise|if/.test(source) && !/nothing|: \d/.test(output) && output.trim().length > 3,
      answer: 'set queue to a list of "Ada", "Max" and "Zoe"\nset name to "Zoe"\nset place to position of name in queue\nif place is nothing:\n    say "{name} isn\'t in the queue."\notherwise:\n    say "There are {place minus 1} people in front of {name}."',
    },
    {
      title: 'The first cheap one',
      text: ['This phrase looks for a price below a limit. If there is none, it says 0, and that looks like a present.'],
      source: 'to find first price below limit (Integer) in prices (list of Integer), giving Integer:\n    for each price in prices:\n        if price is less than limit: return price\n    return 0\n\nset prices to a list of 40, 25 and 31\nsay first price below 30 in prices\nsay first price below 10 in prices',
      task: 'Make it return `nothing` when there is none.',
      hint: 'Change the last line of the phrase, and what it promises: `giving Integer or nothing:`.',
      done: ({ output }) => /25\s+nothing/.test(output),
      answer: 'to find first price below limit (Integer) in prices (list of Integer), giving Integer or nothing:\n    for each price in prices:\n        if price is less than limit: return price\n    return nothing\n\nset prices to a list of 40, 25 and 31\nsay first price below 30 in prices\nsay first price below 10 in prices',
    },
    {
      title: 'Who has a phone?',
      text: ['A field of the type `Text or nothing` may be missing.'],
      source: 'a Person has:\n    a name (Text)\n    a phone (Text or nothing), default nothing\n\nset ada to a new Person with name "Ada" and phone "5512"\nset max to a new Person with name "Max"\n\nfor each person in a list of ada and max:\n    say "{name of person}: {phone of person}"',
      task: 'For people without a phone, say "no phone" instead of "nothing".',
      hint: '`or else "no phone"` works inside the curly brackets too.',
      done: ({ output }) => /Ada: 5512\s+Max: no phone/.test(output),
      answer: 'a Person has:\n    a name (Text)\n    a phone (Text or nothing), default nothing\n\nset ada to a new Person with name "Ada" and phone "5512"\nset max to a new Person with name "Max"\n\nfor each person in a list of ada and max:\n    say "{name of person}: {phone of person or else "no phone"}"',
    },
  ],
};
