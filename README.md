# Dynamic Menu BGM

Skyline plugin for Super Smash Bros. Ultimate 13.0.5. While certain menus are open, it plays another
version of the song that's playing. It stays at the same point in the song and crossfades over 0.5 s.
For example, Rivals of Aether II's *Main Menu* mix turns into its *Fighter Select* mix on the character
select screen, and back when you leave.

**Status:** working in OpenSmash (game 13.0.5, real ARCropolis), tested with plain `.nus3audio` files.
Not yet run on a Switch or an emulator.

## Install

Requires [ARCropolis](https://github.com/Raytwo/ARCropolis/releases) (and Skyline, which it already uses).

Extract a release zip onto the SD root, or copy:

```
atmosphere/contents/01006A800016E000/romfs/skyline/plugins/libdynamic_menu_bgm.nro
```

## Adding versions

Make a folder named after the song file the game plays, and put one `.nus3audio` per menu in it:

```
sd:/ultimate/dynamic-menu-bgm/
└── bgm_crs2_01_menu/          <- the song's file name, without .nus3audio
    ├── css.nus3audio          <- plays on character select
    └── sss.nus3audio          <- (optional) plays on stage select
```

| File name | Menu |
|---|---|
| `css` | character select |
| `sss` | stage select |
| `rules` | rules screen |
| `menu` | main menu |
| `title` | title screen |
| `<Name>Scene` | any scene by its game name, e.g. `CharaSelectScene` |

Menus without a file play the song itself. Songs without a folder are never touched.

**Which name?** `bgm_crs2_01_menu` is Ultimate's menu theme: the file a normal menu-music mod replaces
(`mods/<your mod>/stream;/sound/bgm/bgm_crs2_01_menu.nus3audio`). With **arc-randomizer**, use each
picked song's own file name instead: `.../bgm_crs2_01_menu.nus3audio/rivals2_main_menu.nus3audio` gets its
versions from `dynamic-menu-bgm/rivals2_main_menu/`. Only picks that have a folder switch.

Versions are ordinary `.nus3audio` files (lopus, 48 kHz), as the usual converters make them. No
re-encoding is needed, and the files don't need the same length or bitrate.

`examples/sd/` shows the layout.

### Optional config

`sd:/ultimate/dynamic-menu-bgm/config.toml`:

```toml
fade = 0.5      # seconds of crossfade; 0 = hard cut
debug = false   # true: log menus, every song the game opens, and which versions were found
```

## How it stays in sync

The menu theme keeps playing across main menu → rules → stage select → character select without
restarting. The game streams it from the file and decodes one 20 ms Opus packet at a time with
`nn::codec::HardwareOpusDecoder`. The plugin hooks that decoder:

1. **Find the moment.** Each packet of the playing song is recognised by a hash of its bytes, which
   gives its packet number.
2. **Find the same moment in the other version.** Intros are lined up at the loop start (a shorter
   intro is silent where it has nothing). Loop bodies are stretched onto each other, so any length
   difference is spread evenly across the loop. Accuracy: ±10 ms.
3. **Swap the packet.** The decoder gets that version's packet instead. The game is told it used its
   own packet, so its streaming isn't disturbed.
4. **Crossfade.** The version fading out is decoded alongside by the plugin's own software decoder
   (SDK `nn::codec`) and mixed in with linear ramps. Switching back mid-fade reverses from where it is.

The switch reaches the mixer ~75 ms after the menu changes. The current menu is read by polling the
game's scene record (`[main+0x523cd78] → +0x20 → +0x60 → name at +0x10`). Only plain function hooks
on SDK symbols are used: no inline hooks or code patches.

## Limits

- **Game 13.0.5 only.** The scene pointer is version-specific; nothing else is.
- **Menus are scenes.** The main menu's sub-screens (Smash, Spirits, Vault…) are all `MainMenuScene`.
- **Lopus (Opus) BGM only.** Each version must have the song's channel count and packet duration (all
  standard converters use 20 ms). Others are logged and left out.

## Build

```sh
cargo install cargo-skyline
cargo skyline build --release
```

NRO: `target/aarch64-skyline-switch/release/libdynamic_menu_bgm.nro`

SD zip:

```sh
bash scripts/package-sd.sh
# Windows: powershell -File scripts/package-sd.ps1
```

## Tools (optional)

The plugin doesn't need these.

- `tools/nxopus.c`: inspect, decode and encode lopus `.nus3audio` (links against libopus).
- `tools/make_versions.py`: pre-aligns versions into identical layouts with `nxopus`.
