fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=resources/serialidea.rc");
        println!("cargo:rerun-if-changed=resources/icon.ico");
        println!("cargo:rerun-if-changed=resources/RUNE-LICENSE.txt");
        println!("cargo:rerun-if-changed=../../LICENSE");
        let version = [
            format!(
                "SERIALIDEA_VERSION_NUMBERS={},{},{},0",
                env!("CARGO_PKG_VERSION_MAJOR"),
                env!("CARGO_PKG_VERSION_MINOR"),
                env!("CARGO_PKG_VERSION_PATCH")
            ),
            format!("SERIALIDEA_VERSION_TEXT=\"{}\"", env!("CARGO_PKG_VERSION")),
        ];
        embed_resource::compile("resources/serialidea.rc", version)
            .manifest_optional()
            .expect("failed to embed SerialIDEA Windows resources");
    }
}
