//! Writes the sound effects that come with Pounce as files, to be listened to: cargo run -p pn-audio --example sfx -- FOLDER
use pn_audio::sfx;

fn main() -> pn_base::Result<()> {
    let to = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or("sfx".into()));
    std::fs::create_dir_all(&to)?;
    for s in sfx::SOUNDS {
        let x = sfx::make(s.id).unwrap_or_default();
        let f = to.join(format!("{}.wav", s.id));
        let mut w = pn_audio::offline::WavWriter::create(&f, sfx::RATE, 2, 24, pn_base::Taken::Number)?;
        w.write(x.as_flattened())?;
        println!("{}", w.finish()?.1.display());
    }
    Ok(())
}
