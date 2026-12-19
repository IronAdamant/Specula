//! Tabula, the looking board of the form mend: our body or a reference model in clay at one
//! scale, and exact level cuts of both.
//!
//! ```text
//! cargo run -p specula-tabula -- form-board --ours male|female|anime [--pct P] [--build B] [--subdiv 1] --out DIR
//! cargo run -p specula-tabula -- form-board --ref PATH.glb [--mesh NAME|#K,...] [--up AXIS] [--turn DEG] [--accept-lean] --out DIR
//! cargo run -p specula-tabula -- form-board --ours male --ref PATH.glb --out DIR
//! cargo run -p specula-tabula -- articulus --refs DIR --out DIR
//! ```
//!
//! It compiles the model crates it looks at, so it is a package of its own, apart from
//! `specula-examen`: the gate's own program never depends on the crates it judges.
#![forbid(unsafe_code)]

mod cli;
mod fictio;
mod forma_board;
mod trace;

const HELP: &str = "\
tabula: the looking board of the form mend

  tabula form-board --ours male|female|anime [--pct P] [--build B] [--subdiv 1] --out DIR
  tabula form-board --ref PATH.glb [--mesh NAME|#K,...] [--up AXIS] [--turn DEG] [--accept-lean] --out DIR
  tabula form-board --ours male --ref PATH.glb --out DIR
      The same clay pictures (front, three quarters, side, back; head, trunk, hand, knee, foot)
      and exact level-cut numbers for a body of ours and for a reference model read from a GLB,
      and with both, a board side by side and the difference.

  tabula articulus --refs DIR --out DIR [--ours male,female|none] [--subdiv 0..2]
      The ball (FORM_MEND_JOINTS J.2): the shoulder's and the hip's surface as a distance from a
      centre common to all bodies of a sex, along every direction of a 2.5 degree grid, for the
      posed reference bodies (arms 35 degrees out) and for our mean bodies; tables and a page.

  tabula caput --ref FILE.glb --landmarks FILE.csv --skin-below N --face-below N --out DIR --emit DIR [--inspect FILE]
      The reference face prepared for tracing (FORM_MEND_CAPUT C.2): aids, anatomical points,
      pose, measures and emitted tables.

  tabula crinis --head FILE.obj --points FILE.csv [--roots FILE.csv] [--frame ref|ours] [--credit TEXT] --out DIR
      Strands on a scalp (FORM_MEND_PILUS_VESTIGIUM P.11): the 9 strand measures (S1-S9) on a
      head cage and strand polylines, per-strand, per-cell and per-group tables.

  tabula trace --ref SPEC [--ours SPEC] [--axis x|y|z | --chain ...] [--stations 32] [--order 8] [--out DIR]
      Universal 3D cross-section & harmonic profile tracer: slices any GLB/OBJ/STL/USDA, exemplar,
      recipe, or human body along a 3D spine into Fourier HarmonicProfiles, scores millimeter fit
      & specula-sight silhouette IoU, and emits specula.trace.v1 JSON or Rust tables.
";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let command = if args.is_empty() { String::new() } else { args.remove(0) };
    let args = cli::Args::new(args);
    let code = match command.as_str() {
        "form-board" => forma_board::main(args),
        "articulus" => forma_board::articulus::main(args),
        "caput" => forma_board::caput::main(args),
        "crinis" => forma_board::crinis::main(args),
        "trace" => trace::main(args),
        "" | "help" | "--help" | "-h" => {
            print!("{HELP}");
            0
        }
        other => {
            eprintln!("tabula: unknown command {other:?}\n\n{HELP}");
            2
        }
    };
    std::process::exit(code);
}
