// Chapter 25. See course/README.md for how a chapter is written.
const TODO = `a Todo has:
    a title (Text)
    a done (Boolean), default false`;
const SERVICE = `use json
use web

${TODO}

set todos to a list of new Todo with title "Buy milk"
set server to web server on port 8080
repeat forever:
    set request to next request to server
    if path of request is "/todos":
        reply to request with json of todos
    otherwise:
        reply to request with page "<h1>Hello!</h1>"`;
const SHORT = SERVICE.split('\n').slice(7).join('\n');
const WAIT = 'use web\n\nset server to web server on port 8080\nrepeat forever:\n    set request to next request to server\n    reply to request with page "<h1>Hello!</h1>"';

export default {
  id: '25-web',
  title: 'Project: a web service',
  files: { 'main.huco': `${SERVICE}\n` },
  beats: [
    { say: 'You open an app, and your messages are there. Where do they come from? Somewhere, a program is waiting for you to ask.', do: [{ swap: 'http://…/messages' }] },
    { say: 'The last chapter. Twenty-five. We build a program like that.', do: [{ card: ['Chapter 25: the last project', 'A web service'] }] },
    { say: 'It\'s a to-do list. We describe what a to-do is. A title, and whether it\'s done. You\'ve known how to do that since chapter thirteen.', do: [{ card: null }, { swap: TODO }, { at: 'A title', spot: 'a title (Text)' }, { at: 'and whether', spot: 'a done (Boolean)' }, { spot: null }] },
    { say: 'Programs talk to each other in a format that\'s called JSON. HUCO has a module for it. Use JSON.', do: [{ swap: `use json\n\n${TODO}\n\nset milk to a new Todo with title "Buy milk"\nsay json text of milk` }, { at: 'Use JSON', spot: 'use json' }] },
    { say: 'You give it a record, and get back a text that every other language understands, too.', do: [{ spot: null }, { at: 'and get', run: ['{"title":"Buy milk","done":false}'] }] },
    { say: 'Now, the waiting. For that, there\'s use web. We open a server, on port eighty eighty. That\'s like the number of a door.', do: [{ swap: WAIT }, { at: 'use web', spot: 'use web' }, { at: 'We open', spot: 'web server on port 8080' }] },
    { say: 'And then, forever. Wait for the next request, and reply to it. Every server in the world does this, day and night.', do: [{ spot: 'repeat forever:' }, { at: 'Wait for', spot: 'next request to server' }, { at: 'and reply', spot: 'reply to request with page "<h1>Hello!</h1>"' }] },
    { say: 'But what does the visitor want? That\'s in the path, the part of the address after the name.', do: [{ swap: SHORT }, { at: 'the path', spot: 'path of request is "/todos"' }] },
    { say: 'If it\'s slash todos, we answer with our list, as JSON. For everything else, there\'s a friendly page.', do: [{ spot: 'reply to request with json of todos' }, { at: 'For everything', spot: 'reply to request with page "<h1>Hello!</h1>"' }] },
    { say: 'That\'s it. That\'s the whole service. Fifteen lines.', do: [{ spot: null }, { swap: SERVICE }] },
    { say: 'We start it, open the address, and there it is.', do: [{ swap: 'http://127.0.0.1:8080/todos' }, { at: 'and there', run: ['[{"title":"Buy milk","done":false}]'] }] },
    { say: 'Your own program just answered a browser. With what you know, you can let people add to-dos, tick them off, and keep them in a file.', do: [] },
    { say: 'Now look back for a moment. In chapter one, you made a computer say hello.', do: [{ swap: 'say "Hello!"' }, { run: ['Hello!'] }] },
    { say: 'Since then, you\'ve learned to ask and to decide. To repeat, and to remember. To describe the world, and to teach new words.', do: [{ swap: 'set name to the answer to "Your name? "\nif age is more than 17:\nfor each guest in guests:\na Person has:\nto greet person (Text):' }, { at: 'to ask', spot: 'the answer to' }, { at: 'to decide', spot: 'if age is more than 17:' }, { at: 'To repeat', spot: 'for each guest in guests:' }, { at: 'To describe', spot: 'a Person has:' }, { at: 'and to teach', spot: 'to greet person (Text):' }] },
    { say: 'You handled failures, wrote tests, and used every part of your machine. That\'s everything there is to being a programmer. The rest is practice.', do: [{ swap: 'if it fails with problem:\ntest "it works":\ndo these at the same time:\non the graphics card, for each n from 1 to 1000:' }, { spot: 'if it fails with problem:' }, { at: 'wrote tests', spot: 'test "it works":' }, { at: 'and used', spot: 'do these at the same time:\non the graphics card, for each n from 1 to 1000:' }, { spot: null }] },
    { say: 'And those ideas aren\'t only true in HUCO. Every language you\'ll ever learn has them. You only need its words.', do: [] },
    { say: 'So, what will you build? Something small. Something for one person that you like. Start tonight.', do: [{ at: 'Something small', card: ['The end', 'Now build something'] }] },
    { say: 'Thank you for learning with me. And show us what you made.', do: [{ card: ['Thank you', 'You know HUCO'] }] },
  ],
  steps: [
    {
      title: 'Speak JSON',
      text: ['`json text of` turns a value into JSON.'],
      source: `use json\n\n${TODO}\n\nset milk to a new Todo with title "Buy milk"\nsay milk`,
      task: 'Say a list of two to-dos as JSON, one of them done.',
      hint: '`json text of (list of milk and tea)`. A to-do that is done: `a new Todo with title "Make tea" and done true`.',
      done: ({ output }) => { try { const list = JSON.parse(output); return Array.isArray(list) && list.length >= 2 && list.some((todo) => todo.done === true); } catch { return false; } },
      answer: `use json\n\n${TODO}\n\nset milk to a new Todo with title "Buy milk"\nset tea to a new Todo with title "Make tea" and done true\nsay json text of (list of milk and tea)`,
    },
    {
      title: 'Read JSON',
      text: ['This is what another program might send you. Curly brackets are written twice inside a text, and a quote as `\\"`.', '`member "city" of data` picks a part. It can be a text or a number, so you say which you expect: `text of json …` or `number of json …`.'],
      source: 'use json\n\nset data to json from "{{\\"city\\": \\"Pune\\", \\"degrees\\": 31}}"\nsay text of json (member "city" of data)',
      task: 'Say "It is 31.0 degrees in Pune."',
      hint: '`set degrees to number of json (member "degrees" of data)`',
      done: ({ source, output }) => /number of json/.test(source) && /31(\.0)? degrees in Pune/.test(output),
      answer: 'use json\n\nset data to json from "{{\\"city\\": \\"Pune\\", \\"degrees\\": 31}}"\nset city to text of json (member "city" of data)\nset degrees to number of json (member "degrees" of data)\nsay "It is {degrees} degrees in {city}."',
    },
    {
      title: 'Which page?',
      text: ['A web server can\'t run inside a browser page. But the part that decides what to answer is an ordinary phrase, and you can test it anywhere.', 'The whole service from the video is on GitHub too, with more to it: examples/todo-service.'],
      source: 'to find answer for path (Text):\n    return "Hello!"\n\ntest "the front page":\n    check that answer for "/" is "Hello!"\n\ntest "the to-dos":\n    check that answer for "/todos" is "Buy milk"\n\ntest "anything else":\n    check that answer for "/cake" is "Not found."',
      task: 'Make all three tests pass.',
      hint: '`if path is "/": return "Hello!"`, the same for "/todos", and at the end, `return "Not found."`.',
      done: ({ source, output }) => /"\/cake" is "Not found\."/.test(source) && (output.match(/PASS/g) ?? []).length === 3,
      answer: 'to find answer for path (Text):\n    if path is "/": return "Hello!"\n    if path is "/todos": return "Buy milk"\n    return "Not found."\n\ntest "the front page":\n    check that answer for "/" is "Hello!"\n\ntest "the to-dos":\n    check that answer for "/todos" is "Buy milk"\n\ntest "anything else":\n    check that answer for "/cake" is "Not found."',
    },
  ],
};
