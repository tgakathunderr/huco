// The programs offered on the front page.

export const EXAMPLES = [
  {
    name: 'Guests',
    source: `set guests to a list of "Ada", "Grace" and "Alan"

for each guest in guests:
    if guest is "Ada":
        say "Welcome back, {guest}."
    otherwise:
        say "Nice to meet you, {guest}."`,
  },
  {
    name: 'A guessing game',
    source: `set secret to a random number from 1 to 100
set guesses to 0
say "I'm thinking of a number between 1 and 100."

repeat forever:
    set guess to the answer to "Your guess: " as Integer or else 0
    add 1 to guesses
    if guess is 0:
        say "Please type a whole number."
    otherwise if guess is secret:
        say "Correct! You took {guesses} guesses."
        stop
    otherwise if guess is less than secret:
        say "Higher."
    otherwise:
        say "Lower."`,
  },
  {
    name: 'Your own words',
    source: `-- You can teach HUCO new phrases, then use them like any other.
to decide if n (Integer) is divisible by d (Integer):
    return remainder of n and d is 0

to cheer for name (Text):
    say "Go {name}!"

for each n from 1 to 10:
    if n is divisible by 3:
        cheer for "number {n}"
    otherwise:
        say n`,
  },
  {
    name: 'A shop',
    source: `a Product has:
    a name (Text)
    a price (Decimal)
    a stock (Integer), default 0

set tea to a new Product with name "Tea", price 3.5 and stock 12
set mug to a new Product with name "Mug" and price 8.0
set shop to a list of tea and mug

for each product in shop:
    if the stock of product is 0:
        say "{name of product}: sold out"
    otherwise:
        say "{name of product}: {price of product} ({stock of product} left)"`,
  },
  {
    name: 'Find the mistake',
    source: `-- The rule: refund orders held for thirty days or less.
-- There is one mistake below. Can you find it?
an Order has:
    a price (Decimal)
    a days-held (Integer)

to decide if order (Order) deserves a refund:
    if days-held of order is more than 30:
        return true
    return false

set order to a new Order with price 20.0 and days-held 5
if order deserves a refund:
    say "Refund {price of order}."
otherwise:
    say "No refund."`,
  },
];
