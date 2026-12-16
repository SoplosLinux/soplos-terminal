//! Environment fixes for WebKitGTK that must run before GTK starts. Same
//! logic as the other Soplos 3.0 apps.

use std::fs;
use std::process::Command;

/// WebKitGTK's DMA-BUF renderer can fail on virtual GPUs (VMware, VirtualBox,
/// QEMU/KVM), so there it is kept in shared-memory mode.
pub fn configure_webkit_renderer() {
    if !is_running_in_vm() {
        return;
    }
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()
        && std::env::var_os("WEBKIT_DMABUF_RENDERER_FORCE_SHM").is_none()
    {
        std::env::set_var("WEBKIT_DMABUF_RENDERER_FORCE_SHM", "1");
    }
}

/// With `GTK_IM_MODULE=ibus` and no reachable daemon GTK drops every key
/// press; fall back to the built-in input method in that case.
pub fn fix_unreachable_input_method() {
    if std::env::var("GTK_IM_MODULE").map(|v| v != "ibus").unwrap_or(true) {
        return;
    }
    if ibus_reachable() {
        return;
    }
    std::env::set_var("GTK_IM_MODULE", "gtk-im-context-simple");
}

pub fn is_running_in_vm() -> bool {
    const NEEDLES: [&str; 6] = ["vmware", "virtualbox", "qemu", "kvm", "xen", "innotek"];
    for path in [
        "/sys/class/dmi/id/sys_vendor",
        "/sys/class/dmi/id/product_name",
        "/sys/class/dmi/id/bios_vendor",
    ] {
        if let Ok(content) = fs::read_to_string(path) {
            let content = content.to_lowercase();
            if NEEDLES.iter().any(|n| content.contains(n)) {
                return true;
            }
        }
    }
    Command::new("systemd-detect-virt")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn ibus_reachable() -> bool {
    let socket_of = |address: &str| -> Option<String> {
        let rest = address.strip_prefix("unix:")?;
        let path = rest.split(',').find_map(|part| part.strip_prefix("path="))?;
        Some(path.to_string())
    };
    if let Ok(address) = std::env::var("IBUS_ADDRESS") {
        return socket_of(&address)
            .map(|p| std::path::Path::new(&p).exists())
            .unwrap_or(false);
    }
    let Some(home) = std::env::var_os("HOME") else { return false };
    let dir = std::path::Path::new(&home).join(".config/ibus/bus");
    let Ok(entries) = fs::read_dir(dir) else { return false };
    entries.flatten().any(|entry| {
        fs::read_to_string(entry.path())
            .ok()
            .and_then(|c| {
                c.lines()
                    .find_map(|l| l.strip_prefix("IBUS_ADDRESS=").map(str::to_string))
            })
            .and_then(|a| socket_of(&a))
            .map(|p| std::path::Path::new(&p).exists())
            .unwrap_or(false)
    })
}
