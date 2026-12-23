// Chapter 14. See course/README.md for how a chapter is written.
const LIGHT = 'a Light is one of: red, amber and green.';
const NEXT = `${LIGHT}

to find next light after light (Light):
    depending on light:
        red: return green
        green: return amber
        amber: return red`;

export default {
  id: '14-choice',
  title: 'One of a few',
  beats: [
    { say: 'A traffic light is red, amber or green. It\'s never purple.', do: [{ swap: 'set light to "purple"' }] },
    { say: 'But if the colour is only a text, your program can\'t know that. Purple, gren with one e, anything goes.', do: [{ at: 'gren with', type: 'set light to "gren"' }] },
    { say: 'Chapter fourteen. One of a few.', do: [{ card: ['Chapter 14', 'One of a few'] }] },
    { say: 'So you tell HUCO what\'s possible. A Light is one of, red, amber, and green.', do: [{ card: null }, { at: 'A Light', swap: LIGHT }] },
    { say: 'Now those three are words of their own. They don\'t need quotes.', do: [{ type: `${LIGHT}\n\nset light to red\nsay light` }, { run: ['red'] }] },
    { say: 'And a spelling mistake is caught before the program starts.', do: [{ type: `${LIGHT}\n\nset light to gren\nsay light` }, { at: 'is caught', problem: 'gren', help: 'Did you mean `green`?' }] },
    { say: 'To do something different for each of them, write depending on.', do: [{ swap: `${LIGHT}\n\nset light to red\ndepending on light:\n    red: say "Stop."\n    amber: say "Careful."\n    green: say "Go."` }, { at: 'depending on', spot: 'depending on light:' }] },
    { say: 'It reads like a table. On the left, what it could be. On the right, what to do then.', do: [{ at: 'On the left', spot: 'red: say' }, { spot: null }, { run: ['Stop.'], lines: [5] }] },
    { say: 'And here\'s the best thing about it. Suppose you forget one.', do: [{ at: 'Suppose', type: `${LIGHT}\n\nset light to red\ndepending on light:\n    red: say "Stop."\n    green: say "Go."` }] },
    { say: 'HUCO knows all three, so it knows that amber is missing. In a real car, that would have been an accident.', do: [{ problem: 'light', line: 4, help: 'Add a case for each, or `anything else:`.' }] },
    { say: 'If most of them are the same, write anything else.', do: [{ swap: 'a Day is one of: monday, friday and sunday.\n\nset today to friday\ndepending on today:\n    sunday: say "Stay in bed."\n    anything else: say "Get up."' }, { spot: 'anything else' }, { spot: null }, { run: ['Get up.'], lines: [6] }] },
    { say: 'Phrases and choices work well together. Which light comes after this one?', do: [{ swap: NEXT }, { at: 'Which light', spot: 'to find next light after light (Light):' }] },
    { say: 'After red comes green. After green, amber. And after amber, red again.', do: [{ spot: 'red: return green' }, { at: 'After green', spot: 'green: return amber' }, { at: 'And after', spot: 'amber: return red' }] },
    { say: 'Now let it run, and you have a traffic light.', do: [{ spot: null }, { swap: `${NEXT}\n\nset light to red\nrepeat 4 times:\n    say light\n    set light to next light after light` }, { run: ['red', 'green', 'amber', 'red'], keeps: [[['light', 'red']], [['light', 'green']], [['light', 'amber']], [['light', 'red']]] }] },
    { say: 'Remember true and false, for yes and no? Use a choice when there are more than two. An order that\'s new, paid or sent. A game that\'s running, won or lost.', do: [{ at: 'An order', swap: 'an Order is one of: fresh, paid and sent.\na Game is one of: running, won and lost.' }] },
    { say: 'Say what\'s possible. Then handle every case. And HUCO makes sure you don\'t forget one.', do: [{ swap: `${LIGHT}\n\nset light to red\ndepending on light:\n    red: say "Stop."\n    amber: say "Careful."\n    green: say "Go."` }, { spot: LIGHT }, { at: 'Then handle', spot: 'red: say "Stop."\n    amber: say "Careful."\n    green: say "Go."' }] },
    { say: 'Your turn. Next, a problem that has crashed more programs than any other. What if there\'s nothing there?', do: [{ card: ['Next: Maybe nothing', 'Your turn'] }] },
  ],
  steps: [
    {
      title: 'How big is your coffee?',
      text: ['The price depends on the size.'],
      source: 'a Size is one of: small, medium and large.\n\nto find price of size (Size):\n    depending on size:\n        small: return 2\n        medium: return 3\n        large: return 4\n\nsay price of large',
      task: 'Add a size, `huge`, that costs 6, and say its price.',
      hint: 'Add it to the first line. Then HUCO tells you what else is missing.',
      done: ({ output }) => /\b6\b/.test(output),
      answer: 'a Size is one of: small, medium, large and huge.\n\nto find price of size (Size):\n    depending on size:\n        small: return 2\n        medium: return 3\n        large: return 4\n        huge: return 6\n\nsay price of huge',
    },
    {
      title: 'Which way?',
      text: ['A robot looks north. Every time it turns right, it looks another way.'],
      source: 'a Direction is one of: north, east, south and west.\n\nset robot to north\nsay robot',
      task: 'Write `to find right of direction (Direction)`, and let the robot turn right four times, saying where it looks each time. It ends where it began.',
      hint: 'Like the traffic light: north gives east, east gives south, south gives west, and west gives north.',
      done: ({ output }) => /east\s+south\s+west\s+north\s*$/.test(output),
      answer: 'a Direction is one of: north, east, south and west.\n\nto find right of direction (Direction):\n    depending on direction:\n        north: return east\n        east: return south\n        south: return west\n        west: return north\n\nset robot to north\nsay robot\nrepeat 4 times:\n    set robot to right of robot\n    say robot',
    },
    {
      title: 'Rock, paper, scissors',
      text: ['What beats rock? Paper. What beats paper? Scissors. What beats scissors? Rock.'],
      source: 'a Hand is one of: rock, paper and scissors.\n\nto find winner over hand (Hand):\n    return hand\n\nfor each hand in a list of rock, paper and scissors:\n    say "{winner over hand} beats {hand}."',
      task: 'The phrase is wrong: nothing beats itself. Fix it with `depending on`.',
      hint: 'Under `depending on hand:`, write `rock: return paper`, and then the other two.',
      done: ({ output }) => /paper beats rock[\s\S]*scissors beats paper[\s\S]*rock beats scissors/.test(output),
      answer: 'a Hand is one of: rock, paper and scissors.\n\nto find winner over hand (Hand):\n    depending on hand:\n        rock: return paper\n        paper: return scissors\n        scissors: return rock\n\nfor each hand in a list of rock, paper and scissors:\n    say "{winner over hand} beats {hand}."',
    },
  ],
};
