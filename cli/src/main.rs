//! `cargo robocode`: write, battle and verify robocode robots locally.

mod battle;
mod build_project;
mod serve;
mod template;
mod verify;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "cargo robocode",
    version,
    about = "Write, battle and verify robocode robots locally"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

// Parsed once at start-up, so the size of `Battle` doesn't matter.
#[allow(clippy::large_enum_variant)]
#[derive(Subcommand)]
enum Command {
    /// List the built-in robots you can battle against.
    List,
    /// Create <name>.rs from the robot template.
    New {
        /// File name without `.rs`, e.g. `hunter`.
        name: String,
    },
    /// Compile a robot file, battle it, and show the battle in your browser.
    Battle {
        /// Your robot file, e.g. `hunter.rs` (or a built-in robot name).
        robot: String,
        /// An opponent: a built-in robot name or a .rs file. Repeat for more (2-4 robots in total).
        #[arg(long = "vs", value_name = "OPPONENT")]
        vs: Vec<String>,
        /// Battlefield size.
        #[arg(long, default_value = "800x600")]
        arena: String,
        /// Battlefield ratio at a height of 600: 4:3, 2:1, 16:9 or 1:1.
        #[arg(long, value_name = "RATIO", conflicts_with = "arena")]
        ratio: Option<String>,
        /// Turn limit (per round).
        #[arg(long, default_value_t = 5000)]
        turns: u64,
        /// Play several rounds and print each round's winner and the totals
        /// (the recording shows round 1).
        #[arg(long, default_value_t = 1)]
        rounds: u32,
        /// Also save the recording to this file.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Also save the battle as a 3D scene (glTF .glb) for Unity, Godot, Blender or three.js.
        #[arg(long, value_name = "FILE", conflicts_with = "live")]
        glb: Option<PathBuf>,
        /// Don't open a browser (print the address instead; with --output, just save and exit).
        #[arg(long)]
        no_open: bool,
        /// Show cargo's build output.
        #[arg(long)]
        verbose: bool,
        /// Run the battle live: it advances while you watch, at --tps turns per second.
        #[arg(long)]
        live: bool,
        /// Fight on the fixed urban map: buildings stop tanks and absorb bullets.
        #[arg(long)]
        urban: bool,
        /// Buildings block the radar: a robot is scanned only if the line between the two centres misses every building. Needs --urban.
        #[arg(long, requires = "urban")]
        radar_realism: bool,
        /// Bullet speed: "realistic" (fast, 300 px/turn) or "arcade" (classic Robocode: 20 - 3 x power).
        #[arg(long, default_value = "realistic")]
        bullets: String,
        /// Tank top speed: "realistic" (70 km/h), "classic" (Robocode's 8 px/turn, 216 km/h) or a top speed in km/h (1-216).
        #[arg(long, value_name = "SPEED", default_value = "realistic")]
        tank_speed: String,
        /// Live speed: turns per second (1-1000) or "max".
        #[arg(long, default_value = "30")]
        tps: String,
        /// The robocode source to compile against.
        #[arg(long)]
        robocode_path: Option<PathBuf>,
    },
    /// Convert a saved recording into a 3D scene (glTF .glb) for Unity, Godot, Blender or three.js.
    Export {
        /// A recording saved with `battle --output`.
        recording: PathBuf,
        /// The .glb file to write.
        #[arg(long, value_name = "FILE")]
        glb: PathBuf,
    },
    /// Run Verus on a robot file (needs cargo verus on PATH).
    Verify {
        /// Your robot file.
        robot: String,
        /// The robocode source to verify against.
        #[arg(long)]
        robocode_path: Option<PathBuf>,
    },
}

/// A failure the user can act on: message plus exit code.
pub struct Failure {
    pub code: u8,
    pub message: String,
}

impl Failure {
    pub fn usage(message: impl Into<String>) -> Self {
        Failure { code: 2, message: message.into() }
    }
}

fn new_robot(name: &str) -> Result<(), Failure> {
    let stem = name.strip_suffix(".rs").unwrap_or(name);
    let path = PathBuf::from(format!("{stem}.rs"));
    if path.exists() {
        return Err(Failure::usage(format!(
            "{} already exists",
            path.display()
        )));
    }
    let file_stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    std::fs::write(
        &path,
        template::robot_file(&template::type_name(&file_stem)),
    )
    .map_err(|e| {
        Failure::usage(format!("could not write {}: {e}", path.display()))
    })?;
    println!(
        "Created {}. Battle it with: cargo robocode battle {}",
        path.display(),
        path.display()
    );
    Ok(())
}

/// Writes `json` (a recording read from `source`) as a `.glb` file.
fn write_glb(json: &str, source: &str, out: &Path) -> Result<(), Failure> {
    let bytes = cargo_robocode::glb::export(json).map_err(|e| {
        let why = e.strip_prefix("not a robocode recording: ").unwrap_or(&e);
        Failure::usage(format!("{source} is not a robocode recording: {why}"))
    })?;
    std::fs::write(out, bytes).map_err(|e| {
        Failure::usage(format!("could not write {}: {e}", out.display()))
    })?;
    eprintln!("Saved the 3D scene to {}", out.display());
    Ok(())
}

fn export(recording: &Path, out: &Path) -> Result<(), Failure> {
    let json = std::fs::read_to_string(recording).map_err(|e| {
        Failure::usage(format!("could not read {}: {e}", recording.display()))
    })?;
    write_glb(&json, &recording.display().to_string(), out)
}

fn main() -> ExitCode {
    // `cargo robocode …` runs us as `cargo-robocode robocode …`.
    let mut args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("robocode") {
        args.remove(1);
    }
    let cli = Cli::parse_from(args);
    let result = match cli.command {
        Command::List => {
            for name in robocode::roster::BUILT_IN {
                println!("{name}");
            }
            Ok(())
        }
        Command::New { name } => new_robot(&name),
        Command::Battle {
            robot,
            vs,
            arena,
            ratio,
            turns,
            rounds,
            output,
            glb,
            no_open,
            verbose,
            live,
            urban,
            radar_realism,
            bullets,
            tank_speed,
            tps,
            robocode_path,
        } => {
            let tps = match tps.as_str() {
                "max" => Ok(None),
                t => t
                    .parse::<u32>()
                    .ok()
                    .filter(|t| (1..=1000).contains(t))
                    .map(Some)
                    .ok_or_else(|| {
                        Failure::usage(format!(
                            "--tps must be 1..=1000 or max, got {t}"
                        ))
                    }),
            };
            match tps {
                Err(f) => Err(f),
                Ok(tps) => {
                    let save_only = no_open
                        && (output.is_some() || glb.is_some())
                        && !live;
                    let args = battle::BattleArgs {
                        robot,
                        vs,
                        arena,
                        ratio,
                        turns,
                        rounds,
                        live,
                        urban,
                        radar_realism,
                        bullets,
                        tank_speed,
                        output,
                        verbose,
                        robocode_path,
                    };
                    if live {
                        battle::compile(&args).and_then(|c| {
                            serve::serve_live(
                                &c,
                                tps,
                                args.output.clone(),
                                no_open,
                            )
                        })
                    } else {
                        battle::run(&args).and_then(|json| {
                            if let Some(path) = &glb {
                                write_glb(
                                    &json,
                                    &path.display().to_string(),
                                    path,
                                )?;
                            }
                            if save_only {
                                Ok(())
                            } else {
                                serve::serve(json, no_open)
                            }
                        })
                    }
                }
            }
        }
        Command::Export { recording, glb } => export(&recording, &glb),
        Command::Verify { robot, robocode_path } => {
            verify::run(&robot, robocode_path.as_deref())
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(f) => {
            eprintln!("error: {}", f.message);
            ExitCode::from(f.code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size_of(argv: &[&str]) -> Result<(f64, f64), String> {
        let cli = Cli::try_parse_from(argv).map_err(|e| e.to_string())?;
        match cli.command {
            Command::Battle { arena, ratio, .. } => {
                battle::battlefield_size(&arena, ratio.as_deref())
                    .map_err(|f| f.message)
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn ratio_sets_the_arena() {
        let size = size_of(&[
            "robocode", "battle", "--ratio", "16:9", "a.rs", "--vs", "b.rs",
        ]);
        assert_eq!(size, Ok((1067.0, 600.0)));
    }

    #[test]
    fn ratio_conflicts_with_arena() {
        let r = size_of(&[
            "robocode", "battle", "--ratio", "2:1", "--arena", "800x600",
            "a.rs",
        ]);
        assert!(r.is_err());
    }

    #[test]
    fn radar_realism_needs_urban() {
        let parse = |argv: &[&str]| Cli::try_parse_from(argv).map(|_| ());
        let err = parse(&["robocode", "battle", "a.rs", "--radar-realism"])
            .unwrap_err();
        assert_eq!(
            err.kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );
        assert!(
            parse(&[
                "robocode",
                "battle",
                "a.rs",
                "--urban",
                "--radar-realism"
            ])
            .is_ok()
        );
    }

    #[test]
    fn a_bad_ratio_is_a_usage_error() {
        assert!(
            size_of(&["robocode", "battle", "--ratio", "3:2", "a.rs"])
                .is_err()
        );
    }
}
