//! Device-specific choices fixed when the D3D12 device is made.
//! A missing adapter description leaves the normal copy and geometry paths intact.

#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct UploadOptions {
    pub(super) graphics: bool,
    pub(super) whole_geometry: bool,
    pub(super) disable_gpu_upload: bool,
}

impl UploadOptions {
    pub(super) fn for_adapter(vendor: u32, dedicated: u64) -> Self {
        Self::choose(vendor, dedicated, |key| std::env::var(key).ok())
    }

    fn choose(vendor: u32, dedicated: u64, read: impl Fn(&str) -> Option<String>) -> Self {
        if vendor != crate::vendor::AMD {
            return Self::default();
        }
        Self {
            graphics: read("BOGDY_COPY_ON_GRAPHICS").as_deref() == Some("1"),
            whole_geometry: dedicated >= 14 << 30
                && read("BOGDY_WHOLE_GEOMETRY").as_deref() == Some("1"),
            disable_gpu_upload: read("BOGDY_GPU_UPLOAD").as_deref() == Some("0"),
        }
    }

    pub(super) fn allocator(&self) -> usize {
        if self.graphics {
            crate::allocators::DIRECT
        } else {
            crate::allocators::COPY
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_options_are_amd_only_and_opt_in() {
        for vendor in [0, crate::vendor::NVIDIA, crate::vendor::INTEL] {
            assert_eq!(
                UploadOptions::choose(vendor, 24 << 30, |_| panic!()),
                UploadOptions::default()
            );
        }
        let base = UploadOptions::choose(crate::vendor::AMD, 16 << 30, |_| None);
        assert_eq!(base, UploadOptions::default());
        assert_eq!(base.allocator(), crate::allocators::COPY);
        let options = |bytes| {
            UploadOptions::choose(crate::vendor::AMD, bytes, |key| {
                Some(if key == "BOGDY_GPU_UPLOAD" { "0" } else { "1" }.into())
            })
        };
        assert!(!options((14 << 30) - 1).whole_geometry);
        assert!(options(14 << 30).whole_geometry);
        assert!(options(8 << 30).disable_gpu_upload);
        assert_eq!(options(8 << 30).allocator(), crate::allocators::DIRECT);
    }
}
