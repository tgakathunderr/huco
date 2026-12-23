// Chapter 3. See course/README.md for how a chapter is written.
const said = (output) => output.split('\n').filter(Boolean).length;
const questions = (source) => (source.match(/answer to/g) ?? []).length;

export default {
  id: '03-ask',
  title: 'Ask a question',
  beats: [
    { say: 'So far, our programs only talk. This one listens.', do: [{ swap: 'set name to the answer to "Your name? "' }] },
    { say: 'It asks a question, and then it waits. As long as it takes.', do: [{ at: 'asks', spot: '"Your name? "' }] },
    { say: 'Chapter three. Ask a question.', do: [{ card: ['Chapter 3', 'Ask a question'] }] },
    { say: 'You know the first half already. Set name to. That gives a value a name.', do: [{ spot: null }, { card: null }, { at: 'Set name to', spot: 'set name to' }] },
    { say: 'But this time, you don\'t write the value. The person who runs the program does.', do: [{ spot: 'the answer to "Your name? "' }] },
    { say: 'Let\'s use the answer in a sentence, and run it. I\'ll type Ada.', do: [{ spot: null }, { type: 'set name to the answer to "Your name? "\nsay "Nice to meet you, {name}."' }, { at: 'type Ada', run: ['Your name? Ada', 'Nice to meet you, Ada.'], typed: ['Ada'], keeps: [[['name', 'Ada']]] }] },
    { say: 'The yellow part is what I typed. The computer kept it, under the name name.', do: [] },
    { say: 'Run it again, and somebody else can answer. The program is the same. The conversation isn\'t.', do: [{ at: 'somebody else', run: ['Your name? Alan', 'Nice to meet you, Alan.'], typed: ['Alan'], keeps: [[['name', 'Alan']]] }] },
    { say: 'See the space after the question mark? Without it, the answer sticks to the question.', do: [{ at: 'Without it', type: 'set name to the answer to "Your name?"\nsay "Nice to meet you, {name}."' }, { run: ['Your name?Ada', 'Nice to meet you, Ada.'], typed: ['Ada'], keeps: [[['name', 'Ada']]] }] },
    { say: 'You can ask as many questions as you want. Give every answer its own name.', do: [{ swap: 'set hero to the answer to "A name? "\nset place to the answer to "A place? "\nset thing to the answer to "A thing? "' }, { at: 'its own name', keep: [] }] },
    { say: 'Now we have three words that the program didn\'t know before. And with three words, you can tell a story.', do: [{ at: 'tell a story', type: 'set hero to the answer to "A name? "\nset place to the answer to "A place? "\nset thing to the answer to "A thing? "\nsay "One day, {hero} went to {place}."\nsay "And there it was: the {thing}."\nsay "{hero} ran all the way home."' }] },
    { say: 'Let\'s see. Grandma. The moon. And, a sandwich.', do: [{ run: ['A name? Grandma', 'A place? the moon', 'A thing? sandwich', 'One day, Grandma went to the moon.', 'And there it was: the sandwich.', 'Grandma ran all the way home.'], typed: ['Grandma', 'the moon', 'sandwich'], keeps: [[['hero', 'Grandma']], [['hero', 'Grandma'], ['place', 'the moon']], [['hero', 'Grandma'], ['place', 'the moon'], ['thing', 'sandwich']]] }] },
    { say: 'Six lines, and it\'s a different story every time. That\'s a program worth showing to somebody.', do: [] },
    { say: 'The order matters here too. You can\'t use an answer before you have asked.', do: [{ swap: 'say "Hello, {name}!"\nset name to the answer to "Your name? "' }, { at: 'before you', problem: 'name', help: 'I don\'t know anything called `name`.' }] },
    { say: 'So. The answer to, and a question. The program waits, and remembers what it hears.', do: [{ swap: 'set name to the answer to "Your name? "\nsay "Nice to meet you, {name}."' }, { at: 'The answer to', spot: 'the answer to "Your name? "' }] },
    { say: 'Now write a story of your own. In the next chapter, we do something computers are really good at. Numbers.', do: [{ card: ['Next: Work with numbers', 'Your turn'] }] },
  ],
  steps: [
    {
      title: 'Listen',
      text: ['Press **Run**, type an answer and press Enter.'],
      source: 'set name to the answer to "Your name? "\nsay "Nice to meet you, {name}."',
      task: 'Ask a second question, and use its answer in a sentence.',
      hint: 'Copy both lines. Use a new name, like `food`, for the second answer.',
      done: ({ source, output }) => questions(source) >= 2 && said(output) >= 4,
      answer: 'set name to the answer to "Your name? "\nsay "Nice to meet you, {name}."\nset food to the answer to "What do you like to eat? "\nsay "{food} is good."',
      typed: ['Ada', 'Soup'],
    },
    {
      title: 'Your own story',
      text: ['Every `{…}` is filled with what the person typed. Ask somebody to answer without seeing the story first.'],
      source: 'set hero to the answer to "A name? "\nset place to the answer to "A place? "\nsay "One day, {hero} went to {place}."',
      task: 'Ask for a third word, and let the story go on for at least two more sentences.',
      hint: 'Add `set animal to the answer to "An animal? "` under the other questions.',
      done: ({ source, output }) => questions(source) >= 3 && said(output) >= 6,
      answer: 'set hero to the answer to "A name? "\nset place to the answer to "A place? "\nset animal to the answer to "An animal? "\nsay "One day, {hero} went to {place}."\nsay "A {animal} was waiting there."\nsay "{hero} and the {animal} became friends."',
      typed: ['Ada', 'Paris', 'goat'],
    },
    {
      title: 'Too early',
      text: ['This program uses an answer it doesn\'t have yet.'],
      source: 'say "I like {colour} too!"\nset colour to the answer to "Your favourite colour? "',
      task: 'Put it right.',
      hint: 'The question has to come first.',
      done: ({ output }) => /colour\?[\s\S]*i like \S+/i.test(output),
      answer: 'set colour to the answer to "Your favourite colour? "\nsay "I like {colour} too!"',
      typed: ['green'],
    },
  ],
};
