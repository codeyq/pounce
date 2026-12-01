//! The same picture is the same file, whenever it is written; it still says which space it is in.
use pn_media::{Image, ImageFormat, load_image, save_image};
#[test]
fn files_have_no_date() {
    let dir = std::env::temp_dir().join(format!("pn-undated-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let img = Image { w: 4, h: 4, px: vec![[0.25, 0.5, 0.75, 1.0]; 16], color_space: "rec709".into() };
    let kinds = [(ImageFormat::Png8, "png"), (ImageFormat::Png16, "png"), (ImageFormat::Jpeg, "jpg"), (ImageFormat::Tiff16, "tif")];
    let write = |k: usize| -> Vec<Vec<u8>> {
        kinds
            .iter()
            .enumerate()
            .map(|(i, (f, ext))| {
                let p = dir.join(format!("{k}_{i}.{ext}"));
                save_image(&p, &img, *f, 0.9).unwrap();
                let back = load_image(&p).unwrap();
                assert_eq!((back.w, back.color_space.as_str()), (4, "rec709"), "{f:?}");
                assert!((back.px[0][1] - 0.5).abs() < 0.02, "{f:?}: {:?}", back.px[0]);
                std::fs::read(&p).unwrap()
            })
            .collect()
    };
    let a = write(0);
    // profiles carry seconds
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let b = write(1);
    for ((f, _), (x, y)) in kinds.iter().zip(a.iter().zip(&b)) {
        assert!(x == y, "{f:?} differs between two moments")
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
