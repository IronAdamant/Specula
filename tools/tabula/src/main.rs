//! Tabula, the looking board of the form mend: our body or a reference model in clay at one
//! scale, and exact level cuts of both.
//!
//! ```text
//! cargo run -p specula-tabula -- form-board --ours male|female|anime [--pct P] [--build B] [--subdiv 1] --out DIR
//! cargo run -p specula-tabula -- form-board --ref PATH.glb [--mesh NAME|#K,...] [--up AXIS] [--turn DEG] [--accept-lean] --out DIR
//! cargo run -p specula-tabula -- form-board --ours male --ref PATH.glb --out DIR
//! ```
//!
//! It compiles the model crates it looks at, so it is a package of its own, apart from
//! `specula-examen`: the gate's own program never depends on the crates it judges.
#![forbid(unsafe_code)]

mod cli;
// Until the board reads it (step 5 of the lectio item), its readers are used by its tests only.
#[allow(dead_code)]
mod fictio;
mod forma_board;

const HELP: &str = "\
tabula: the looking board of the form mend

  tabula form-board --ours male|female|anime [--pct P] [--build B] [--subdiv 1] --out DIR
  tabula form-board --ref PATH.glb [--mesh NAME|#K,...] [--up AXIS] [--turn DEG] [--accept-lean] --out DIR
  tabula form-board --ours male --ref PATH.glb --out DIR
      The same clay pictures (front, three quarters, side, back; head, trunk, hand, knee, foot)
      and exact level-cut numbers for a body of ours and for a reference model read from a GLB,
      and with both, a board side by side and the difference.
";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let command = if args.is_empty() { String::new() } else { args.remove(0) };
    let args = cli::Args::new(args);
    let code = match command.as_str() {
        "form-board" => forma_board::main(args),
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
