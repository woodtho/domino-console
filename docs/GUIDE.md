# Domino: parent's guide

## What it is

A small black-and-white games console for the TV. There are no menus. Your child chooses
what to play by handling real objects:

- **Their animal token.** A panda, bear, bunny, black cat, dog or bird, one per child. Standing it in the
  slot says who's playing and wakes the TV.
- **Game discs.** A little record for each game. Dropping it into the well starts that
  game, right where they left off.

Each child has a daily play allowance. On the screen it's a string of 24 fairy lights;
on the console it's the outer LED ring round the token. When the lights run out, the game
saves itself and the screen says goodnight.

## Everyday use

1. **Token in.** The TV wakes and their animal appears in its room, waves, and waits.
2. **Disc in the well.** The record spins up on screen and the game starts from their save.
3. **The big round button** pauses and resumes.
4. **Lifting the disc** saves the game and goes back to the room. Putting it back resumes.
   Swapping to another disc is just lifting one and dropping in another.
5. **Taking the token out** saves and ends their turn. Another child can put their token in
   straight away; each child has their own saves for every disc.

Nothing needs switching off. After ten idle minutes the TV is put on standby. To power down
fully, press the button on the back, wait for the LEDs to go dark, then unplug it.

## Time

- Time only counts while a game is actually running (not paused, not on the room screen).
- With one minute left, the last lights turn amber and a small ring appears in the corner of
  the game, so the end is never a surprise.
- At zero the game saves and stops. A "see you tomorrow" night scene shows until the token
  comes out.
- Allowances reset at midnight (local time).

## The parent dashboard

Open the dashboard from a phone or laptop on the same Wi-Fi: `http://domino.local/`
(or the console's IP address). If you set a PIN, you'll be asked for it.

On the dashboard you can:

- see who's playing, which game, and time left today for every child;
- give or take away minutes (for any child, playing or not), or stop play for today;
- set each child's name, animal and daily allowance;
- add a new token or disc: put it on the console, and it appears as "new tag seen". Choose
  which child (token) or which game (disc) it belongs to.

## Adding a game

1. Copy the game file into `data/games` on the console (see `deploy/README.md` for copying
   over the network). Use games you own, copied from your own cartridges and discs.
2. Print a disc (`cad/out/game-disc.stl`, black) with an NFC coin inside, and stick the
   game's 2" round label in the centre recess.
3. Drop the disc in the well. On the dashboard, pick the game for the new tag.

### Game details and covers

Each game's box art, year, player count and genre come from the libretro database. The
friendly title and the short line about it are written by hand in `data/library.toml`;
you can edit them there. After adding games, run `discd library` on the console (see
`deploy/README.md`) and the new games get their details and covers. Games that already
have them are left alone. A game it can't recognise still shows, under its file name
with a plain cover.

## Adding a child

1. Print their animal token (`cad/out/token-<animal>.stl`) with an NFC coin inside.
2. Stand it in the slot. On the dashboard, give the new tag a name, animal and allowance.

## Controllers

Up to four controllers play at once, USB or Bluetooth (Xbox, PlayStation, Switch Pro and
Joy-Con, 8BitDo and most others). Each one's player number shows on its lights, and they
can come and go while a game is running.

**Pairing a Bluetooth controller** (once per controller), on the dashboard's **Controllers** tab:

1. Put the controller in pairing mode. Xbox: hold the small pair button on top until the
   Xbox button flashes quickly. PlayStation: hold Share/Create and PS until the light bar
   double-flashes. Switch Pro: hold the sync button until the lights sweep.
2. Press **Look for controllers** and wait 10 seconds.
3. Press **Pair** next to it.

From then on it reconnects by itself whenever it's switched on. The tab also shows each
connected controller's battery. **Rumble to find it** tells you which controller is which,
and **Swap** moves a controller to another player number. **Forget** unpairs one (to pair
it with something else).

## If something's wrong

| What you see | What to do |
|---|---|
| The TV stays dark when a token goes in | Check the TV's HDMI-CEC setting (it has a brand name: Anynet+, Bravia Sync, SimpLink…) and switch the TV to the console's input once by hand. |
| A disc shows a grey label with "?" | That tag isn't assigned yet. Assign it on the dashboard. |
| A game won't start (the "?" stays) | The game file is missing or its core isn't installed. Check the dashboard's game list. |
| A save is lost | A save that can't be read is kept as `.state.bad` next to it and the game starts fresh. Back up saves with `deploy/backup-saves.sh`. |
| A controller won't pair | Put it in pairing mode again right before pressing **Pair**. If it was paired with another device since, press **Forget** first. |
| A controller is connected but does nothing | It may be on a player number the game doesn't use: press **Swap** to make it player 1. |
| The case feels hot after an hour of N64 | Make sure the floor vents aren't blocked (hard surface, not carpet). |
