//! Локальный тест с фиксированными весами и синтетической записью. Не открывает микрофон или сеть.
use evalvium_local_asr::{install, recognize};
use std::io::Read;
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 3 {
        return Err("offline_smoke <папка *.gz> <ru|en|uk> <pcm-s16le-16k-mono>".into());
    }
    let weights = std::path::Path::new(&args[0]);
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    install(
        dir.path(),
        &Default::default(),
        || true,
        |part| {
            Ok(
                Box::new(std::fs::File::open(weights.join(part.name)).map_err(|e| e.to_string())?)
                    as Box<dyn Read>,
            )
        },
    )?;
    let pcm = std::fs::read(&args[2]).map_err(|e| e.to_string())?;
    println!(
        "{}",
        recognize(dir.path(), &pcm, args[1].to_str().unwrap_or(""), || true)?
    );
    Ok(())
}
