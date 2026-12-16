//! Compiles D3D12 Memory Allocator and the layer's two C functions over it (`d3d12ma/`), for
//! `src/texheap.rs`. Only a Windows target has D3D12.

/// The BIGBIG version shown to Diego (`BIGBIG_DISPLAY_VERSION` at build
/// time, else the first token of `CLANCY_RELEASE_VERSION`, else the repo's
/// `BIGBIG_VERSION` file). The workspace/Cargo version is the upstream base
/// and must not become the visible BIGBIG name.
fn display_version() {
    println!("cargo:rerun-if-env-changed=BIGBIG_DISPLAY_VERSION");
    println!("cargo:rerun-if-env-changed=CLANCY_RELEASE_VERSION");
    println!("cargo:rerun-if-changed=../../BIGBIG_VERSION");
    let valid = |v: &str| {
        let v = v.trim().split_whitespace().next().unwrap_or_default();
        let Some(rest) = v.strip_prefix('V') else { return None };
        let mut parts = rest.split('.');
        let major = parts.next().filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))?;
        let minor = parts.next().filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))?;
        parts.next().is_none().then(|| format!("V{major}.{minor}"))
    };
    let version = std::env::var("BIGBIG_DISPLAY_VERSION").ok().and_then(|v| valid(&v))
        .or_else(|| std::env::var("CLANCY_RELEASE_VERSION").ok().and_then(|v| valid(&v)))
        .or_else(|| std::fs::read_to_string("../../BIGBIG_VERSION").ok().and_then(|v| valid(&v)))
        .unwrap_or_else(|| "V2.1".to_owned());
    println!("cargo:rustc-env=BIGBIG_DISPLAY_VERSION_BUILT={version}");
}

fn main() {
    display_version();
    // The heap-buffer kernel (`heapkernel/`, `src/heap_kernel.rs`):
    // portable C++17 with no Win32/D3D headers, compiled on every
    // target so its differential tests can run offline; only the
    // flag-gated pass calls it. Same `cc` rail as d3d12ma below.
    println!("cargo:rerun-if-changed=heapkernel/heap_kernel.h");
    println!("cargo:rerun-if-changed=heapkernel/heap_kernel.cpp");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .include("heapkernel")
        .file("heapkernel/heap_kernel.cpp")
        .flag_if_supported("/GR-")
        .warnings(true)
        .compile("clancy_heap_kernel");
    println!("cargo:rerun-if-changed=d3d12ma");
    // The directory line covers files added or removed; these name the files
    // compiled below and the header both of them include, so an edit of one
    // reruns the build even where a directory timestamp would not.
    println!("cargo:rerun-if-changed=d3d12ma/D3D12MemAlloc.cpp");
    println!("cargo:rerun-if-changed=d3d12ma/D3D12MemAlloc.h");
    println!("cargo:rerun-if-changed=d3d12ma/shim.cpp");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut d3d12ma = cc::Build::new();
    d3d12ma
        .cpp(true)
        .std("c++17")
        .include("d3d12ma")
        .file("d3d12ma/D3D12MemAlloc.cpp")
        .file("d3d12ma/shim.cpp")
        .warnings(false);
    if d3d12ma.get_compiler().is_like_msvc() {
        // The allocator's std::mutex built at run time, as the Visual C++
        // runtime of before 14.40 (msvcp140.dll) expects: a newer compiler
        // builds it constant, and an older runtime installed on the PC then
        // reads a null where it looks for the lock's table at the first
        // lock (MSVCP140.dll+0x18c34 at the start). Microsoft's own switch
        // for this; a newer runtime takes either form. (Clancy 1.9.3
        // fe32263; no runtime behaviour change on a current runtime.)
        d3d12ma.define("_DISABLE_CONSTEXPR_MUTEX_CONSTRUCTOR", None);
    }
    d3d12ma.compile("clancy_d3d12ma");
    cc::Build::new()
        .file("d3d12ma/seh_guard.c")
        .warnings(false)
        .compile("clancy_seh_guard");
}
