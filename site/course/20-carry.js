// Chapter 20. See course/README.md for how a chapter is written.
const SHAPE = `a Shape is one of:
    a Circle with radius (Decimal)
    a Square with side (Decimal)`;
const AREA = `${SHAPE}

to find area of shape (Shape), giving Decimal:
    depending on shape:
        Circle with radius r: return 3.14 times r times r
        Square with side s: return s times s`;
const TREE = `an Expression is one of:
    a Number with value (Integer)
    a Sum with left (Expression) and right (Expression)

to find result of e (Expression), giving Integer:
    depending on e:
        Number with value v: return v
        Sum with left l and right r:
            return result of l plus result of r`;

export default {
  id: '20-carry',
  title: 'Choices that carry data',
  beats: [
    { say: 'How big is a shape? Well, that depends. A circle has a radius. A square has a side.', do: [{ swap: 'radius of circle\nside of square' }] },
    { say: 'Chapter twenty. Choices that carry data.', do: [{ card: ['Chapter 20', 'Choices that carry data'] }] },
    { say: 'You know choices. Red, amber, or green. But each option can also bring something along.', do: [{ card: null }, { swap: 'a Light is one of: red, amber and green.' }, { at: 'But each', swap: SHAPE }] },
    { say: 'A Shape is one of two things. A circle, with a radius. Or a square, with a side. Never both, and never neither.', do: [{ spot: 'a Shape is one of:' }, { at: 'A circle', spot: 'a Circle with radius (Decimal)' }, { at: 'Or a square', spot: 'a Square with side (Decimal)' }, { spot: null }] },
    { say: 'You make one just like a record. New Circle, with radius two.', do: [{ swap: `${SHAPE}\n\nset coin to a new Circle with radius 2.0\nsay coin` }, { at: 'New Circle', spot: 'new Circle with radius 2.0' }, { spot: null }, { run: ['Circle with radius 2.0'] }] },
    { say: 'And to use it, you know the tool already. Depending on. This time, it also hands you what\'s inside.', do: [{ swap: AREA }, { at: 'Depending on', spot: 'depending on shape:' }] },
    { say: 'If it\'s a circle, call its radius r, and calculate with it. If it\'s a square, call its side s.', do: [{ spot: 'Circle with radius r: return 3.14 times r times r' }, { at: 'If it\'s a square', spot: 'Square with side s: return s times s' }] },
    { say: 'One phrase, for every kind of shape.', do: [{ spot: null }, { type: `${AREA}\n\nsay area of new Circle with radius 2.0\nsay area of new Square with side 3.0` }, { run: ['12.56', '9.0'] }] },
    { say: 'Now, somebody adds a triangle. In a big program, there might be fifty places that need to know about it.', do: [{ swap: AREA.replace('side (Decimal)', 'side (Decimal)\n    a Triangle with base (Decimal) and height (Decimal)') }, { spot: 'a Triangle with base (Decimal) and height (Decimal)' }] },
    { say: 'And HUCO shows you every single one. You can\'t forget the triangle anywhere.', do: [{ spot: null }, { problem: 'shape', line: 7, help: 'Add a case for each, or `anything else:`.' }] },
    { say: 'This is how games and apps think, too. What just happened? A click, at some place. A key, with a letter. Or somebody quit.', do: [{ swap: 'an Event is one of:\n    a Click with x (Integer) and y (Integer)\n    a Key with letter (Text)\n    a Quit\n\nto handle event (Event):\n    depending on event:\n        Click with x left and y top: say "At {left}, {top}"\n        Key with letter l: say "You pressed {l}"\n        Quit: say "Bye!"\n\nhandle new Click with x 3 and y 4\nhandle new Key with letter "q"\nhandle new Quit' }, { at: 'A click', spot: 'a Click with x (Integer) and y (Integer)' }, { at: 'A key', spot: 'a Key with letter (Text)' }, { at: 'Or somebody', spot: 'a Quit' }, { spot: null }, { run: ['At 3, 4', 'You pressed q', 'Bye!'] }] },
    { say: 'And now we put it together with the last chapter. What if an option carries more of its own kind?', do: [] },
    { say: 'An expression is a number. Or it\'s a sum of two expressions. Dolls again.', do: [{ swap: TREE }, { spot: 'a Number with value (Integer)' }, { at: 'Or it\'s', spot: 'a Sum with left (Expression) and right (Expression)' }] },
    { say: 'What\'s the result of a number? The number. And of a sum? The result on the left, plus the result on the right.', do: [{ spot: 'Number with value v: return v' }, { at: 'And of a', spot: 'return result of l plus result of r' }] },
    { say: 'Two plus three. Five. You\'ve just written the heart of a calculator. And, by the way, of a programming language.', do: [{ spot: null }, { swap: `${TREE}\n\nset two to a new Number with value 2\nset three to a new Number with value 3\nsay result of new Sum with left two and right three` }, { at: 'Five', run: ['5'] }] },
    { say: 'List every form a thing can have, give each what it needs, and let HUCO watch that you handle them all.', do: [{ swap: AREA }, { spot: SHAPE }, { at: 'and let', spot: 'depending on shape:' }] },
    { say: 'Your turn. Next, phrases that work for any type at all.', do: [{ card: ['Next: Works for any type', 'Your turn'] }] },
  ],
  steps: [
    {
      title: 'A triangle',
      text: ['The area of a triangle is its base, times its height, times 0.5.'],
      source: `${AREA}\n\nsay area of new Square with side 3.0`,
      task: 'Add a Triangle, and say the area of one with base 4.0 and height 5.0. It is 10.0.',
      hint: '`a Triangle with base (Decimal) and height (Decimal)`. Under depending on: `Triangle with base b and height h: return b times h times 0.5`.',
      done: ({ output }) => /\b10\.0\b/.test(output),
      answer: `${AREA.replace('side (Decimal)', 'side (Decimal)\n    a Triangle with base (Decimal) and height (Decimal)')}\n        Triangle with base b and height h: return b times h times 0.5\n\nsay area of new Square with side 3.0\nsay area of new Triangle with base 4.0 and height 5.0`,
    },
    {
      title: 'How did they pay?',
      text: ['Cash brings nothing along. A card has a number.'],
      source: 'a Payment is one of:\n    a Cash\n    a Card with number (Text)\n\nto describe payment (Payment):\n    say payment\n\ndescribe new Cash\ndescribe new Card with number "5512"',
      task: 'Make the phrase say "Paid in cash." or "Paid with card 5512."',
      hint: '`depending on payment:` with the two lines `Cash: say "…"` and `Card with number n: say "…{n}…"`.',
      done: ({ output }) => /paid in cash/i.test(output) && /paid with card 5512/i.test(output),
      answer: 'a Payment is one of:\n    a Cash\n    a Card with number (Text)\n\nto describe payment (Payment):\n    depending on payment:\n        Cash: say "Paid in cash."\n        Card with number n: say "Paid with card {n}."\n\ndescribe new Cash\ndescribe new Card with number "5512"',
    },
    {
      title: 'Teach it to multiply',
      text: ['The calculator from the video only knows how to add.'],
      source: `${TREE}\n\nset two to a new Number with value 2\nset three to a new Number with value 3\nset five to a new Sum with left two and right three\nsay result of five`,
      task: 'Add a Multiplication, and work out 2 times (2 plus 3). It is 10.',
      hint: 'It looks just like Sum, with `times` instead of `plus`. The left side is `two`, and the right side is `five`.',
      done: ({ source, output }) => /Multiplication/.test(source) && /\b10\b/.test(output),
      answer: `${TREE.replace('right (Expression)\n', 'right (Expression)\n    a Multiplication with left (Expression) and right (Expression)\n')}\n        Multiplication with left l and right r:\n            return result of l times result of r\n\nset two to a new Number with value 2\nset three to a new Number with value 3\nset five to a new Sum with left two and right three\nsay result of new Multiplication with left two and right five`,
    },
  ],
};
