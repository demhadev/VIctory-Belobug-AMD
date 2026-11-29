//! Byte patches of the title's code, given at run time:
//! `VICTORY_PATCH=<rva>:<was>:<now>[;...]` (hex; `was` and `now` the same
//! length, at most 16 bytes). Each is applied before the title runs, and only
//! if the bytes at the image base plus `rva` are `was`; otherwise it is left
//! out and logged. For a fault in a title's own code that the console's
//! timing hides, while its cause on the host is looked for.

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const MIXER_ORIGINAL: &[u8] = &[0x0f, 0x84, 0xae, 0x05, 0x00, 0x00];
const MIXER_FIXED: &[u8] = &[0x0f, 0x84, 0x32, 0x05, 0x00, 0x00];
const MIXER_SITE: crate::resolution::Site = crate::resolution::Site {
    at: 0x5267747,
    what: "audio mixer early return",
    bytes: MIXER_ORIGINAL,
};

fn mixer_site_is_code(sections: &[victory_pe::SectionInfo]) -> bool {
    const READ_EXECUTE: u32 = 0x6000_0000;
    let end = MIXER_SITE.at + MIXER_ORIGINAL.len();
    sections.iter().any(|section| {
        let start = section.rva as usize;
        section.characteristics & READ_EXECUTE == READ_EXECUTE
            && start <= MIXER_SITE.at
            && start
                .checked_add(section.virtual_size as usize)
                .is_some_and(|limit| end <= limit)
    })
}

/// Retarget the mixer early return to the exit that releases its lock.
pub(crate) fn apply_mixer_fix(base: usize, info: &victory_pe::ImageInfo) {
    if std::env::var_os("VICTORY_MIXER_FIX").is_some_and(|v| v == "0") {
        return;
    }
    if !mixer_site_is_code(&info.sections) {
        tracing::warn!(
            "audio mixer fix: site is not in a readable executable section; not applied"
        );
        return;
    }
    let size = info.size_of_image as usize;
    let fixed = crate::resolution::Site {
        bytes: MIXER_FIXED,
        ..MIXER_SITE
    };
    // SAFETY: the image is mapped and no title code has run yet.
    let already = unsafe { crate::resolution::matches(base, size, &fixed) };
    if already == crate::frame_rate::Patched::Done {
        tracing::info!("audio mixer fix: already applied");
        return;
    }
    // SAFETY: the image is mapped and no title code has run yet.
    match unsafe { crate::resolution::write(base, size, &MIXER_SITE, MIXER_FIXED) } {
        crate::frame_rate::Patched::Done => tracing::info!("audio mixer fix: applied"),
        crate::frame_rate::Patched::Differs => {
            tracing::warn!("audio mixer fix: bytes differ; not applied")
        }
        crate::frame_rate::Patched::Failed(why) => {
            tracing::warn!(why, "audio mixer fix: not applied")
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Patch {
    rva: usize,
    was: Vec<u8>,
    now: Vec<u8>,
}

fn bytes(s: &str) -> Option<Vec<u8>> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if s.is_empty() || !s.len().is_multiple_of(2) || s.len() > 32 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

fn parse(value: &str) -> Vec<Patch> {
    value
        .split(';')
        .filter_map(|p| {
            let mut parts = p.trim().split(':');
            let rva = parts.next()?.trim();
            let rva = usize::from_str_radix(rva.strip_prefix("0x").unwrap_or(rva), 16).ok()?;
            let (was, now) = (bytes(parts.next()?)?, bytes(parts.next()?)?);
            (parts.next().is_none() && was.len() == now.len()).then_some(Patch { rva, was, now })
        })
        .collect()
}

/// Applies `VICTORY_PATCH` to the title's image at `base` (mapped, not yet
/// running).
pub(crate) fn apply(base: usize) {
    let Ok(value) = std::env::var("VICTORY_PATCH") else {
        return;
    };
    let patches = parse(&value);
    if patches.is_empty() {
        tracing::warn!(
            value,
            "VICTORY_PATCH: nothing understood (rva:was:now, hex)"
        );
        return;
    }
    for p in patches {
        let at = base + p.rva;
        // SAFETY: the title's mapped image, read before it runs.
        let found = unsafe { std::slice::from_raw_parts(at as *const u8, p.was.len()) }.to_vec();
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        if found != p.was {
            tracing::warn!(
                rva = format_args!("{:#x}", p.rva),
                found = hex(&found),
                expected = hex(&p.was),
                "VICTORY_PATCH: bytes differ; not applied"
            );
            continue;
        }
        let mut old = 0;
        // SAFETY: those bytes of the title's code, made writable, written
        // and flushed before the title runs.
        let ok = unsafe {
            VirtualProtect(
                at as *const _,
                p.now.len(),
                PAGE_EXECUTE_READWRITE,
                &mut old,
            ) != 0
                && {
                    std::ptr::copy_nonoverlapping(p.now.as_ptr(), at as *mut u8, p.now.len());
                    VirtualProtect(at as *const _, p.now.len(), old, &mut old);
                    FlushInstructionCache(GetCurrentProcess(), at as *const _, p.now.len());
                    true
                }
        };
        tracing::info!(
            rva = format_args!("{:#x}", p.rva),
            was = hex(&p.was),
            now = hex(&p.now),
            ok,
            "VICTORY_PATCH"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixer_requires_readable_executable_section() {
        let mut section = victory_pe::SectionInfo {
            name: ".text".into(),
            rva: MIXER_SITE.at as u32,
            virtual_size: MIXER_ORIGINAL.len() as u32,
            file_offset: 0,
            file_size: 0,
            characteristics: 0x6000_0000,
        };
        assert!(mixer_site_is_code(std::slice::from_ref(&section)));
        section.virtual_size -= 1;
        assert!(!mixer_site_is_code(std::slice::from_ref(&section)));
        section.virtual_size += 1;
        section.characteristics = 0x2000_0000;
        assert!(!mixer_site_is_code(std::slice::from_ref(&section)));
        section.characteristics = 0x4000_0000;
        assert!(!mixer_site_is_code(&[section]));
        assert!(!mixer_site_is_code(&[]));
    }

    #[test]
    fn mixer_byte_check() {
        let mut image = MIXER_ORIGINAL.to_vec();
        let original = crate::resolution::Site {
            at: 0,
            ..MIXER_SITE
        };
        let fixed = crate::resolution::Site {
            bytes: MIXER_FIXED,
            ..original
        };
        let check = |bytes: &[u8], site: &crate::resolution::Site| {
            // SAFETY: the slice remains mapped for the duration of the check.
            unsafe { crate::resolution::matches(bytes.as_ptr() as usize, bytes.len(), site) }
        };
        assert_eq!(check(&image, &original), crate::frame_rate::Patched::Done);
        assert_eq!(check(&image, &fixed), crate::frame_rate::Patched::Differs);
        image.copy_from_slice(MIXER_FIXED);
        assert_eq!(check(&image, &fixed), crate::frame_rate::Patched::Done);
        image[0] = 0xcc;
        assert_eq!(
            check(&image, &original),
            crate::frame_rate::Patched::Differs
        );
        assert_eq!(check(&image, &fixed), crate::frame_rate::Patched::Differs);
        assert_eq!(
            check(&image[..5], &original),
            crate::frame_rate::Patched::Failed("outside the image")
        );
    }

    #[test]
    fn patches_parse() {
        let p = parse("5267747:0F84AE050000:0F8432050000; 0x10:90:CC ; bad");
        assert_eq!(p.len(), 2);
        assert_eq!(
            p[0],
            Patch {
                rva: 0x5267747,
                was: vec![0x0f, 0x84, 0xae, 5, 0, 0],
                now: vec![0x0f, 0x84, 0x32, 5, 0, 0]
            }
        );
        assert!(parse("10:9090:CC").is_empty());
    }
}
