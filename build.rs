//! Embute ícone e informações de versão no executável (Explorador,
//! Gerenciador de Tarefas, "Adicionar ou remover programas").

use std::ffi::{CString, c_char, c_void};
use std::ptr::null_mut;

const GLASS: &str = "src/glass/glass.hlsl";

// O compilador de shaders do próprio Windows, só para compilar a ilha.
#[link(name = "d3dcompiler_47", kind = "raw-dylib")]
unsafe extern "system" {
    fn D3DCompile(
        source: *const c_void,
        len: usize,
        name: *const c_char,
        defines: *const c_void,
        include: *mut c_void,
        entry: *const c_char,
        target: *const c_char,
        flags: u32,
        effect_flags: u32,
        code: *mut *mut c_void,
        errors: *mut *mut c_void,
    ) -> i32;
    fn D3DWriteBlobToFile(blob: *mut c_void, path: *const u16, overwrite: i32) -> i32;
}

/// Compila uma função de `glass.hlsl` para `out`. Com erro nela, `out` recebe a
/// mensagem do compilador.
fn compile_shader(entry: &str, target: &str, out: &str) {
    const OPTIMIZE: u32 = 1 << 15;
    let source = std::fs::read(GLASS).expect("glass.hlsl");
    let text = |value: &str| CString::new(value).expect("texto sem zeros");
    let (name, entry, target) = (text(GLASS), text(entry), text(target));
    let path: Vec<u16> = out.encode_utf16().chain([0]).collect();
    let (mut code, mut errors) = (null_mut(), null_mut());
    // SAFETY: textos terminados em zero e vivos durante as chamadas.
    unsafe {
        let done = D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            name.as_ptr(),
            null_mut(),
            null_mut(),
            entry.as_ptr(),
            target.as_ptr(),
            OPTIMIZE,
            0,
            &mut code,
            &mut errors,
        );
        let blob = if done < 0 { errors } else { code };
        assert!(!blob.is_null(), "D3DCompile falhou: {done:#x}");
        let written = D3DWriteBlobToFile(blob, path.as_ptr(), 1);
        assert!(written >= 0, "não gravou {out}: {written:#x}");
        if done < 0 {
            panic!("{}", std::fs::read_to_string(out).unwrap_or_default());
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=assets/ilha.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // O vidro é opcional: sem ele, as bibliotecas de vídeo nem são carregadas.
    for dll in ["d3d11", "dcomp", "dxgi", "magnification"] {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{dll}.dll");
    }
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    println!("cargo:rerun-if-changed={GLASS}");
    let out = std::env::var("OUT_DIR").expect("OUT_DIR");
    for (entry, target) in [
        ("whole", "vs_5_0"),
        ("blur_x", "ps_5_0"),
        ("blur_y", "ps_5_0"),
        ("glass", "ps_5_0"),
    ] {
        compile_shader(entry, target, &format!("{out}/{entry}.cso"));
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/ilha.ico")
        .set("ProductName", "Ilha")
        .set("FileDescription", "Ilha");
    res.compile()
        .expect("falha ao embutir o ícone e a versão no executável");
}
