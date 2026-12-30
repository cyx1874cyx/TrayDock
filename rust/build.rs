fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=../src/renderer/settings.html");
    println!("cargo:rerun-if-changed=../src/renderer/settings.css");
    println!("cargo:rerun-if-changed=../src/renderer/common.css");
    println!("cargo:rerun-if-changed=../src/renderer/settings.js");
    println!("cargo:rerun-if-changed=../src/renderer/icons.js");
    let _ = embed_resource::compile("app.rc", embed_resource::NONE);
}
