// Chapter 17. See course/README.md for how a chapter is written.
const ACCOUNT = `an Account has:
    an owner (Text)
    a balance (Integer), default 0`;
const DEPOSIT = `to deposit coins (Integer) into account (changing Account):
    if coins is less than 1: fail with "That is no money."
    add coins to the balance of account`;
const WITHDRAW = `to withdraw coins (Integer) from account (changing Account):
    if coins is more than the balance of account:
        fail with "There is only {balance of account}."
    subtract coins from the balance of account`;
const BANK = `${ACCOUNT}

${DEPOSIT}

${WITHDRAW}

set accounts to an empty map from Text to Account
set item "ada" of accounts to a new Account with owner "Ada"
set item "max" of accounts to a new Account with owner "Max"
deposit 50 into item "ada" of accounts
deposit 20 into item "max" of accounts
`;
const SHOW = `
for each key and account in accounts:
    say "{owner of account}: {balance of account}"`;

export default {
  id: '17-bank',
  title: 'Project: a bank',
  beats: [
    { say: 'A bank is a serious program. No money may appear out of nowhere. None may disappear.', do: [{ swap: 'set ada to 50\nset max to 20' }] },
    { say: 'Chapter seventeen. Our second project.', do: [{ card: ['Chapter 17: a project', 'A bank'] }] },
    { say: 'We begin with the thing itself. What is an account? It has an owner, and a balance. And a new one is empty.', do: [{ card: null }, { swap: ACCOUNT }, { at: 'an owner', spot: 'an owner (Text)' }, { at: 'and a balance', spot: 'a balance (Integer)' }, { at: 'And a new', spot: ', default 0' }] },
    { say: 'Then, what can you do with it? Put money in, and take money out. Two phrases.', do: [{ spot: null }, { swap: 'deposit 50 into ada\nwithdraw 30 from ada' }] },
    { say: 'Here\'s the first. Notice the word changing. It means that this phrase may change the account you give it. More on that in the next chapter.', do: [{ swap: DEPOSIT }, { at: 'the word changing', spot: 'changing' }] },
    { say: 'And before it does anything, it checks. Depositing minus fifty would be a clever way to rob somebody.', do: [{ spot: 'if coins is less than 1: fail with "That is no money."' }] },
    { say: 'Taking money out has a rule, too. You can\'t take more than there is.', do: [{ spot: null }, { swap: WITHDRAW }, { at: 'You can\'t', spot: 'coins is more than the balance of account' }] },
    { say: 'Look at the order. First the check. Then the change. If the check fails, the last line never runs, and the money stays where it is.', do: [{ at: 'First the', spot: 'if coins is more than the balance of account:\n        fail with "There is only {balance of account}."' }, { at: 'Then the', spot: 'subtract coins from the balance of account' }] },
    { say: 'Let\'s try it.', do: [{ spot: null }, { swap: `${ACCOUNT}\n\n${WITHDRAW}\n\nset ada to a new Account with owner "Ada", balance 50\nwithdraw 30 from ada\nsay balance of ada\nwithdraw 30 from ada` }, { keep: [['balance of ada', '50']] }, { run: ['20'], stops: 'There is only 20.', stopsAt: 7, keeps: [[['balance of ada', '20']]] }] },
    { say: 'The first time, it worked. The second time, the bank said no. Exactly as it should.', do: [] },
    { say: 'Now, a bank has many customers. So we need to look accounts up, by name. That\'s a map.', do: [{ at: 'So we need', swap: 'set accounts to an empty map from Text to Account\nset item "ada" of accounts to a new Account with owner "Ada"' }, { spot: 'map from Text to Account' }] },
    { say: 'And then the most dangerous thing a bank does. Send money from one person to another.', do: [{ swap: 'try:\n    withdraw 80 from item "ada" of accounts\n    deposit 80 into item "max" of accounts\nif it fails with problem:\n    say "Refused: {problem}"' }] },
    { say: 'Out of one account, into the other. And in that order! If Ada doesn\'t have enough, the first line fails, and Max never gets money that doesn\'t exist.', do: [{ spot: 'withdraw 80 from item "ada" of accounts' }, { at: 'into the other', spot: 'deposit 80 into item "max" of accounts' }, { at: 'If Ada', spot: 'if it fails with problem:' }] },
    { say: 'That\'s how real programs are made. Not one big clever thing, but small phrases, that each keep a promise.', do: [{ spot: null }] },
    { say: 'Records, for what there is. Phrases, for what you can do. Failures, for what must never happen. And a map, to find everything again.', do: [{ swap: 'an Account has:\nto withdraw coins (Integer) from account:\nfail with "There is only {balance of account}."\nset accounts to an empty map' }, { spot: 'an Account has:' }, { at: 'Phrases', spot: 'to withdraw coins (Integer) from account:' }, { at: 'Failures', spot: 'fail with "There is only {balance of account}."' }, { at: 'And a map', spot: 'set accounts to an empty map' }] },
    { say: 'This is the end of part two. You can build real things now. The whole bank is waiting for you below. Go and break it, if you can.', do: [{ spot: null }, { at: 'You can build', card: ['End of part 2', 'You can build things'] }] },
    { say: 'And then comes part three. Mastery.', do: [{ card: ['Next: part 3', 'Your turn'] }] },
  ],
  steps: [
    {
      title: 'The whole bank',
      text: ['Everything from the video, in one program.', 'Run it, and read it from top to bottom once.'],
      source: `${BANK}${SHOW}`,
      task: 'Open an account for Zoe with 100 in it, and let Ada take out 10.',
      hint: '`set item "zoe" of accounts to a new Account with owner "Zoe" and balance 100`. Then `withdraw 10 from item "ada" of accounts`. Both go above the last two lines.',
      done: ({ output }) => /ada: 40\b/i.test(output) && /zoe: 100\b/i.test(output),
      answer: `${BANK}set item "zoe" of accounts to a new Account with owner "Zoe" and balance 100\nwithdraw 10 from item "ada" of accounts\n${SHOW}`,
    },
    {
      title: 'Send money',
      text: ['Ada wants to send Max 80, but she only has 50. As it is, the program stops.'],
      source: `${BANK}\nwithdraw 80 from item "ada" of accounts\ndeposit 80 into item "max" of accounts\n${SHOW}`,
      task: 'Catch the failure, say why it was refused, and still show both accounts. Nobody\'s money may have changed.',
      hint: 'Put both lines in `try:`, and add `if it fails with problem:`.',
      done: ({ output }) => /only 50/.test(output) && /ada: 50\b/i.test(output) && /max: 20\b/i.test(output),
      answer: `${BANK}\ntry:\n    withdraw 80 from item "ada" of accounts\n    deposit 80 into item "max" of accounts\nif it fails with problem:\n    say "Refused: {problem}"\n${SHOW}`,
    },
    {
      title: 'Is all the money still there?',
      text: ['However often money is sent around, all accounts together must hold the same as before. Banks check that every night.'],
      source: `${BANK}\nwithdraw 15 from item "ada" of accounts\ndeposit 51 into item "max" of accounts\n${SHOW}`,
      task: 'Somebody made a typing mistake here, and money appeared out of nowhere. Add up all balances and say "Total: …". Then fix the mistake, so that it is 70 again.',
      hint: 'Before the last loop, `set total to 0`. Inside it, `add balance of account to total`. After it, say the total. The mistake is in one of the two lines above.',
      done: ({ output }) => /total: 70\b/i.test(output),
      answer: `${BANK}\nwithdraw 15 from item "ada" of accounts\ndeposit 15 into item "max" of accounts\n\nset total to 0${SHOW}\n    add balance of account to total\nsay "Total: {total}"`,
    },
  ],
};
