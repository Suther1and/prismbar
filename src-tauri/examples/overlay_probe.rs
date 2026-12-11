//! CLI visual probe rendering PrismBar native Direct2D overlay scenes to PNG files
//! across DPI scales (1.0 / 1.5 / 2.0), Windows Accessibility TextScaleFactor (100 / 150 / 225%),
//! and built-in Obsidian Layered Glass theme presets.
//!
//! Usage:
//!   cargo run --manifest-path src-tauri/Cargo.toml --example overlay_probe -- [options]
//!
//! Options:
//!   --out <dir>         Output directory (default: target/overlay_probe)
//!   --scale <f32>       DPI scale factor, e.g. 1.0, 1.5, 2.0 (default: 1.0)
//!   --text-scale <u32>  TextScaleFactor percent, e.g. 100, 150, 225 (default: 100)
//!   --preset <id>       architectural-obsidian | night-oled | frosted-basalt
//!   --matrix            Render full verification matrix (scales × text-scales × presets)

#[cfg(target_os = "windows")]
mod win_probe {
use std::env;
use std::path::PathBuf;

use testbar_lib::native_gfx::scene_probe::{
    render_probe_png_with_config, ProbeConfig, ProbeScene,
};
use testbar_lib::native_gfx::theme_bridge::NativePalette;
use testbar_lib::theme_profile::{
    builtin_preset_groups, compute_resolved_tokens, BUILTIN_PRESET_IDS, DEFAULT_PRESET_ID,
};

fn palette_for_preset(preset_id: &str) -> Result<NativePalette, String> {
    let (pal, glass, acc, geom, mot) = builtin_preset_groups(preset_id)
        .ok_or_else(|| format!("unknown preset '{preset_id}' (expected one of: {BUILTIN_PRESET_IDS:?})"))?;
    let tokens = compute_resolved_tokens(&pal, &glass, &acc, &geom, &mot, None);
    Ok(NativePalette::from_tokens_with_os_animations(&tokens, 1, true))
}

pub fn main() {
    let mut out_dir = PathBuf::from("target").join("overlay_probe");
    let mut scale: f32 = 1.0;
    let mut text_scale_pct: u32 = 100;
    let mut preset_id = DEFAULT_PRESET_ID.to_string();
    let mut matrix = false;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => {
                if let Some(val) = args.next() {
                    out_dir = PathBuf::from(val);
                }
            }
            "--scale" => {
                if let Some(val) = args.next() {
                    scale = val.parse().unwrap_or(1.0);
                }
            }
            "--text-scale" => {
                if let Some(val) = args.next() {
                    text_scale_pct = val.parse().unwrap_or(100);
                }
            }
            "--preset" => {
                if let Some(val) = args.next() {
                    preset_id = val;
                }
            }
            "--matrix" => {
                matrix = true;
            }
            "--help" | "-h" => {
                println!(
                    "overlay_probe — PrismBar native D2D overlay scene probe\n\
                     Options:\n\
                       --out <dir>         Output directory (default: target/overlay_probe)\n\
                       --scale <f32>       DPI scale: 1.0 | 1.5 | 2.0 (default: 1.0)\n\
                       --text-scale <pct>  TextScaleFactor %: 100 | 150 | 225 (default: 100)\n\
                       --preset <id>       architectural-obsidian | night-oled | frosted-basalt\n\
                       --matrix            Render full verification matrix"
                );
                return;
            }
            other => {
                eprintln!("Unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }

    if matrix {
        let combinations: &[(f32, u32, &str)] = &[
            (1.0, 100, DEFAULT_PRESET_ID),
            (1.5, 150, DEFAULT_PRESET_ID),
            (2.0, 225, DEFAULT_PRESET_ID),
            (1.0, 225, "night-oled"),
            (1.5, 100, "frosted-basalt"),
        ];
        for &(s, ts_pct, pid) in combinations {
            let palette = match palette_for_preset(pid) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            };
            let ts = (ts_pct as f32 / 100.0).clamp(1.0, 2.25);
            for scene in ProbeScene::ALL {
                let file_name = format!(
                    "{}_s{}_ts{}_{}.png",
                    scene.slug(),
                    (s * 100.0).round() as u32,
                    ts_pct,
                    pid
                );
                let out_path = out_dir.join(file_name);
                let cfg = ProbeConfig::for_scene(scene, s, ts, palette.clone());
                if let Err(e) = render_probe_png_with_config(scene, &cfg, &out_path) {
                    eprintln!("Failed to render {}: {e}", out_path.display());
                    std::process::exit(1);
                }
                println!("wrote {}", out_path.display());
            }
        }
    } else {
        let palette = match palette_for_preset(&preset_id) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        };
        let ts = (text_scale_pct as f32 / 100.0).clamp(1.0, 2.25);
        for scene in ProbeScene::ALL {
            let file_name = format!(
                "{}_s{}_ts{}_{}.png",
                scene.slug(),
                (scale * 100.0).round() as u32,
                text_scale_pct,
                preset_id
            );
            let out_path = out_dir.join(file_name);
            let cfg = ProbeConfig::for_scene(scene, scale, ts, palette.clone());
            if let Err(e) = render_probe_png_with_config(scene, &cfg, &out_path) {
                eprintln!("Failed to render {}: {e}", out_path.display());
                std::process::exit(1);
            }
            println!("wrote {}", out_path.display());
        }
    }

    testbar_lib::native_gfx::shutdown();
}
}

#[cfg(target_os = "windows")]
fn main() {
    win_probe::main();
}

#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("overlay_probe is only supported on Windows (Direct2D/DComp).");
}
