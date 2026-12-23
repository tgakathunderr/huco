// Chapter 13. See course/README.md for how a chapter is written.
const PERSON = `a Person has:
    a name (Text)
    an age (Integer)`;
const ADA = `${PERSON}

set ada to a new Person with name "Ada" and age 36`;

export default {
  id: '13-record',
  title: 'Describe a thing',
  beats: [
    { say: 'A name. An age. A town. These belong together. But so far, they\'re three loose variables.', do: [{ swap: 'set name to "Ada"\nset age to 36\nset town to "London"' }, { at: 'three loose', keep: [['name', 'Ada'], ['age', '36'], ['town', 'London']] }] },
    { say: 'Chapter thirteen. Describe a thing.', do: [{ card: ['Chapter 13', 'Describe a thing'] }] },
    { say: 'You tell HUCO what a thing is made of. A Person has, a name, and an age.', do: [{ card: null }, { swap: PERSON }, { at: 'A Person has', spot: 'a Person has:' }, { at: 'a name', spot: 'a name (Text)' }, { at: 'and an age', spot: 'an age (Integer)' }] },
    { say: 'That\'s only the description, like an empty form. Now we fill one in. A new Person, with name Ada, and age thirty-six.', do: [{ spot: null }, { at: 'Now we', type: ADA }, { at: 'and age', keep: [['name of ada', 'Ada'], ['age of ada', '36']] }] },
    { say: 'Programmers call this a record, and its parts are fields. Kinds of things start with a capital letter. Person. Text. Integer.', do: [{ at: 'Kinds of', spot: 'Person', line: 5 }] },
    { say: 'You read a field the way you\'d say it. The name of Ada. The age of Ada.', do: [{ spot: null }, { swap: `${ADA}\nsay "{name of ada} is {age of ada}."` }, { at: 'The name', spot: '{name of ada}' }, { at: 'The age', spot: '{age of ada}' }, { spot: null }, { run: ['Ada is 36.'] }] },
    { say: 'And it\'s her birthday. Add one to the age of Ada.', do: [{ type: `${ADA}\nadd 1 to the age of ada\nsay "{name of ada} is {age of ada}."` }, { run: ['Ada is 37.'], keeps: [[['age of ada', '37']]] }] },
    { say: 'If you forget a part, HUCO tells you, before anything runs. A form isn\'t valid with a blank on it.', do: [{ swap: `${PERSON}\n\nset baby to a new Person with age 2` }, { at: 'HUCO tells', problem: 'new Person with age 2', help: 'A new `Person` needs a `name`.' }] },
    { say: 'Unless you say what belongs there when nobody fills it in. That\'s a default.', do: [{ type: 'a Person has:\n    a name (Text)\n    an age (Integer), default 0\n\nset baby to a new Person with name "Max"\nsay baby' }, { spot: ', default 0' }, { spot: null }, { run: ['Person with name "Max" and age 0'] }] },
    { say: 'Now it gets powerful. Because you can put records in a list. This is a shop.', do: [{ swap: 'a Product has:\n    a name (Text)\n    a price (Decimal)\n\nset tea to a new Product with name "Tea", price 3.5\nset mug to a new Product with name "Mug", price 8.0\nset shop to a list of tea and mug\nfor each product in shop:\n    say "{name of product}: {price of product}"' }, { at: 'a list', spot: 'a list of tea and mug' }, { spot: null }, { at: 'This is', run: ['Tea: 3.5', 'Mug: 8.0'] }] },
    { say: 'Every product carries its own name, and its own price. They can\'t get mixed up any more.', do: [] },
    { say: 'And a phrase can take a whole record. You hand over one thing, and everything about it comes along.', do: [{ swap: `${PERSON}\n\nto decide if someone (Person) can vote:\n    return age of someone is at least 18\n\nset max to a new Person with name "Max" and age 2\nif not (max can vote):\n    say "Sorry, {name of max}."` }, { at: 'a whole record', spot: 'someone (Person)' }, { spot: null }, { run: ['Sorry, Max.'] }] },
    { say: 'One thing surprises people who know other languages. If you copy a record, you get a real copy. Change one, and the other stays as it was.', do: [{ swap: `${ADA}\nset twin to ada\nset name of twin to "Eva"\nsay name of ada\nsay name of twin` }, { at: 'Change one', run: ['Ada', 'Eva'], keeps: [[['name of ada', 'Ada']], [['name of ada', 'Ada'], ['name of twin', 'Eva']]] }] },
    { say: 'So nothing changes behind your back. That saves you a lot of evenings.', do: [] },
    { say: 'First you describe the kind of thing. Then you make new ones, and use their parts, with of.', do: [{ swap: `${ADA}\nsay name of ada` }, { spot: PERSON }, { at: 'Then you', spot: 'a new Person with name "Ada" and age 36' }, { at: 'with of', spot: 'name of ada' }] },
    { say: 'Describe something of your own. Next, things that are one of a few. Like a traffic light.', do: [{ card: ['Next: One of a few', 'Your turn'] }] },
  ],
  steps: [
    {
      title: 'A new field',
      text: ['Here is a Person with a name and an age.'],
      source: `${ADA}\nsay "{name of ada} is {age of ada}."`,
      task: 'Give every Person a town as well, and say where Ada lives.',
      hint: 'Add `a town (Text)` under the age, `and town "London"` where Ada is made, and use `{town of ada}`.',
      done: ({ source, output }) => /town \(Text\)/.test(source) && /\{(the )?town of ada\}/.test(source) && output.length > 12,
      answer: `${PERSON}\n    a town (Text)\n\nset ada to a new Person with name "Ada", age 36 and town "London"\nsay "{name of ada} is {age of ada}, and lives in {town of ada}."`,
    },
    {
      title: 'What is in the shop?',
      text: ['Every Product has a stock: how many there are.'],
      source: 'a Product has:\n    a name (Text)\n    a price (Integer)\n    a stock (Integer), default 0\n\nset tea to a new Product with name "Tea", price 3 and stock 12\nset mug to a new Product with name "Mug" and price 8\nset hat to a new Product with name "Hat", price 15 and stock 2\nset shop to a list of tea, mug and hat\n\nfor each product in shop:\n    say "{name of product}: {price of product}"',
      task: 'For products that have run out, say "sold out" instead of the price. At the end, say what everything in the shop is worth: price times stock, added up.',
      hint: 'Inside the loop, `if stock of product is 0:`. For the worth, start with `set worth to 0` before the loop. It should be 66.',
      done: ({ output }) => /mug: sold out/i.test(output) && /\b66\b/.test(output),
      answer: 'a Product has:\n    a name (Text)\n    a price (Integer)\n    a stock (Integer), default 0\n\nset tea to a new Product with name "Tea", price 3 and stock 12\nset mug to a new Product with name "Mug" and price 8\nset hat to a new Product with name "Hat", price 15 and stock 2\nset shop to a list of tea, mug and hat\nset worth to 0\n\nfor each product in shop:\n    if stock of product is 0:\n        say "{name of product}: sold out"\n    otherwise:\n        say "{name of product}: {price of product}"\n    add price of product times stock of product to worth\nsay "Everything together is worth {worth}."',
    },
    {
      title: 'Something of your own',
      text: ['A planet, a football player, a song: describe a kind of thing you know a lot about.'],
      source: '-- a Planet has:\n--     a name (Text)\n--     a moons (Integer)\n\nsay "Nothing here yet."',
      task: 'Describe it with at least two fields, make two of them, and go through them in a list.',
      hint: 'Take the shop above as an example. Lines that start with `--` are comments: HUCO skips them.',
      done: ({ source, output }) => /^an? [A-Z]\w* has:/m.test(source) && (source.match(/\bnew [A-Z]/g) ?? []).length >= 2 && /for each/.test(source) && output.split('\n').filter(Boolean).length >= 2,
      answer: 'a Planet has:\n    a name (Text)\n    a moons (Integer)\n\nset earth to a new Planet with name "Earth" and moons 1\nset mars to a new Planet with name "Mars" and moons 2\nfor each planet in a list of earth and mars:\n    say "{name of planet} has {moons of planet} moons."',
    },
  ],
};
