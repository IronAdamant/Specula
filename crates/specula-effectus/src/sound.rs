//! Sound recipes generated from an entry's arguments (the JSON format of `specula-audio`'s
//! synthesiser, docs/design/AUDIO.md): a larger fire is lower and fuller, a larger explosion lower
//! and longer. Each recipe declares its loudness, which the renderer meets (a test renders every
//! recipe at the corners of its arguments and measures it).

use specula_core::{dmath, Json};

fn round(x: f64, places: f64) -> f64 {
    dmath::round_f64(x * places) / places
}

/// `log2(x)`, deterministic.
fn log2(x: f64) -> f64 {
    dmath::log2_f64(x)
}

fn parse(text: String) -> Json {
    Json::parse(&text).unwrap_or_else(|e| panic!("a generated recipe is JSON: {e}\n{text}"))
}

/// A fire's bed of flame and its crackle, as a seamless loop. `radius`: metres (the fire's
/// natural radius times its size).
pub fn fire(radius: f64, seed: u64) -> Json {
    // Each doubling of the fire: a lower bed, more crackle, 1.5 LU louder (a torch -31.5, a brazier
    // -30, a bonfire -25), held to -40..-25 (a deep roar is loud to the ear and quiet to a meter: louder would clip).
    let doublings = log2((radius / 0.16).max(1e-3));
    let loudness = round((-30.0 + 1.5 * doublings).clamp(-40.0, -25.0), 10.0);
    // A larger fire is more roar than crackle: its crackles sit lower against the bed (and keep
    // its peaks under the ceiling at its loudness).
    let quiet = (1.5 * doublings).clamp(0.0, 8.0);
    let (lo, hi) = (round(-14.0 - quiet, 10.0), round(-2.0 - quiet, 10.0));
    let bed = round((420.0 * dmath::exp2_f64(-0.35 * doublings)).clamp(160.0, 1400.0), 1.0);
    let crackles = (60.0 + 10.0 * doublings).clamp(30.0, 120.0) as u64;
    let interval = round(3.9 / crackles as f64, 10000.0);
    parse(format!(
        r#"{{"sound": 1, "name": "effectus_fire", "notes": "Effectus fire: a bed of flame, a hiss, crackles and the odd pop (a seamless loop).",
  "bus": "sfx", "seed": {seed}, "duration": 4.0, "loop": {{"crossfade": 0.5}}, "loudness": {loudness},
  "layers": [
    {{"name": "bed", "gain_db": -6, "source": {{"wave": "noise", "color": "brown"}},
      "filters": [{{"type": "lowpass", "cutoff": {bed}, "q": 0.5}}], "fx": [{{"type": "tremolo", "rate": 0.75, "depth": 0.3}}]}},
    {{"name": "hiss", "gain_db": -20, "source": {{"wave": "noise", "color": "pink"}},
      "filters": [{{"type": "bandpass", "cutoff": 1500, "q": 0.6}}]}},
    {{"name": "crackles", "length": 0.01, "gain_db": {{"rand": [{lo}, {hi}]}}, "source": {{"wave": "noise"}},
      "env": {{"attack": 0.0003, "decay": {{"rand": [0.004, 0.02]}}, "sustain": 0, "release": 0.002}},
      "filters": [{{"type": "highpass", "cutoff": {{"rand": [1800, 4500]}}, "q": 2}}],
      "repeat": {{"count": {crackles}, "interval": {interval}, "jitter": {jitter}}}}},
    {{"name": "pops", "at": 0.2, "length": 0.01, "gain_db": {pops}, "source": {{"wave": "noise"}},
      "env": {{"attack": 0.0005, "decay": 0.03, "sustain": 0, "release": 0.005}},
      "filters": [{{"type": "bandpass", "cutoff": {{"rand": [500, 1200]}}, "q": 3}}],
      "repeat": {{"count": 12, "interval": 0.33, "jitter": 0.15}}}}
  ]}}"#,
        jitter = round(interval * 0.45, 10000.0),
        pops = round(-6.0 - quiet, 10.0),
    ))
}

/// An explosion: a crack, a falling boom, a rumble, and debris clattering down. `radius`: metres
/// (natural radius times size); `debris`: how many pieces are thrown.
pub fn explosion(radius: f64, debris: f64, seed: u64) -> Json {
    let doublings = log2((radius / 2.0).max(1e-3));
    // A grenade -21.4, the default -21, a 30 m blast -20 (louder, and longer: its boom is lower; louder would clip).
    let loudness = round((-21.0 + 0.5 * doublings).clamp(-24.0, -20.0), 10.0);
    let duration = round((2.2 + 0.45 * doublings).clamp(1.0, 4.5), 100.0);
    let f0 = round((60.0 * dmath::exp2_f64(-0.3 * doublings)).clamp(36.0, 160.0), 1.0);
    let f1 = round(f0 * 0.45, 1.0);
    let boom = round((duration * 0.55).clamp(0.4, 2.5), 100.0);
    let rumble = round((duration * 0.85).clamp(0.6, 4.0), 100.0);
    let cutoff = round((900.0 * dmath::exp2_f64(-0.4 * doublings)).clamp(200.0, 2400.0), 1.0);
    let pieces = dmath::round_f64(debris * 0.5).clamp(0.0, 60.0) as u64;
    let clatter = if pieces == 0 {
        String::new()
    } else {
        format!(
            r#",
    {{"name": "debris", "at": {at}, "length": 0.01, "gain_db": {gain}, "source": {{"wave": "noise"}},
      "env": {{"attack": 0.0005, "decay": {{"rand": [0.02, 0.07]}}, "sustain": 0, "release": 0.005}},
      "filters": [{{"type": "bandpass", "cutoff": {{"rand": [400, 2200]}}, "q": 2.5}}],
      "repeat": {{"count": {pieces}, "interval": {interval}, "jitter": {jitter}, "gain_db_step": -0.2}}}}"#,
            at = round((0.35 * duration).min(duration - 0.3), 100.0),
            gain = round(-10.0 - 0.1 * pieces as f64, 10.0),
            interval = round(((0.55 * duration) / pieces as f64).max(0.005), 10000.0),
            jitter = round(((0.25 * duration) / pieces as f64).max(0.002), 10000.0),
        )
    };
    parse(format!(
        r#"{{"sound": 1, "name": "effectus_explosion", "notes": "Effectus explosion: a crack, a falling boom, a rumble and debris.",
  "bus": "sfx", "seed": {seed}, "duration": {duration}, "loudness": {loudness}, "vary": {{"pitch": [-1, 1], "gain_db": [-1, 0]}},
  "layers": [
    {{"name": "crack", "gain_db": -8, "source": {{"wave": "noise"}},
      "env": {{"attack": 0.0005, "decay": 0.1, "sustain": 0}}, "filters": [{{"type": "bandpass", "cutoff": 1600, "q": 1.0}}]}},
    {{"name": "boom", "gain_db": -3, "source": {{"wave": "sine", "freq": {{"points": [[0, {f0}], [{boom}, {f1}]], "curve": "exp"}}}},
      "env": {{"attack": 0.003, "decay": {boom}, "sustain": 0}}, "fx": [{{"type": "distort", "drive": 3}}]}},
    {{"name": "rumble", "gain_db": -4, "source": {{"wave": "noise", "color": "brown"}},
      "env": {{"attack": 0.02, "decay": {rumble}, "sustain": 0}},
      "filters": [{{"type": "lowpass", "cutoff": {{"points": [[0, {cutoff}], [{rumble}, {cutoff_end}]], "curve": "exp"}}}}]}}{clatter}
  ],
  "fx": [{{"type": "reverb", "room": 0.6, "damp": 0.5, "mix": 0.2}}]}}"#,
        cutoff_end = round(cutoff * 0.2, 1.0),
    ))
}

/// A spell's or a blow's impact: a short burst and a bright ping. `radius`: metres.
pub fn impact(radius: f64, seed: u64) -> Json {
    let doublings = log2((radius / 0.3).max(1e-3));
    let loudness = round((-24.0 + 1.0 * doublings).clamp(-30.0, -20.0), 10.0);
    let ping = round((1400.0 * dmath::exp2_f64(-0.4 * doublings)).clamp(300.0, 4000.0), 1.0);
    parse(format!(
        r#"{{"sound": 1, "name": "effectus_impact", "notes": "Effectus impact: a short burst of noise and a falling ping.",
  "bus": "sfx", "seed": {seed}, "duration": 0.5, "loudness": {loudness}, "vary": {{"pitch": [-1.5, 1.5], "gain_db": [-1.5, 0]}},
  "layers": [
    {{"name": "burst", "gain_db": -4, "source": {{"wave": "noise"}},
      "env": {{"attack": 0.0005, "decay": 0.08, "sustain": 0, "release": 0.02}}, "filters": [{{"type": "bandpass", "cutoff": 2400, "q": 0.8}}]}},
    {{"name": "ping", "gain_db": -8, "source": {{"wave": "sine", "freq": {{"points": [[0, {ping}], [0.3, {ping_end}]], "curve": "exp"}}}},
      "env": {{"attack": 0.001, "decay": 0.3, "sustain": 0}}}}
  ]}}"#,
        ping_end = round(ping * 0.75, 1.0),
    ))
}
