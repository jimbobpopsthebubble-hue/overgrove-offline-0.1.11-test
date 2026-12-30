# Overgrove: how it is built

Written 27 December 2026. Replaces the Prism-based plan in `../launcher-design.md`, kept only for history.

## Decisions
- **All Rust, no Prism, no browser, no Qt.** Prism's core is no longer part of the product. `../prism-src` is reference only.
- **Budget:** about 100 MB of memory for the whole launcher, as Task Manager shows it.
- **Font:** Apple's SF Pro when it is installed on the PC, otherwise the bundled Inter. SF Pro's licence does not allow shipping it.
- **Minecraft textures are never shipped.** They are read from the player's own copy, or fetched from Mojang on first run.
- **No account, no full game.** Without a Microsoft sign-in Minecraft starts in its official demo mode. Offline profiles come only after an account that owns the game.
- **One world, one camera.** Every change starts at the player's feet and travels outward. Missing files arrive by minecart and stack up with the real progress. The portal is only for opening the game: it is built while the game starts and lights when the game's window is open.
- **Skins has its own room.** The player stands in a small dressing room that is the same for every instance, never on the island: an island the player built can look like anything there. A red curtain covers each change of skin.
- **Logs beside Cancel and Back.** The live log shows every step of a launch or download, then the game's own output.
- Motion is on by default, with a switch in Settings. Nothing is drawn while the game is in front or the window is minimised.

## Map
| File | Job |
|---|---|
| `src/main.rs` | Window, input, frame pacing, test scripts |
| `src/chrome.rs` | The borderless window: which part moves, resizes or closes it, and where it was left |
| `src/app.rs` | Pages, dialogs, what buttons do |
| `src/ui.rs` | Text, shapes, buttons, fields, keyboard focus (Direct2D) |
| `src/scene.rs` | Camera, player poses, launch sequence |
| `src/world.rs` | The six islands and all meshes |
| `src/gfx.rs`, `src/shaders` | Drawing (Direct3D 11) |
| `src/tex.rs` | Textures and skins |
| `src/app/browse.rs`, `jobs.rs` | Modrinth: search, filters, details, downloads in a queue |
| `src/horizon_mods.rs` | Horizon's mod library: what this build loads, checks, switching mods on |
| `src/schematic.rs`, `src/app/island.rs` | Custom islands: the editor, and reading schematics |
| `src/app/manage.rs`, `optimize.rs` | One instance: content, worlds and backups, pictures, log, options, Optimize and its undo |
| `src/app/new.rs` | New instance, bringing in from other launchers and files |
| `src/app/looks.rs`, `paint.rs` | Skins, outfits, capes, NameMC pick-up, the skin editor |
| `src/app/settings.rs` | Settings, accounts, privacy page, bug report |
| `src/app/welcome.rs`, `src/setup.rs` | Installer window; copying, shortcuts, Windows' program list, uninstall |
| `src/access.rs` | Screen readers (UI Automation): every control drawn is published by name |
| `src/life.rs` | Animals and weather: the game's own models and textures, drawn by `gfx.rs` |
| `src/modset.rs`, `src/app/mods.rs` | Earlier setups, what's new, lists, version change, the search for a broken mod, share codes |
| `src/desktop.rs` | Desktop shortcuts, the taskbar list, the tray icon, handing a second start to the first |
| `src/app/recap.rs`, `core/src/recap.rs` | Your time in Minecraft: the card, and the days it counts |
| `core/src/realms.rs` | The player's list of Realms |
| `src/update.rs`, `src/config.rs` | Overgrove's own updates; the three values the publisher fills in |
| `core/` | Versions, downloads, Java, every mod loader, accounts, starting the game, skin pack, import and export |

## Installer
The downloaded `Overgrove.exe` is the installer and the app. It copies itself to `%LOCALAPPDATA%\Programs\Overgrove` without asking for administrator rights and fetches the textures. While they download the island is plain clay; they then spread out from the player's feet.
Arguments: `--install` (no window), `--uninstall [--quiet]`, `--portable`. A file named `portable` beside the program does the same as `--portable`. Uninstalling never touches worlds.

## Rules that must stay
- Offline accounts unlock only after a Microsoft account that owns Minecraft has signed in.
- Imported instances never bring their own Java path or Java arguments: those could start any program.
- Updates run only when the download matches the SHA-256 that GitHub reports.
- Horizon starts only for an account that owns Minecraft: it has no demo and would play the whole game. The sign-in goes to its standard input, never to a file or the command line.
- Horizon, its mods and Adoptium's Java are used only when their SHA-256 matches.
- While an instance is being played it can't be deleted, repaired or optimized, and Overgrove doesn't update itself.
- Share codes carry only Modrinth and Horizon IDs and a fixed list of harmless game settings, and everything read from one is checked. There is no server behind them.
- Mods Horizon's library withdraws are switched off, never deleted.
- NameMC is opened in the player's browser, never read by the launcher.

## The borderless window
Settings, Appearance, "Borderless window", on by default. The window keeps every style of a normal one; `WM_NCCALCSIZE` only takes the title bar away, and `WM_NCHITTEST` tells Windows which part of the top row is a title bar, a button or an edge. So dragging, snapping, shadows, round corners and the layouts on maximize are Windows' own. Whatever is drawn under the pointer (`Ui::over`) can be clicked, and the rest of the top 64 units moves the window. The buttons have a panel of their own, because islands and rooms of any colour pass behind them.

Windows runs its own loop while a window is moved or resized, so drawing one picture is a function (`frame()`) that a timer also calls from there.

## Why there are no gaps
Each block texture has its own layer, so neighbours cannot bleed in. Corners are whole 1/256ths of a block, so touching blocks share them exactly, and a block that has settled is never moved by the animation.

## Testing
`../.tools/shoot.sh "wait 3; shot a.png; skins; wait 2; shot b.png; quit"` runs the launcher on a hidden Windows desktop, so nothing appears on screen. Use low priority and one heavy job at a time.

`../.tools/wintest.sh <home folder>` asks a real window about its edges and buttons, maximizes, minimizes, moves and reopens it.

`../.tools/uia.ps1` presses buttons by name, the way a screen reader does.

## Before a public release
1. `MICROSOFT_APP` in `src/config.rs`: app ID from Microsoft, then Mojang's approval. Until then sign-in, capes and offline accounts are locked and Minecraft opens as its demo. Try sign-in, skin and cape changes with a real account.
2. `REPOSITORY` in `src/config.rs`: "owner/name", which turns on updates and opens bug reports on GitHub.
3. Code signing, whenever wanted. Without it Windows shows a warning on the first start.
