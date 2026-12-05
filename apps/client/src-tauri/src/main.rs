#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // #767: modalità sonda. Va intercettata PRIMA di `run()`, perché la
    // single-instance di Tauri inghiottirebbe questo avvio: il processo
    // figlio carica il modello al posto dell'app e riporta l'esito su stdout.
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == pap_lib::embeddings_sonda::FLAG_SONDA) {
        std::process::exit(pap_lib::embeddings_sonda::esegui_da_cli(&args));
    }
    pap_lib::run()
}
