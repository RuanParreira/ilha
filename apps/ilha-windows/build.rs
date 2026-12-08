//! Embute ícone e informações de versão no executável (Explorador,
//! Gerenciador de Tarefas, "Adicionar ou remover programas").

fn main() {
    println!("cargo:rerun-if-changed=assets/ilha.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/ilha.ico")
        .set("ProductName", "Ilha")
        .set("FileDescription", "Ilha");
    res.compile()
        .expect("falha ao embutir o ícone e a versão no executável");
}
