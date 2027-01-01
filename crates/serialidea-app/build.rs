fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=resources/serialidea.rc");
        println!("cargo:rerun-if-changed=resources/icon.ico");
        println!("cargo:rerun-if-changed=resources/RUNE-LICENSE.txt");
        println!("cargo:rerun-if-changed=../../LICENSE");
        embed_resource::compile("resources/serialidea.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("failed to embed SerialIDEA Windows resources");
    }
}
