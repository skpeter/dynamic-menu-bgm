# Dynamic Menu BGM

Mod/ plugin for Super Smash Bros. Ultimate 13.0.5. While certain menus are open, it plays another
version of the song that's playing. It stays at the same point in the song and fades between each version.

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

Menus without a file play the original music that's in place either in your mods or from the game.

# Compatibility with Arc Randomizer
**[Arc Randomizer](https://github.com/Coolsonickirby/arc-randomizer)** is another Skyline plugin that can randomize content loaded in the game each time, such as menu songs. The mod is already compatible with it.
Use each picked song's own file name instead: `.../bgm_crs2_01_menu.nus3audio/rivals2_main_menu.nus3audio` gets its versions from `dynamic-menu-bgm/rivals2_main_menu/`. Only picks that have a folder switch.

See `examples/sd/` for how it should look.

### Optional config

`sd:/ultimate/dynamic-menu-bgm/config.toml`:

```toml
fade = 0.5      # seconds of crossfade; 0 = hard cut
debug = false   # true: log menus, every song the game opens, and other stuff
```

### Technical writeup
## How it stays in sync


## Limits

- Only works on SSBU 13.0.5
- No way to disable this on other menus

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
