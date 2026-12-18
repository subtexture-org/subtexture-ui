# subtexture-ui

One window onto subtexture: **Pan** (images), **ravel** (a soul's memory),
**git-lex** (a soul's repo), **horae** (the render queue) and **punctum**
(judging pictures), each in its own section, switched from the bar at the top.
The familiar chosen in the list on the left stays chosen in every section.

Each section talks to one daemon and nothing else:

| Section | Daemon | Default address |
|---|---|---|
| Pan | `pand` | `http://127.0.0.1:7403` |
| ravel | `raveld` | `http://127.0.0.1:7402` |
| git-lex | `gitlexd` | `http://127.0.0.1:7401` |
| horae | `horaed` | `http://127.0.0.1:7405` |
| punctum | `punctumd` | `http://127.0.0.1:7404` |

A section whose daemon is not running is shown switched off, with the
address it tried, and switches itself on when the daemon answers. So with
only Pan installed, this is a Pan app.

## Run

```bash
cd web && npm install && npm run build && cd ..
cargo run --release
```

It listens on `http://127.0.0.1:8400` and opens a browser tab.

Ports come from the flags, then from `[ports]` in
`~/.config/subtexture/config.toml` (keys `subtexture_ui`, `pan`, `ravel`,
`gitlex`, `horae`, `punctum`, `syrinx`, and for the System page `iris`,
`arke` and `copia`), then from the stack's standard ports below. A daemon's
flag takes a whole URL; the config gives a port on `127.0.0.1`.

`GET /api/health` answers at once without asking any daemon, so a supervisor
such as `subtexture up` can tell the server itself is running.

| Flag | Default | |
|---|---|---|
| `--port <n>` | `8400` | Where subtexture-ui listens. Fails if the port is taken. |
| `--pand <url>` | `http://127.0.0.1:7403` | |
| `--raveld <url>` | `http://127.0.0.1:7402` | |
| `--gitlexd <url>` | `http://127.0.0.1:7401` | |
| `--horaed <url>` | `http://127.0.0.1:7405` | |
| `--punctumd <url>` | `http://127.0.0.1:7404` | |
| `--punctum-judge <org/store>` | | Whose choices punctum records: the punctumd store every trial goes to. May be left out when punctumd serves one store. |
| `--syrinx <url>` | `http://127.0.0.1:7400` | The list of familiars and stores. |
| `--data <dir>` | `~/.subtexture-ui` | Caches, and ratings waiting to be saved to Pan. |
| `--no-open` | | Do not open a browser tab. |
| `--web <dir>` | `./web/dist` | The built page, read on every request. |

For page work, run `npm run dev` in `web/` as well: Vite serves the page on
`http://localhost:5180` and forwards `/api` to 8400.

## The rules

These hold for every change.

1. **A section talks only to its own daemon, and only over HTTP.** No
   section reads a repo, a store or a file on disk, and none runs git.
2. **A section never uses another section's code.** Both halves are
   checked: `build.rs` refuses a Rust build where `src/pan`, `src/ravel` or
   `src/gitlex` reaches anything in the crate but `crate::shared`, and
   `web/scripts/check-sections.mjs` (run by `npm run build`) refuses a page
   where `web/src/sections/<x>` imports from outside its folder, `src/shared`
   or a package `package.json` declares.
3. **API calls only.** Every feature is made of calls to a daemon. Caching
   what a daemon returned is fine; downloading a store's embeddings in bulk,
   or an offline build step, is not. If a feature needs something a daemon
   does not offer, the daemon gets it; the page does not work around it.
4. **Keys and the address bar belong to the section on screen.** The address
   reads `#<section>/…`, so any view can be sent as a link.

## Pan

The Pan section is a fast viewer and rater for a Pan store: a grid, a full
size view with a filmstrip, sets by day, a filter, and ratings and flags from
the keyboard. Ratings and flags are saved to Pan, which also writes them into
each image's own metadata; a mark is answered at once and saved a moment
later, and marks made anywhere else show up within a minute.

| Key | Does |
|---|---|
| `←` `→` | previous / next image |
| `↑` `↓` | up / down a row in the grid; previous / next in the full-size view |
| `Home` `End` `PgUp` `PgDn` | first, last, four rows up or down |
| `Enter` `Space` | full size, and back |
| `E` | full size |
| `G` `Esc` | back to the grid |
| `R` or `\` | a random image from the set, among those the filter shows; for finding older work that browsing newest-first never reaches |
| `Shift` + `R` or `\` | back to the image you were on before the last random jump; press again to keep going back |
| `1`–`5` | stars |
| `0` | no stars |
| `P` | pick (white flag) |
| `X` | reject (black flag) |
| `U` | no flag |
| `,` (`<`) | flag one step toward pick: reject becomes no flag, no flag becomes pick |
| `.` (`>`) | flag one step toward reject: pick becomes no flag, no flag becomes reject |
| `Shift` + `↑` | one star more; an unrated image gets 4, as 3 is average. Stops at 5 |
| `Shift` + `↓` | one star less; an unrated image gets 3, average. Stops at 1; `0` clears |
| `Shift` + any mark | mark, then move to the next image |
| `=` `-` | bigger / smaller thumbnails |
| `S` | SAM 3's regions on / off: outlines over the full-size image, and a list in the right panel of each noun SAM 3 was asked for and how many it found. Point at a noun to light it; click it to show it alone |
| `O` | pose overlay on / off: the skeleton of each person pand's pose stage found, over the full-size image; the person's left side warm, right side cool |
| `T` | text overlay on / off: the render request and the caption, side by side over the full-size image, whole. The slider beside its switch in the top bar sets how strongly it shows. On a clip it shows the render prompt and, as clips have no captions yet, Pan's description of the clip, while the clip plays |
| `T` with `S` | with SAM 3's regions on too, each word in the overlay that SAM 3 found takes its outline's colour: point at the word to light the outline, click it to show that one alone. A word SAM 3 was asked for and did not find gets a dotted underline |
| `Shift` + `T` | colour the overlay's words by kind, or stop: nouns gold, verbs rose, adjectives blue |
| `Tab` | hide / show both side panels |
| `Shift` + `Tab` | hide / show every panel, filmstrip included |

### Videos

Videos sit beside photos, not among them: the left rail has **All photos**
with the image sets, and **All videos** with the video sets. A clip shows as
its still and its length, moves when the mouse is over it, and plays with
`Enter` or a double click. The right panel says where it sits in Pan: its
video sets, and the still it was made from, which opens in All photos. That
is all on purpose: this section is for finding and placing a clip. Watching
in full screen, playlists and ordering belong to a video app of its own.
Clips take stars and flags with the same keys as photos, saved to Pan the same way.

The address of a video is `#pan/<store>/@videos/<video>`, or
`#pan/<store>/@videos:<set>/<video>` inside a video set.

## ravel

Every soul raveld holds, with its memory drawn as a timeline: single
memories along the bottom, each row above summarising windows twice as long.
Click anything to read it; `Esc` clears the selection. The coloured overlay
is what the soul wakes up with.

## git-lex

Every repo gitlexd holds, grouped by kit, newest commit first, with a sync
button where gitlexd says the graph needs one. Each repo is drawn as a
spiral of its documents, from the first commit at the centre to now at the
rim.

Three things git-lex-ui read from disk, which gitlexd does not serve yet,
are missing until it does:

- **The spiral.** It dates each document by the commits that touched it.
  Until gitlexd serves each commit's changed files, a repo shows why it
  cannot be drawn.
- **A document's text** in the right panel.
- **How far a graph is behind its repo.** Until gitlexd reports the repo's
  HEAD, the list says which commit each graph is built to, not whether that
  is the newest.

## punctum

Judging pictures two at a time, on one question (an axis in punctumd:
Punctum, Aesthetic, Technical and so on). Choose the question, whose
pictures (the familiar on screen, or everyone's) and, if you like, one of
their sets, then `enter`. The sitting covers the whole window: nothing is on
screen but the two pictures.

| Key | |
|---|---|
| `←` `→` | Pick the picture that arrow points at. |
| `↑` (or `space`) | Can't choose: recorded as a skip; nothing is learned from it. |
| `↓` (or `n`) | Neither: a mild dislike of both. |
| `shift+←` `shift+→` | Reject that picture: marked rejected in Pan, and the screen counts for nothing. |
| `?` | The keys; the decision clock stops while they show. |
| `esc` | Finish. |

Every choice goes to the judge's punctumd store (`--punctum-judge`). Choices
not yet taken by punctumd are kept in the browser and sent when it answers,
so closing the tab loses nothing. The pictures and the list of sets come
from the Pan section's routes.
