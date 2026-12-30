use km0::{Result, ask, invoke};
use std::{env, fs, io};
fn main() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [cmd, name] if cmd == "harness-version" => println!("{}", km0::harness_version(name)?),
        [cmd] if cmd == "doctor" => println!("{}", serde_json::to_string_pretty(&km0::doctor())?),
        [cmd] if cmd == "status" => print!("{}", km0::status(&env::current_dir()?)?),
        [cmd, path] if cmd == "ask" => {
            let project = env::current_dir()?;
            let cancel = Default::default();
            let config = serde_json::from_slice(&fs::read(path)?)?;
            let question = io::read_to_string(io::stdin())?;
            if question.trim().is_empty() {
                return Err("Empty question".into());
            }
            println!(
                "{}",
                ask(
                    &config,
                    &question,
                    None,
                    |p, q| invoke(p, q, &project, &cancel),
                    |stage| eprintln!("{stage:?}")
                )?
            )
        }
        _ => {
            return Err(
                "Usage: km0 doctor | km0 harness-version <codex|claude> | km0 status | km0 ask <profiles.json> < question.txt".into(),
            );
        }
    }
    Ok(())
}
