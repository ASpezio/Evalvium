//! Локальная диктовка: в движке нет сетевого клиента, микрофона и доступа к чату.
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use tinyasr::{Files, Models, Transcription};

pub const BUILD: &str = "c2e03f26442ab2e4b9e14c3919a85eede2f86d84";
pub const MODEL_CARD: &str = "0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239";
pub const CACHE: &str = "tinyasr-en-ru-uk-5215d4e6-vad-4f4fd094.pack";
pub const MAX_PCM: usize = 120 * 16_000 * 2;
pub const NOTICE: &str = concat!(
    include_str!("../../../third_party/TinyASR-NOTICE.txt"),
    "\n",
    include_str!("../../../third_party/tinyasr/LICENSE"),
    "\n",
    include_str!("../../../third_party/licenses/Silero-VAD-MIT.txt")
);
pub struct Part {
    pub name: &'static str,
    bytes: u64,
    raw: usize,
    digest: &'static str,
}
pub const PARTS: [Part; 2] = [
    Part {
        name: "en-ru-uk.tzf.gz",
        bytes: 33_400_935,
        raw: 38_257_705,
        digest: "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
    },
    Part {
        name: "silero_vad.onnx.gz",
        bytes: 1_936_861,
        raw: 2_204_103,
        digest: "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
    },
];
pub const TOTAL: u64 = PARTS[0].bytes + PARTS[1].bytes;
pub fn is_installed(dir: &Path) -> bool {
    dir.join(CACHE)
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() == TOTAL)
}
pub fn url(part: &Part) -> String {
    format!(
        "https://raw.githubusercontent.com/dkaraush/tinyasr/{BUILD}/models/{}",
        part.name
    )
}
fn verify(expected: &Part, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 != expected.bytes
        || format!("{:x}", Sha256::digest(bytes)) != expected.digest
    {
        return Err("ASR_INTEGRITY".into());
    }
    Ok(())
}
/// Источник открывает только два зафиксированных файла; отмена и любая ошибка оставляют старый пакет целым.
pub fn install(
    dir: &Path,
    progress: &AtomicU64,
    mut active: impl FnMut() -> bool,
    mut fetch: impl FnMut(&Part) -> Result<Box<dyn Read>, String>,
) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|_| "ASR_STORAGE")?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| "ASR_STORAGE")?;
    progress.store(0, Ordering::Release);
    let mut buf = [0u8; 64 * 1024];
    for part in &PARTS {
        if !active() {
            return Err("ASR_CANCELLED".into());
        }
        let mut reader = fetch(part)?;
        let mut hash = Sha256::new();
        let mut count = 0u64;
        loop {
            if !active() {
                return Err("ASR_CANCELLED".into());
            }
            let n = reader.read(&mut buf).map_err(|_| "ASR_NETWORK")?;
            if n == 0 {
                break;
            }
            count += n as u64;
            if count > part.bytes {
                return Err("ASR_INTEGRITY".into());
            }
            hash.update(&buf[..n]);
            tmp.write_all(&buf[..n]).map_err(|_| "ASR_STORAGE")?;
            progress.fetch_add(n as u64, Ordering::Release);
        }
        if count != part.bytes || format!("{:x}", hash.finalize()) != part.digest {
            return Err("ASR_INTEGRITY".into());
        }
    }
    tmp.as_file().sync_all().map_err(|_| "ASR_STORAGE")?;
    if !active() {
        return Err("ASR_CANCELLED".into());
    }
    tmp.persist(dir.join(CACHE)).map_err(|_| "ASR_STORAGE")?;
    Ok(())
}
/// Проверяем содержимое перед декомпрессией и разбором. Путь/URL не приходят из WebView.
fn load(dir: &Path) -> Result<Models, String> {
    if !is_installed(dir) {
        return Err("ASR_MISSING".into());
    }
    let file = std::fs::File::open(dir.join(CACHE)).map_err(|_| "ASR_MISSING")?;
    let mut reader = file.take(TOTAL + 1);
    let mut raw = Vec::with_capacity(2);
    for part in &PARTS {
        let mut compressed = vec![0; part.bytes as usize];
        reader
            .read_exact(&mut compressed)
            .map_err(|_| "ASR_INTEGRITY")?;
        verify(part, &compressed)?;
        let mut output = Vec::with_capacity(part.raw);
        GzDecoder::new(Cursor::new(compressed))
            .take(part.raw as u64 + 1)
            .read_to_end(&mut output)
            .map_err(|_| "ASR_INTEGRITY")?;
        if output.len() != part.raw {
            return Err("ASR_INTEGRITY".into());
        }
        raw.push(output);
    }
    if reader.read(&mut [0]).map_err(|_| "ASR_INTEGRITY")? != 0 {
        return Err("ASR_INTEGRITY".into());
    }
    let mut model = Models::load(Files {
        asr: &raw[0],
        vad: &raw[1],
    })
    .map_err(|_| "ASR_INTEGRITY")?;
    model.set_threads(std::thread::available_parallelism().map_or(1, |n| n.get().min(4)));
    Ok(model)
}
pub fn recognize(
    dir: &Path,
    pcm: &[u8],
    lang: &str,
    mut active: impl FnMut() -> bool,
) -> Result<String, String> {
    if pcm.is_empty()
        || pcm.len() > MAX_PCM
        || !pcm.len().is_multiple_of(2)
        || !matches!(lang, "ru" | "en" | "uk")
    {
        return Err("ASR_INPUT".into());
    }
    if !active() {
        return Err("ASR_CANCELLED".into());
    }
    let model = load(dir)?;
    let mut tx =
        Transcription::new(&model, lang, tinyasr::DEFAULT_BEAM).map_err(|_| "ASR_INPUT")?;
    let mut words = String::new();
    for block in pcm.chunks(32_000) {
        if !active() {
            return Err("ASR_CANCELLED".into());
        }
        let samples: Vec<_> = block
            .chunks_exact(2)
            .map(|p| f32::from(i16::from_le_bytes([p[0], p[1]])) / 32768.)
            .collect();
        tx.push(&samples);
    }
    tx.finish();
    for piece in tx {
        if !active() {
            return Err("ASR_CANCELLED".into());
        }
        for word in piece {
            if !words.is_empty() && !word.join {
                words.push(' ');
            }
            words.push_str(&word.text);
        }
    }
    if !active() {
        return Err("ASR_CANCELLED".into());
    }
    Ok(words)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_length_does_not_replace_checksum() {
        let p = Part {
            name: "fixture",
            bytes: 3,
            raw: 1,
            digest: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        };
        assert!(verify(&p, b"abc").is_ok());
        assert_eq!(verify(&p, b"abd"), Err("ASR_INTEGRITY".into()));
        assert_eq!(verify(&p, b"ab"), Err("ASR_INTEGRITY".into()));
    }
    #[test]
    fn rejects_non_pcm_and_missing_model() {
        let d = tempfile::tempdir().unwrap();
        for (b, l) in [(&[][..], "ru"), (&[1][..], "ru"), (&[1, 2][..], "xx")] {
            assert_eq!(recognize(d.path(), b, l, || true), Err("ASR_INPUT".into()));
        }
        assert_eq!(
            recognize(d.path(), &[0, 0], "ru", || true),
            Err("ASR_MISSING".into())
        );
    }
    #[test]
    fn cancelled_or_truncated_pack_never_published() {
        let d = tempfile::tempdir().unwrap();
        let old = d.path().join(CACHE);
        std::fs::write(&old, b"old").unwrap();
        let n = AtomicU64::default();
        for allowed in [true, false] {
            assert!(install(
                d.path(),
                &n,
                || allowed,
                |_| Ok(Box::new(Cursor::new(b"bad".as_slice())))
            )
            .is_err());
            assert_eq!(std::fs::read(&old).unwrap(), b"old");
            assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
        }
    }
}
