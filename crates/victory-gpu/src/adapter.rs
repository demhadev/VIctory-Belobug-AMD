//! PCI families used for host adapter defaults and the placement census.

pub(crate) const AMD_VENDOR: u32 = 0x1002;

pub(crate) enum DesktopRdna2 {
    Navi21,
    Navi22,
    Navi23,
    Navi24,
}

/// AMD's desktop RDNA 2 PCI ID blocks, including RX 6800 XT (0x73BF).
pub(crate) fn desktop_rdna2(vendor: u32, device: u32) -> Option<DesktopRdna2> {
    if vendor != AMD_VENDOR {
        return None;
    }
    match device {
        0x73A0..=0x73BF => Some(DesktopRdna2::Navi21),
        0x73C0..=0x73DF => Some(DesktopRdna2::Navi22),
        0x73E0..=0x73FF => Some(DesktopRdna2::Navi23),
        0x7420..=0x743F => Some(DesktopRdna2::Navi24),
        _ => None,
    }
}
