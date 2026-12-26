//! The CLI standard library and GPUI must agree on the enabled capabilities.
#[path = "capabilities.rs"]
mod caps;

pub fn configure() {
    println!("cargo:rerun-if-changed=../capabilities.rs");
    println!("cargo:rerun-if-changed=../runtime_config.rs");
    println!("cargo:rerun-if-env-changed=LOUVRE_TEMPLATE");
    println!("cargo:rerun-if-env-changed=LOUVRE_CAPS");
    println!("cargo:rustc-check-cfg=cfg(louvre_template)");
    let template = std::env::var_os("LOUVRE_TEMPLATE").is_some();
    if template {
        println!("cargo:rustc-cfg=louvre_template");
    }
    let allowed = [caps::LIBRARIES, caps::SERVICES, caps::RENDERERS].concat();
    println!(
        "cargo:rustc-check-cfg=cfg(louvre_cap, values(\"{}\"))",
        allowed.join("\",\"")
    );
    let selected = if template {
        std::env::var("LOUVRE_CAPS").unwrap_or_else(|_| allowed.join(","))
    } else {
        allowed.join(",")
    };
    let selected = if let Some(preset) = selected.strip_prefix('@') {
        // Named presets always handle the full UI. Compact core and
        // project-specific runners pass an explicit list instead.
        for cap in caps::RENDERERS {
            println!("cargo:rustc-cfg=louvre_cap=\"{cap}\"");
        }
        caps::preset(preset)
            .expect("unknown prebuilt preset")
            .join(",")
    } else {
        selected
    };
    for cap in selected.split(',').filter(|s| !s.is_empty()) {
        assert!(allowed.contains(&cap), "unknown runtime capability {cap}");
        println!("cargo:rustc-cfg=louvre_cap=\"{cap}\"");
    }
    println!("cargo:rustc-env=LOUVRE_COMPILED_CAPS={selected}");
}
