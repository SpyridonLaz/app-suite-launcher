//! Embeds the launcher icon (`assets/icon/launcher.ico`) in the exe, so Explorer, the taskbar,
//! shortcuts and the installer's uninstall entry show it. Regenerate the icon with
//! `python assets/icon/make_icon.py`.

fn main() {
    println!("cargo:rerun-if-changed=launcher.rc");
    println!("cargo:rerun-if-changed=../../assets/icon/launcher.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("launcher.rc", embed_resource::NONE).manifest_required().unwrap();
    }
}
