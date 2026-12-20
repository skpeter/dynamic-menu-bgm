//! dynamic_menu_bgm: while certain menus are up, plays another version of the song that is
//! playing, at the same point in the song, with a short crossfade. Smash Ultimate 13.0.5.
//!
//! Setup is by folder only. For a song the game plays from a file named `<name>.nus3audio`,
//! put its other versions in `sd:/ultimate/dynamic-menu-bgm/<name>/`, one file per menu:
//!   css.nus3audio    character select   (CharaSelectScene)
//!   sss.nus3audio    stage select       (StageSelectScene)
//!   rules.nus3audio  rules screen       (MeleeRuleScene)
//!   menu.nus3audio   main menu          (MainMenuScene)
//!   <Any>Scene.nus3audio                that scene, by its game name
//! `<name>` is the file name the game opens: `bgm_crs2_01_menu` for an ARCropolis mod of the
//! menu theme, or the picked file's own name with arc-randomizer. Plain .nus3audio files as
//! made by the usual converters work: no re-encoding.
//!
//! How: the game streams BGM from the file and decodes it one 20 ms Opus packet at a time
//! (nn::codec::HardwareOpusDecoder). The plugin recognises each packet of the playing file
//! (a hash of its bytes gives its frame number), works out the same moment in the wanted
//! version (loop starts lined up, loop bodies stretched to each other: drift spread evenly),
//! and hands the decoder that version's packet instead. For the crossfade, the version fading
//! out is decoded at the same time by the plugin's own software decoder and mixed in.
//! Only plain function hooks on SDK symbols; the current scene is read by polling.

use serde::Deserialize;
use skyline::nn::fs::FileHandle;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const ROOT: &str = "sd:/ultimate/dynamic-menu-bgm";

// ---- config (optional) --------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(default)]
struct Config {
    /// Seconds of crossfade between versions; 0 = hard cut.
    fade: f32,
    /// Log scenes, every song the game opens, and what was found for it.
    debug: bool,
}

impl Default for Config {
    fn default() -> Self { Config { fade: 0.5, debug: false } }
}

static CONFIG: Mutex<Option<Arc<Config>>> = Mutex::new(None);

fn config() -> Arc<Config> {
    CONFIG.lock().unwrap().clone().unwrap_or_default()
}

fn load_config() -> Config {
    let path = format!("{}/config.toml", ROOT);
    let c = match std::fs::read_to_string(&path) {
        Ok(t) => toml::from_str::<Config>(&t).unwrap_or_else(|e| {
            println!("[dynamic-menu-bgm] config.toml does not parse ({}): defaults used", e);
            Config::default()
        }),
        Err(_) => Config::default(),
    };
    println!("[dynamic-menu-bgm] ready: versions from {}/<song>/, fade {} s", ROOT, c.fade);
    c
}

/// File name of a version -> the scene it is for (lowercase).
fn scene_of(stem: &str) -> Option<String> {
    let s = stem.to_lowercase();
    Some(match s.as_str() {
        "css" | "charaselect" | "character_select" => "charaselectscene".into(),
        "sss" | "stageselect" | "stage_select" => "stageselectscene".into(),
        "rules" | "rule" | "meleerule" => "meleerulescene".into(),
        "menu" | "mainmenu" | "main_menu" => "mainmenuscene".into(),
        "title" => "titlescene".into(),
        _ if s.ends_with("scene") => s,
        _ => return None,
    })
}

// ---- songs --------------------------------------------------------------------------------

/// One version of a song: its bytes and where each Opus packet is.
struct Track {
    name: String,
    data: Vec<u8>,
    /// (offset, length) of each packet, its 8-byte header included.
    frames: Vec<(usize, usize)>,
    spf: i64,        // samples per packet
    preskip: i64,
    loop_start: i64,
    loop_end: i64,
    channels: i32,
}

fn be32(b: &[u8], at: usize) -> Option<u32> { Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?)) }
fn le32(b: &[u8], at: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?)) }

/// Samples in an Opus packet, from its TOC byte (RFC 6716 3.1).
fn opus_samples(p: &[u8]) -> i64 {
    let Some(&toc) = p.first() else { return 0 };
    let cfg = toc >> 3;
    let per = match cfg {
        0..=11 => [480, 960, 1920, 2880][(cfg & 3) as usize],
        12..=15 => [480, 960][(cfg & 1) as usize],
        _ => [120, 240, 480, 960][(cfg & 3) as usize],
    };
    let n = match toc & 3 { 0 => 1, 1 | 2 => 2, _ => p.get(1).map_or(0, |b| (b & 0x3f) as i64) };
    per * n
}

fn parse_track(name: &str, data: Vec<u8>) -> Result<Track, String> {
    let b = &data;
    let head = &b[..b.len().min(0x200)];
    let at = head.windows(4).position(|w| w == b"ADOF").ok_or("not a nus3audio file")?;
    let pack = le32(b, at + 8).ok_or("truncated")? as usize;
    if b.get(pack..pack + 4) != Some(b"OPUS") { return Err("not an Opus (lopus) track".into()); }
    let samples = be32(b, pack + 0x08).ok_or("truncated")? as i64;
    let channels = be32(b, pack + 0x0c).ok_or("truncated")? as i32;
    let rate = be32(b, pack + 0x10).ok_or("truncated")?;
    let mut loop_start = be32(b, pack + 0x14).ok_or("truncated")? as i64;
    let mut loop_end = be32(b, pack + 0x18).ok_or("truncated")? as i64;
    let nx = pack + be32(b, pack + 0x20).ok_or("truncated")? as usize;
    if le32(b, nx) != Some(0x80000001) { return Err("no NX Opus header".into()); }
    if rate != 48000 { return Err(format!("sample rate {} (48000 expected)", rate)); }
    let stride = u16::from_le_bytes(b.get(nx + 0xa..nx + 0xc).ok_or("truncated")?.try_into().unwrap()) as usize;
    let preskip = u16::from_le_bytes(b.get(nx + 0x1c..nx + 0x1e).ok_or("truncated")?.try_into().unwrap()) as i64;
    let d = nx + le32(b, nx + 0x10).ok_or("truncated")? as usize;
    if le32(b, d) != Some(0x80000004) { return Err("no NX Opus data".into()); }
    let end = (d + 8 + le32(b, d + 4).ok_or("truncated")? as usize).min(b.len());
    let mut frames = Vec::new();
    let mut off = d + 8;
    while off + 8 <= end {
        let len = 8 + be32(b, off).unwrap() as usize;
        if len <= 8 || off + len > end { break; }
        frames.push((off, len));
        off += if stride >= len { stride } else { len };
    }
    if frames.is_empty() { return Err("no Opus packets".into()); }
    let spf = opus_samples(&b[frames[0].0 + 8..frames[0].0 + frames[0].1]);
    if spf <= 0 { return Err("unreadable Opus packet".into()); }
    if loop_end <= 0 || loop_end > samples { loop_end = samples; }
    if loop_start >= loop_end { loop_start = 0; }
    Ok(Track { name: name.into(), data, frames, spf, preskip, loop_start, loop_end, channels })
}

/// The packet of `to` that plays at the moment packet `f` of `from` starts; None: `to` has
/// nothing there (its intro is shorter, so silence).
fn map_frame(from: &Track, to: &Track, f: u32) -> Option<u32> {
    let t = f as i64 * from.spf - from.preskip;
    let (fb, tb) = (from.loop_end - from.loop_start, to.loop_end - to.loop_start);
    let u = if t < from.loop_start || fb <= 0 {
        t - from.loop_start + to.loop_start              // intros: lined up at the loop start
    } else {
        to.loop_start + (t - from.loop_start) * tb / fb  // bodies: stretched onto each other
    };
    let x = u + to.preskip;
    if x < 0 { return None; }
    let i = (x + to.spf / 2) / to.spf;                   // nearest packet: within half a packet
    (i < to.frames.len() as i64).then_some(i as u32)
}

fn fnv(b: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for &x in b { h ^= x as u64; h = h.wrapping_mul(0x100000001b3); }
    h
}

/// A song the game has open.
struct Stream {
    path: String,
    /// None until the plugin thread has looked for versions.
    song: Option<Song>,
    /// Frame of the playing file the decoder last got (to pick between identical packets).
    last: u32,
    active: Option<Arc<Track>>,   // None: the playing file itself
    fade_from: Option<Arc<Track>>,
    fade_pos: u32,
    fade_len: u32,
}

struct Song {
    base: Arc<Track>,
    /// scene (lowercase) -> version
    versions: HashMap<String, Arc<Track>>,
    /// packet hash -> frame numbers in the playing file
    index: HashMap<u64, Vec<u32>>,
}

static STREAMS: Mutex<Option<HashMap<u64, Stream>>> = Mutex::new(None);
static SCENE: Mutex<String> = Mutex::new(String::new());
static TRACKS: Mutex<Option<HashMap<String, Arc<Track>>>> = Mutex::new(None);

thread_local! {
    /// Set on the plugin's own thread (its file reads are not the game's) and around its own
    /// decoder (its packets are not the game's).
    static OWN: Cell<bool> = const { Cell::new(false) };
}
fn own() -> bool { OWN.with(|c| c.get()) }

static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
fn ms() -> u128 { START.get_or_init(std::time::Instant::now).elapsed().as_millis() }

macro_rules! debug {
    ($($t:tt)*) => { if config().debug { println!("[dynamic-menu-bgm] {} {}", ms(), format!($($t)*)); } };
}

fn same(a: &Option<Arc<Track>>, b: &Option<Arc<Track>>) -> bool {
    match (a, b) { (None, None) => true, (Some(x), Some(y)) => Arc::ptr_eq(x, y), _ => false }
}

fn load_track(path: &str, name: &str) -> Option<Arc<Track>> {
    if let Some(t) = TRACKS.lock().unwrap().as_ref().and_then(|m| m.get(path)) { return Some(t.clone()); }
    let data = std::fs::read(path).map_err(|e| println!("[dynamic-menu-bgm] cannot read {}: {}", path, e)).ok()?;
    match parse_track(name, data) {
        Ok(t) => {
            let t = Arc::new(t);
            TRACKS.lock().unwrap().get_or_insert_with(HashMap::new).insert(path.into(), t.clone());
            Some(t)
        }
        Err(e) => { println!("[dynamic-menu-bgm] {}: {}: left out", path, e); None }
    }
}

/// `<name>` of ".../<name>.nus3audio"
fn stem(path: &str) -> String {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    file.strip_suffix(".nus3audio").or_else(|| file.strip_suffix(".NUS3AUDIO")).unwrap_or(file).to_string()
}

/// The versions folder for a song name (case-insensitive), if there is one.
fn versions_dir(name: &str) -> Option<String> {
    let want = name.to_lowercase();
    std::fs::read_dir(ROOT).ok()?.flatten()
        .find(|e| e.path().is_dir() && e.file_name().to_string_lossy().to_lowercase() == want)
        .map(|e| format!("{}/{}", ROOT, e.file_name().to_string_lossy()))
}

/// Plugin thread: the song's versions, or None when it has no folder.
fn load_song(path: &str) -> Option<Song> {
    let name = stem(path);
    let Some(dir) = versions_dir(&name) else {
        debug!("{}: no folder {}/{}/: plays as is", path, ROOT, name);
        return None;
    };
    let base = load_track(path, &name)?;
    let mut versions = HashMap::new();
    for e in std::fs::read_dir(&dir).ok()?.flatten() {
        let file = e.file_name().to_string_lossy().to_string();
        if !file.to_lowercase().ends_with(".nus3audio") { continue; }
        let v = stem(&file);
        let Some(scene) = scene_of(&v) else {
            println!("[dynamic-menu-bgm] {}/{}: not a menu name (css, sss, rules, menu, title or a ...Scene name): left out", dir, file);
            continue;
        };
        let Some(t) = load_track(&format!("{}/{}", dir, file), &v) else { continue };
        if t.channels != base.channels || t.spf != base.spf {
            println!("[dynamic-menu-bgm] {}/{}: {} channels, {} samples a packet; the song has {} and {}: left out",
                     dir, file, t.channels, t.spf, base.channels, base.spf);
            continue;
        }
        versions.insert(scene, t);
    }
    if versions.is_empty() {
        println!("[dynamic-menu-bgm] {}: no usable versions in {}", path, dir);
        return None;
    }
    let mut index: HashMap<u64, Vec<u32>> = HashMap::new();
    for (i, &(o, l)) in base.frames.iter().enumerate() {
        index.entry(fnv(&base.data[o..o + l])).or_default().push(i as u32);
    }
    let mut list: Vec<String> = versions.iter().map(|(s, t)| format!("{} for {}", t.name, s)).collect();
    list.sort();
    println!("[dynamic-menu-bgm] {}: versions {}", name, list.join(", "));
    Some(Song { base, versions, index })
}

// ---- file hooks ---------------------------------------------------------------------------

#[skyline::hook(replace = skyline::nn::fs::OpenFile)]
unsafe fn open_file(h: *mut FileHandle, path: *const u8, mode: i32) -> u32 {
    let r = original!()(h, path, mode);
    if r == 0 && !own() {
        let p = skyline::from_c_str(path);
        if p.to_lowercase().ends_with(".nus3audio") {
            debug!("open {:#x} {}", (*h).handle, p);
            STREAMS.lock().unwrap().get_or_insert_with(HashMap::new).insert((*h).handle, Stream {
                path: p, song: None, last: 0, active: None, fade_from: None, fade_pos: 0, fade_len: 0,
            });
        }
    }
    r
}

#[skyline::hook(replace = skyline::nn::fs::CloseFile)]
unsafe fn close_file(h: FileHandle) {
    if let Some(m) = STREAMS.lock().unwrap().as_mut() { m.remove(&h.handle); }
    original!()(h)
}

// ---- scene --------------------------------------------------------------------------------

/// [main+0x523cd78] -> +0x20 -> +0x60 -> name at +0x10 ("MainMenuScene", "CharaSelectScene", ...).
/// Game 13.0.5. Empty between scenes.
const SCENE_ROOT: usize = 0x523cd78;

unsafe fn ptr_at(a: usize) -> usize {
    if a < 0x1000 || a % 8 != 0 { 0 } else { *(a as *const usize) }
}

unsafe fn scene_now() -> String {
    let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
    let p = ptr_at(ptr_at(ptr_at(text + SCENE_ROOT) + 0x20) + 0x60);
    if p == 0 { return String::new(); }
    let name = (p + 0x10) as *const u8;
    let mut s = String::new();
    for i in 0..48 {
        let c = *name.add(i);
        if !(32..=126).contains(&c) { break; }
        s.push(c as char);
    }
    if s.ends_with("Scene") { s } else { String::new() }
}

fn tick(scene: &str) {
    let pending: Vec<(u64, String)> = STREAMS.lock().unwrap().as_ref()
        .map(|m| m.iter().filter(|(_, s)| s.song.is_none() && !s.path.is_empty()).map(|(h, s)| (*h, s.path.clone())).collect())
        .unwrap_or_default();
    for (h, path) in pending {
        let song = load_song(&path);
        if let Some(s) = STREAMS.lock().unwrap().as_mut().and_then(|m| m.get_mut(&h)) {
            if song.is_none() { s.path.clear(); }   // (looked: nothing to do for this one)
            s.song = song;
        }
    }
    let key = scene.to_lowercase();
    let mut g = STREAMS.lock().unwrap();
    let Some(m) = g.as_mut() else { return };
    for s in m.values_mut() {
        let Some(song) = &s.song else { continue };
        let want = song.versions.get(&key).cloned();
        if same(&want, &s.active) { continue; }
        let name = |t: &Option<Arc<Track>>| t.as_ref().map_or("(the song)".to_string(), |t| t.name.clone());
        println!("[dynamic-menu-bgm] {} {}: {} -> {}", ms(), scene, name(&s.active), name(&want));
        let len = (config().fade.max(0.0) * 1000.0 / 20.0).round() as u32;
        if s.fade_pos < s.fade_len && same(&want, &s.fade_from) {
            s.fade_pos = s.fade_len - s.fade_pos;   // back to the version still fading out: turn around
        } else {
            s.fade_pos = 0;
            s.fade_len = len;
        }
        s.fade_from = std::mem::replace(&mut s.active, want);
    }
}

// ---- decoder ------------------------------------------------------------------------------

extern "C" {
    #[link_name = "\u{1}_ZN2nn5codec19HardwareOpusDecoder17DecodeInterleavedEPmPiPsmPKvm"]
    fn hw_decode(this: *mut u8, consumed: *mut usize, samples: *mut i32, out: *mut i16, out_size: usize, input: *const u8, in_size: usize) -> u32;
    #[link_name = "\u{1}_ZN2nn5codec11OpusDecoder17DecodeInterleavedEPmPiPsmPKvm"]
    fn sw_decode(this: *mut u8, consumed: *mut usize, samples: *mut i32, out: *mut i16, out_size: usize, input: *const u8, in_size: usize) -> u32;
    #[link_name = "\u{1}_ZN2nn5codec28GetOpusDecoderWorkBufferSizeEii"]
    fn opus_work_size(rate: i32, channels: i32) -> usize;
    #[link_name = "\u{1}_ZN2nn5codec21InitializeOpusDecoderEPNS0_15OpusDecoderTypeEiiPvm"]
    fn opus_init(dec: *mut u8, rate: i32, channels: i32, work: *mut u8, size: usize) -> u32;
    #[link_name = "\u{1}_ZN2nn5codec21DecodeOpusInterleavedEPNS0_15OpusDecoderTypeEPmPiPsmPKvm"]
    fn opus_decode(dec: *mut u8, consumed: *mut usize, samples: *mut i32, out: *mut i16, out_size: usize, input: *const u8, in_size: usize) -> u32;
}

/// What the game's decoder gets instead of its packet.
enum Sub {
    Packet(Arc<Track>, u32),
    Silence,   // the version has nothing at this moment (shorter intro)
}

/// The version fading out, its packet for this moment (None: silent there), and the new
/// version's gain over this packet.
struct FadeJob { track: Arc<Track>, frame: Option<u32>, g0: f32, g1: f32 }

struct Plan { orig_len: usize, sub: Option<Sub>, fade: Option<FadeJob> }

static DECODES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

unsafe fn plan(input: *const u8, in_size: usize) -> Option<Plan> {
    if input.is_null() || in_size < 8 || own() { return None; }
    let len = 8 + u32::from_be_bytes(*(input as *const [u8; 4])) as usize;
    if len > in_size { return None; }
    let pkt = std::slice::from_raw_parts(input, len);
    let h = fnv(pkt);
    let mut g = STREAMS.lock().ok()?;
    for s in g.as_mut()?.values_mut() {
        let Some(song) = &s.song else { continue };
        let Some(cands) = song.index.get(&h) else { continue };
        let next = s.last.wrapping_add(1);
        let f = *cands.iter().min_by_key(|f| (**f as i64 - next as i64).unsigned_abs())?;
        s.last = f;
        let at = |t: &Option<Arc<Track>>| -> Option<Sub> {
            let t = t.as_ref()?;
            Some(match map_frame(&song.base, t, f) { Some(i) => Sub::Packet(t.clone(), i), None => Sub::Silence })
        };
        let sub = at(&s.active);
        let mut fade = None;
        if s.fade_pos < s.fade_len {
            let (track, frame) = match &s.fade_from {
                Some(t) => (t.clone(), map_frame(&song.base, t, f)),
                None => (song.base.clone(), Some(f)),
            };
            let l = s.fade_len as f32;
            fade = Some(FadeJob { track, frame, g0: s.fade_pos as f32 / l, g1: (s.fade_pos + 1) as f32 / l });
            s.fade_pos += 1;
        }
        let n = DECODES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if n % 250 == 0 && config().debug {
            let what = match &sub { None => "the song".to_string(), Some(Sub::Silence) => "silence".into(),
                                     Some(Sub::Packet(t, i)) => format!("{} packet {}", t.name, i) };
            println!("[dynamic-menu-bgm] decode: packet {}/{} of the song -> {}", f, song.base.frames.len(), what);
        }
        return Some(Plan { orig_len: len, sub, fade });
    }
    None
}

/// The plugin's own software Opus decoder, for the version fading out.
struct Private { obj: Vec<u64>, _work: Vec<u8>, channels: i32, at: Option<(usize, u32)> }
static PRIV: Mutex<Option<Private>> = Mutex::new(None);

unsafe fn fade_mix(job: &FadeJob, out: *mut i16, samples: i32) {
    if samples <= 0 { return; }
    let ch = job.track.channels as usize;
    let mut pcm = vec![0i16; 5760 * ch];
    let mut got = 0i32;
    if let Some(frame) = job.frame {
        let mut g = PRIV.lock().unwrap();
        if g.as_ref().map_or(true, |p| p.channels != job.track.channels) {
            let size = opus_work_size(48000, job.track.channels);
            let mut work = vec![0u8; size.max(1)];
            let mut obj = vec![0u64; 0x100];   // (OpusDecoderType: 2 KB is far more than it needs)
            let r = opus_init(obj.as_mut_ptr() as *mut u8, 48000, job.track.channels, work.as_mut_ptr(), size);
            if r != 0 {
                println!("[dynamic-menu-bgm] fade: the Opus decoder did not start ({:#x}): hard cuts", r);
                return;
            }
            *g = Some(Private { obj, _work: work, channels: job.track.channels, at: None });
        }
        let p = g.as_mut().unwrap();
        let id = Arc::as_ptr(&job.track) as usize;
        let decode = |p: &mut Private, i: u32, pcm: &mut Vec<i16>| -> i32 {
            let Some(&(o, l)) = job.track.frames.get(i as usize) else { return 0 };
            let (mut used, mut n) = (0usize, 0i32);
            OWN.with(|c| c.set(true));
            let r = opus_decode(p.obj.as_mut_ptr() as *mut u8, &mut used, &mut n, pcm.as_mut_ptr(), pcm.len() * 2,
                                job.track.data.as_ptr().add(o), l);
            OWN.with(|c| c.set(false));
            if r == 0 { n } else { 0 }
        };
        if p.at != Some((id, frame)) {   // not where it left off: warm up on the 3 packets before
            for k in (1..=3u32).rev() {
                if frame >= k { decode(p, frame - k, &mut pcm); }
            }
        }
        got = decode(p, frame, &mut pcm);
        p.at = Some((id, frame + 1));
    }
    let n = samples.min(got.max(0)) as usize;
    let o = std::slice::from_raw_parts_mut(out, samples as usize * ch);
    for i in 0..samples as usize {
        let gn = job.g0 + (job.g1 - job.g0) * (i as f32 / samples as f32);
        for c in 0..ch {
            let old = if i < n { pcm[i * ch + c] as f32 } else { 0.0 };
            o[i * ch + c] = (o[i * ch + c] as f32 * gn + old * (1.0 - gn)).clamp(-32768.0, 32767.0) as i16;
        }
    }
}

macro_rules! decode_hook {
    ($name:ident, $target:ident) => {
        #[skyline::hook(replace = $target)]
        unsafe fn $name(this: *mut u8, consumed: *mut usize, samples: *mut i32, out: *mut i16, out_size: usize, input: *const u8, in_size: usize) -> u32 {
            let Some(plan) = plan(input, in_size) else {
                return original!()(this, consumed, samples, out, out_size, input, in_size);
            };
            let r = match &plan.sub {
                Some(Sub::Packet(t, i)) => {
                    let (o, l) = t.frames[*i as usize];
                    let r = original!()(this, consumed, samples, out, out_size, t.data.as_ptr().add(o), l);
                    // the game moves on by its own packet's length, whatever this one's was
                    if r == 0 && !consumed.is_null() { *consumed = plan.orig_len; }
                    r
                }
                Some(Sub::Silence) => {
                    let r = original!()(this, consumed, samples, out, out_size, input, in_size);
                    if r == 0 && !samples.is_null() && !out.is_null() {
                        let ch = plan.fade.as_ref().map_or(2, |j| j.track.channels as usize);
                        std::ptr::write_bytes(out, 0, (*samples).max(0) as usize * ch);
                    }
                    r
                }
                None => original!()(this, consumed, samples, out, out_size, input, in_size),
            };
            if r == 0 && !samples.is_null() {
                if let Some(job) = &plan.fade { fade_mix(job, out, *samples); }
            }
            r
        }
    };
}

decode_hook!(hw_decode_hook, hw_decode);
decode_hook!(sw_decode_hook, sw_decode);

#[skyline::main(name = "dynamic_menu_bgm")]
pub fn main() {
    ms();
    skyline::install_hooks!(open_file, close_file, hw_decode_hook, sw_decode_hook);
    std::thread::spawn(|| {
        OWN.with(|c| c.set(true));
        *CONFIG.lock().unwrap() = Some(Arc::new(load_config()));
        let mut last = String::new();
        loop {
            let now = unsafe { scene_now() };
            if !now.is_empty() && now != last {
                debug!("scene \"{}\"", now);
                last = now.clone();
                *SCENE.lock().unwrap() = now;
            }
            tick(&last);
            std::thread::sleep(Duration::from_millis(16));
        }
    });
}
