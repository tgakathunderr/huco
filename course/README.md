# Making the course

Each chapter is one script, `site/course/ID.js`: what the voice says, what happens on the screen, and the practice steps. Everything else is made from it, so the site and the video always match.

1. **Write** `site/course/ID.js` and add it to `site/course/index.js`.
2. **Speak it** with [Melfield](https://melfield.unikai.in), UnikAI Lab's offline text-to-speech: turn on its local API (Settings › Advanced), then `node course/voice.mjs ID`. The voice is Eve, which uses Pocket TTS. Check a voice's licence before using another: Jean, for example, comes from recordings for non-commercial use only. This writes `ID.m4a` and `ID.json` (how long each line takes).
3. **Test it** from `site`: `npm test`. It runs every program in the chapter, and fails if the film shows something HUCO doesn't really say.
4. **Export the video**, if you want one: `python course/video.py ID a-folder`. It also writes subtitles.
5. **Join them** into the full course: `python course/join.py a-folder`. It also writes the times of the chapters, for a video's description.

`site/film.js` decides what is on the screen at any moment; `site/draw.js` draws it.

What an action can do (`at` names the words in the sentence where it starts):

| Action | What happens |
| --- | --- |
| `swap: code` | Shows other code. Clears what was said and kept |
| `type: code` | Edits the code on the screen into this |
| `run: [line, …]` | The computer says these lines. `typed` lists what a person answers, `lines` the code line of each output where it can't be found, `keeps` the notes after each line |
| `stops: words, stopsAt: line` | With `run`: the program then fails with this message, at this line |
| `problem: words, help: text` | Marks what HUCO finds wrong, with its advice. `line` says where, if the words are there twice |
| `spot: words` | Points at a part of the code, also over several lines; `null` ends it |
| `keep: [[name, value], …]` | Notes under the computer: what it remembers. A list as value makes a cell for each |
| `card: [small, big]` | A title that fills the screen; `null` ends it |

Code that starts with `huco ` is a command, and an `http:` address is a page: the tests run them with the real `huco` (built in `compiler/`) on the chapter's `files`, and skip them where it isn't built.
