//! Writes the close-up ground materials as pictures: cargo run --example ground_textures DIR
fn main() {
    let folder = std::env::args().nth(1).expect("where to write");
    std::fs::create_dir_all(&folder).unwrap();
    verdance::terrain::save_previews(folder.as_ref());
}
