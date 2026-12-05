#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // #767: modalità sonda. Va intercettata PRIMA di `run()`, perché la
    // single-instance di Tauri inghiottirebbe questo avvio: il processo
    // figlio carica il modello al posto dell'app e riporta l'esito su stdout.
    // `args_os` (niente panic su argomenti non UTF-8) e flag solo come primo
    // argomento: un file chiamato come il flag non dirotta un avvio normale.
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if pap_lib::embeddings_sonda::e_invocazione_sonda(&args) {
        std::process::exit(pap_lib::embeddings_sonda::esegui_da_cli(&args));
    }
    pap_lib::run()
}
