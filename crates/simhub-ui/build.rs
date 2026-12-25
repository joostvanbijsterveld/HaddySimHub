fn main() {
    // One umbrella file re-exporting both windows: a second compile call
    // would overwrite the generated module `include_modules!()` reads.
    slint_build::compile("ui/main.slint").expect("failed to compile the Slint windows");
}
