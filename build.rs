use std::{env, path::PathBuf};
fn main() {
    println!("cargo:rerun-if-changed=assets/xspin.png");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let icon = out.join("xspin.ico");
    let logo = image::open("assets/xspin.png")
        .unwrap()
        .crop_imm(157, 157, 940, 940)
        .grayscale()
        .to_rgba8();
    for size in [256, 40, 80] {
        let img = image::imageops::resize(&logo, size, size, image::imageops::FilterType::Lanczos3);
        if size == 256 {
            img.save(&icon).unwrap()
        } else {
            img.save(out.join(format!("logo{size}.png"))).unwrap()
        }
    }
    winresource::WindowsResource::new()
        .set_icon(icon.to_str().unwrap())
        .set("FileDescription", "vedro build")
        .set("ProductName", "vedro build")
        .set("CompanyName", "xxxspin")
        .append_rc_content("101 RCDATA \"assets\\OFL.txt\"")
        .compile()
        .unwrap();
}
