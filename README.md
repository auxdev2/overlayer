<p align="center"><img src="assets/icon.png" width="128" alt="overlayer"></p>

# overlayer

Show the game you are playing in Discord.

Games from itch.io, and most small games, never appear in Discord, because they
never talk to Discord themselves. Discord only knows about a game when the game tells it, and
a small indie build has no reason to. So you play something for two hours and
your profile still says nothing.

`overlayer` fills that gap from the outside. It watches the processes on
your machine, and when one of the games in your list starts, it tells Discord
what you are playing over Discord's own local socket. Nothing is added to the
game, nothing is injected into it, and the game does not need to know.

**327 KB, no dependencies, Linux.**

## How it works

1. Every few seconds it reads `/proc` and looks for a process whose name is in
   your games list.
2. When one appears, it connects to Discord's local IPC socket
   (`$XDG_RUNTIME_DIR/discord-ipc-0`), completes the handshake, and sends a
   `SET_ACTIVITY` frame: the game's name, "Playing", and a large image.
3. When the process disappears, it clears the activity again.

That is the same protocol the official SDK uses; the difference is only who
sends it.

## Setup

Discord will not show an activity that does not come from a registered
application, so make one once:

1. Open <https://discord.com/developers/applications> and press **New
   Application**. Any name works, `itch.io` is a good one.
2. Copy the **Application ID**.
3. Optional: under **Rich Presence → Art Assets**, upload an image named
   `itch` so the activity has a picture instead of a blank square.

Then write your games into `~/.config/overlayer/games.conf`, one per line:

```ini
# process name       = what Discord should show
TheFreakCircus      = The Freak Circus
DDLC                = Doki Doki Literature Club
MyGame              = My Game
```

The process name is the executable's name, which is what you see in `htop` or
`ps`. For a Ren'Py game it is the launcher's binary; for a build with a
`start.sh` it is whatever that script starts.

Run it:

```sh
overlayer --client-id 1234567890123456789
```

## Usage

```
overlayer --client-id <ID> [OPTIONS]

--client-id <ID>     Discord application id (see Setup)
-c, --config <FILE>  Games file (default: ~/.config/overlayer/games.conf)
-w, --watch <PAIR>   Add a game now: process-name=Display Name (repeatable)
-i, --interval <SEC> How often to look (default: 5)
    --once           Look once, set the activity, and exit
-l, --list           Print the games being watched and exit
-h, --help           Print the help
-V, --version        Print the version
```

Check your list before you run it for real:

```console
$ overlayer --list
  thefreakcircus           The Freak Circus
  ddlc                     Doki Doki Literature Club
```

## What it is not

- **Not an overlay.** It changes what your Discord profile shows; it does not
  draw anything on top of the game. A real overlay means hooking the game's
  renderer, which is a different and much more invasive project.
- **Linux only.** It reads `/proc` and speaks to Discord over a unix socket.
- **Not a launcher.** Start your game however you like; this only watches.

## Install

```sh
cargo build --release
install -Dm755 target/release/overlayer ~/.local/bin/overlayer
```

Keep it running in the background, or start it with your session.

## Tests

```sh
cargo test
```

Five tests, including one that opens a real unix socket, plays the part of
Discord, and checks the handshake and the `SET_ACTIVITY` frame byte for byte.

## License

MIT. See [LICENSE](LICENSE).
