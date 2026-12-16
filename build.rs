fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/TVTime.ico");
        println!("cargo:rerun-if-changed=tv-time.rc");
        embed_resource::compile("tv-time.rc", embed_resource::NONE);
    }
}
