// Chapter 22. See course/README.md for how a chapter is written.
const TICKET = `to find ticket for age (Integer):
    if age is less than 6: return 0
    if age is less than 18: return 5
    return 9`;
const TESTS = `test "small children go free":
    check that ticket for 5 is 0

test "eighteen is grown up":
    check that ticket for 17 is 5
    check that ticket for 18 is 9`;

export default {
  id: '22-prove',
  title: 'Prove it works',
  files: { 'tickets.huco': `${TICKET}\n\n${TESTS}\n` },
  beats: [
    { say: 'Your program is finished. Does it work? You think so. But how do you know?', do: [{ swap: TICKET }] },
    { say: 'Chapter twenty-two. Prove it works.', do: [{ card: ['Chapter 22', 'Prove it works'] }] },
    { say: 'Until now, you ran it, looked at the numbers, and nodded. That works once. But will you look again after every change? Every number?', do: [{ card: null }, { swap: `${TICKET}\n\nsay ticket for 5\nsay ticket for 17\nsay ticket for 18` }, { run: ['0', '5', '9'] }] },
    { say: 'Let the computer do that. Write down what must be true, and it checks it for you.', do: [{ swap: `${TICKET}\n\ntest "small children go free":\n    check that ticket for 5 is 0` }] },
    { say: 'A test has a name, that says what should be the case. And below it, check that.', do: [{ spot: 'test "small children go free":' }, { at: 'And below', spot: 'check that ticket for 5 is 0' }] },
    { say: 'Now run it, and you get one word. Pass.', do: [{ spot: null }, { at: 'Pass', run: ['PASS  small children go free'] }] },
    { say: 'Which cases should you test? The edges. Mistakes live where one rule ends, and the next one begins.', do: [{ at: 'The edges', swap: `${TICKET}\n\n${TESTS}` }] },
    { say: 'Seventeen, and eighteen. Not thirty-four. Thirty-four is boring.', do: [{ spot: 'ticket for 17 is 5\n    check that ticket for 18 is 9' }] },
    { say: 'Now it\'s months later, and somebody changes one little thing. At most eighteen.', do: [{ spot: null }, { swap: `${TICKET}\n\ntest "eighteen is grown up":\n    check that ticket for 17 is 5\n    check that ticket for 18 is 9` }, { at: 'At most', type: `${TICKET.replace('less than 18', 'at most 18')}\n\ntest "eighteen is grown up":\n    check that ticket for 17 is 5\n    check that ticket for 18 is 9` }] },
    { say: 'It looks fine. But the test knows better. The left side is five, and the right side is nine.', do: [{ at: 'But the test', run: [], stops: 'The left side is 5 and the right side is 9.', stopsAt: 8 }] },
    { say: 'It shows you which check it was, and both values. You don\'t have to search. You know.', do: [{ spot: 'ticket for 18 is 9' }] },
    { say: 'On your own computer, you run all the tests in a file with one command. HUCO test.', do: [{ swap: 'huco test tickets.huco' }, { run: ['PASS  small children go free', 'PASS  eighteen is grown up', '2 passed, 0 failed.'] }] },
    { say: 'Tests only run when you ask for them. When you run your program normally, they\'re quiet, and cost you nothing.', do: [] },
    { say: 'And here\'s a secret of good programmers. They write the test first. It fails, of course. Then they write the phrase, until it passes.', do: [{ swap: 'to find double of n (Integer):\n    return 0\n\ntest "double works":\n    check that double of 4 is 8' }, { at: 'It fails', run: [], stops: 'The left side is 0 and the right side is 8.', stopsAt: 5 }, { at: 'Then they', type: 'to find double of n (Integer):\n    return n times 2\n\ntest "double works":\n    check that double of 4 is 8' }, { at: 'until it', run: ['PASS  double works'] }] },
    { say: 'Because then you know what you want, before you build it.', do: [] },
    { say: 'Found a mistake somewhere? Write a test that shows it, and then repair it. That mistake will never come back unseen.', do: [] },
    { say: 'Test, with a name. Check that, with something that must be true. And look at the edges.', do: [{ swap: TESTS }, { spot: 'test "small children go free":' }, { at: 'Check that', spot: 'check that ticket for 5 is 0' }, { at: 'And look', spot: 'check that ticket for 17 is 5\n    check that ticket for 18 is 9' }] },
    { say: 'Your turn. Next, we leave the browser. HUCO on your own computer.', do: [{ card: ['Next: On your own computer', 'Your turn'] }] },
  ],
  steps: [
    {
      title: 'Your first test',
      text: ['There is a phrase here, but nothing that proves it is right.'],
      source: 'to find area of room (Integer) by (Integer):\n    return 0',
      task: 'The first line isn\'t even HUCO yet. Write a phrase `area of w (Integer) by h (Integer)`, and a test that checks that 3 by 4 is 12.',
      hint: '`to find area of w (Integer) by h (Integer):`, then `return w times h`. Below that, `test "rooms":` and `check that area of 3 by 4 is 12`.',
      done: ({ source, output }) => /check that .*12/.test(source) && /PASS/.test(output),
      answer: 'to find area of w (Integer) by h (Integer):\n    return w times h\n\ntest "rooms":\n    check that area of 3 by 4 is 12',
    },
    {
      title: 'The test is right',
      text: ['This test fails. The test is right: the mistake is in the phrase.'],
      source: 'to decide if password (Text) is safe:\n    return length of password is more than 8\n\ntest "eight letters are enough":\n    check that "12345678" is safe\n\ntest "seven are not":\n    check that not ("1234567" is safe)',
      task: 'Repair the phrase, without touching the tests.',
      hint: 'More than 8 starts at 9. What you want is `at least 8`.',
      done: ({ source, output }) => /"12345678" is safe/.test(source) && /not \("1234567" is safe\)/.test(source) && (output.match(/PASS/g) ?? []).length === 2,
      answer: 'to decide if password (Text) is safe:\n    return length of password is at least 8\n\ntest "eight letters are enough":\n    check that "12345678" is safe\n\ntest "seven are not":\n    check that not ("1234567" is safe)',
    },
    {
      title: 'Test first',
      text: ['The tests are here already. The phrase isn\'t finished.', 'A year is a leap year when it can be divided by 4. But not when it can be divided by 100. Unless it can be divided by 400.'],
      source: 'to decide if year (Integer) is a leap year:\n    return remainder of year and 4 is 0\n\ntest "every fourth year":\n    check that 2024 is a leap year\n    check that not (2025 is a leap year)\n\ntest "but not every hundred years":\n    check that not (1900 is a leap year)\n\ntest "except every four hundred":\n    check that 2000 is a leap year',
      task: 'Make all three pass.',
      hint: 'Leave early: `if remainder of year and 400 is 0: return true`, then the same with 100 and `false`.',
      done: ({ source, output }) => /1900/.test(source) && (output.match(/PASS/g) ?? []).length >= 3,
      answer: 'to decide if year (Integer) is a leap year:\n    if remainder of year and 400 is 0: return true\n    if remainder of year and 100 is 0: return false\n    return remainder of year and 4 is 0\n\ntest "every fourth year":\n    check that 2024 is a leap year\n    check that not (2025 is a leap year)\n\ntest "but not every hundred years":\n    check that not (1900 is a leap year)\n\ntest "except every four hundred":\n    check that 2000 is a leap year',
    },
  ],
};
