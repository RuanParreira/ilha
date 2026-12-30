//! Embute ícone e informações de versão no executável (Explorador,
//! Gerenciador de Tarefas, "Adicionar ou remover programas").

fn main() {
    println!("cargo:rerun-if-changed=assets/ilha.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // O vidro é opcional: sem ele, as bibliotecas de vídeo nem são carregadas.
    for dll in ["d3d11", "d3dcompiler_47", "dcomp", "dxgi", "magnification"] {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{dll}.dll");
    }
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/ilha.ico")
        .set("ProductName", "Ilha")
        .set("FileDescription", "Ilha");
    res.compile()
        .expect("falha ao embutir o ícone e a versão no executável");
}
