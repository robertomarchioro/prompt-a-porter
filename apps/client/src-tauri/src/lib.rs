// `pub mod` per essere accessibili da `examples/` e `benches/`
// (Step 10 quality gate). I tipi privati rimangono privati per
// visibilità Rust ordinaria.
pub mod audit;
pub mod cartamodello;
pub mod cartamodello_applica;
pub mod cartamodello_verifica;
pub mod cartelle;
pub mod cestino;
pub mod changelog;
pub mod collezioni;
pub mod commenti;
pub mod debug_log;
pub mod editor;
pub mod embeddings;
pub mod embeddings_archivio;
pub mod embeddings_backfill;
pub mod embeddings_download;
#[cfg(test)]
mod embeddings_e2e;
pub mod embeddings_sonda;
pub mod embeddings_stato;
pub mod embeddings_store;
pub mod errore;
pub mod fork;
pub mod import_export;
pub mod libreria;
pub mod linting;
pub mod log_redazione;
pub mod migrazione;
pub mod panic_diagnostics;
pub mod preferenze;
pub mod pricing;
pub mod prompt;
pub mod prompt_componibili;
pub mod provider_ai;
pub mod rating;
pub mod regression;
pub mod ricerca_ibrida;
pub mod ritocco;
pub mod similarity;
pub mod statistiche;
pub mod sync;
pub mod tags_suggest;
pub mod util_random;
pub mod varianti;
pub mod vault;
pub mod segnaposti_globali;
pub mod versioning;

use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, WindowEvent,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tauri_plugin_log::{RotationStrategy, Target, TargetKind};

fn toggle_palette(app: &tauri::AppHandle) {
    if let Some(palette) = app.get_webview_window("palette") {
        if palette.is_visible().unwrap_or(false) {
            let _ = palette.hide();
        } else {
            let _ = palette.show();
            let _ = palette.center();
            let _ = palette.set_focus();
        }
    }
}

fn converti_tasto(tasto: &str) -> Option<Code> {
    match tasto {
        "A" => Some(Code::KeyA),
        "B" => Some(Code::KeyB),
        "C" => Some(Code::KeyC),
        "D" => Some(Code::KeyD),
        "E" => Some(Code::KeyE),
        "F" => Some(Code::KeyF),
        "G" => Some(Code::KeyG),
        "H" => Some(Code::KeyH),
        "I" => Some(Code::KeyI),
        "J" => Some(Code::KeyJ),
        "K" => Some(Code::KeyK),
        "L" => Some(Code::KeyL),
        "M" => Some(Code::KeyM),
        "N" => Some(Code::KeyN),
        "O" => Some(Code::KeyO),
        "P" => Some(Code::KeyP),
        "Q" => Some(Code::KeyQ),
        "R" => Some(Code::KeyR),
        "S" => Some(Code::KeyS),
        "T" => Some(Code::KeyT),
        "U" => Some(Code::KeyU),
        "V" => Some(Code::KeyV),
        "W" => Some(Code::KeyW),
        "X" => Some(Code::KeyX),
        "Y" => Some(Code::KeyY),
        "Z" => Some(Code::KeyZ),
        "0" => Some(Code::Digit0),
        "1" => Some(Code::Digit1),
        "2" => Some(Code::Digit2),
        "3" => Some(Code::Digit3),
        "4" => Some(Code::Digit4),
        "5" => Some(Code::Digit5),
        "6" => Some(Code::Digit6),
        "7" => Some(Code::Digit7),
        "8" => Some(Code::Digit8),
        "9" => Some(Code::Digit9),
        "SPACE" => Some(Code::Space),
        "ENTER" => Some(Code::Enter),
        "TAB" => Some(Code::Tab),
        "BACKSPACE" => Some(Code::Backspace),
        "DELETE" => Some(Code::Delete),
        "ESCAPE" => Some(Code::Escape),
        "ARROWUP" => Some(Code::ArrowUp),
        "ARROWDOWN" => Some(Code::ArrowDown),
        "ARROWLEFT" => Some(Code::ArrowLeft),
        "ARROWRIGHT" => Some(Code::ArrowRight),
        "F1" => Some(Code::F1),
        "F2" => Some(Code::F2),
        "F3" => Some(Code::F3),
        "F4" => Some(Code::F4),
        "F5" => Some(Code::F5),
        "F6" => Some(Code::F6),
        "F7" => Some(Code::F7),
        "F8" => Some(Code::F8),
        "F9" => Some(Code::F9),
        "F10" => Some(Code::F10),
        "F11" => Some(Code::F11),
        "F12" => Some(Code::F12),
        _ => None,
    }
}

fn parse_hotkey(combo: &str) -> Result<Shortcut, String> {
    let parti: Vec<&str> = combo.split('+').collect();
    if parti.is_empty() {
        return Err("Hotkey vuota".into());
    }

    let mut mods = Modifiers::empty();
    for p in &parti[..parti.len() - 1] {
        match p.to_lowercase().as_str() {
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "shift" => mods |= Modifiers::SHIFT,
            "alt" => mods |= Modifiers::ALT,
            "super" | "meta" | "cmd" | "command" => mods |= Modifiers::META,
            _ => return Err(format!("Modificatore sconosciuto: {p}")),
        }
    }

    let tasto = parti.last().unwrap();
    let tasto_upper = tasto.to_uppercase();
    let code = converti_tasto(&tasto_upper)
        .ok_or_else(|| format!("Tasto non supportato: {tasto}"))?;

    let mods_opt = if mods.is_empty() { None } else { Some(mods) };
    Ok(Shortcut::new(mods_opt, code))
}

fn carica_hotkey_preferenze(data_dir: &std::path::Path) -> String {
    let prefs_path = data_dir.join("preferenze.json");
    if let Ok(json) = std::fs::read_to_string(prefs_path) {
        if let Ok(prefs) = serde_json::from_str::<preferenze::Preferenze>(&json) {
            return prefs.hotkey;
        }
    }
    "Ctrl+Shift+P".to_string()
}

/// Legge `idle_unload_secondi` dal file preferenze. `None` se file
/// inesistente o malformato (caller usa il default).
fn carica_idle_unload_pref(data_dir: &std::path::Path) -> Option<u32> {
    let prefs_path = data_dir.join("preferenze.json");
    let json = std::fs::read_to_string(prefs_path).ok()?;
    let prefs: preferenze::Preferenze = serde_json::from_str(&json).ok()?;
    Some(prefs.idle_unload_secondi)
}

/// v0.8.7 Sezione Sviluppo → Debug log: legge preferenza, default false
/// se file inesistente o malformato.
fn carica_debug_log_abilitato(data_dir: &std::path::Path) -> bool {
    let prefs_path = data_dir.join("preferenze.json");
    let Ok(json) = std::fs::read_to_string(prefs_path) else {
        return false;
    };
    let Ok(prefs) = serde_json::from_str::<preferenze::Preferenze>(&json) else {
        return false;
    };
    prefs.debug_log_abilitato
}

/// v0.8.7 cmd Tauri per modificare runtime il livello di logging.
/// Chiamato dal frontend quando l'utente toggla "Debug log abilitato"
/// in Impostazioni → Sviluppo, evita richiesta di riavvio.
#[tauri::command]
fn debug_log_imposta_livello(abilitato: bool) -> Result<(), String> {
    let livello = if abilitato {
        log::LevelFilter::Debug
    } else {
        log::LevelFilter::Warn
    };
    log::set_max_level(livello);
    log::info!("Debug log livello → {:?}", livello);
    Ok(())
}

fn registra_shortcut(app: &tauri::AppHandle, combo: &str) -> Result<(), String> {
    let _ = app.global_shortcut().unregister_all();
    let shortcut = parse_hotkey(combo)?;
    app.global_shortcut()
        .on_shortcut(shortcut, |app_handle, _, event| {
            if event.state == ShortcutState::Pressed {
                toggle_palette(app_handle);
            }
        })
        .map_err(|e| {
            log::error!("registrazione scorciatoia globale fallita: {e}");
            "Impossibile registrare la scorciatoia da tastiera.".to_string()
        })?;
    log::info!("Hotkey registrata: {combo}");
    Ok(())
}

#[tauri::command]
fn registra_hotkey(combo: String, app: tauri::AppHandle) -> Result<(), String> {
    registra_shortcut(&app, &combo)
}

/// Rileva se l'app gira in modalità portable: il pacchetto portable include
/// un marker `.portable` accanto all'eseguibile (vedi release.yml). L'installer
/// NSIS non lo crea. Usato per nascondere l'opzione di avvio automatico: il
/// path dell'exe portable non è stabile (l'utente può spostare la cartella),
/// quindi la voce di autostart si romperebbe.
fn is_portable() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(".portable").exists()))
        .unwrap_or(false)
}

#[tauri::command]
fn app_is_portable() -> bool {
    is_portable()
}

/// Calcola le directory legacy (com.pap.app) e nuova (com.pap.client) per la
/// migrazione one-shot dei dati utente dopo il rename identifier (#389).
///
/// Restituisce Some((legacy, nuova)) se la migrazione e necessaria:
/// legacy esiste e nuova NON esiste ancora. Nessun side-effect: verifica
/// solo l'esistenza delle directory, senza creare o modificare nulla.
pub fn percorso_migrazione_legacy(
    nuova_dir: &std::path::Path,
) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let parent = nuova_dir.parent()?;
    let legacy = parent.join("com.pap.app");
    if legacy.exists() && !nuova_dir.exists() {
        Some((legacy, nuova_dir.to_path_buf()))
    } else {
        None
    }
}

/// Esegue la migrazione one-shot legacy -> nuova directory. Non-fatal.
fn esegui_migrazione_legacy(legacy: &std::path::Path, nuova: &std::path::Path) {
    log::info!(
        "Migrazione dati legacy: {} -> {}",
        legacy.display(),
        nuova.display()
    );
    if let Some(parent) = nuova.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            log::warn!("Migrazione: impossibile creare parent {}: {e}", parent.display());
            return;
        }
    }
    if let Err(e) = std::fs::rename(legacy, nuova) {
        log::warn!("Migrazione rename fallita ({e}), tentativo copia ricorsiva...");
        if let Err(e2) = copia_dir_ricorsiva(legacy, nuova) {
            log::warn!("Migrazione copia ricorsiva fallita: {e2}");
            return;
        }
        if let Err(e3) = std::fs::remove_dir_all(legacy) {
            log::warn!("Migrazione: impossibile rimuovere legacy dopo copia: {e3}");
        }
    }
    log::info!("Migrazione dati legacy completata.");
}

/// Copia ricorsiva di una directory (fallback cross-device).
/// I symlink vengono ignorati: una vault-dir non deve contenerli e seguirli
/// potrebbe copiare file fuori dall'albero sorgente o causare cicli infiniti.
fn copia_dir_ricorsiva(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        if ft.is_symlink() {
            // Salta symlink: non seguire out-of-tree; evita loop su symlink ciclici.
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if ft.is_dir() {
            copia_dir_ricorsiva(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

pub fn run() {
    // Fix #586 — il PRIMA POSSIBILE, prima di ogni plugin/setup Tauri:
    // installa l'hook di panic globale. Motivazione: `ort` (fino a 2.0.0-rc.15)
    // chiama `.expect(...)` internamente su un fallimento di `dlopen` di
    // libonnxruntime — un panic dentro la crate, non un `Result` — e con
    // `panic = "abort"` (profilo release) l'hook di panic di default scrive
    // SOLO su stderr, che un'app GUI non ha: nessuna traccia arrivava mai nel
    // log. L'hook viene invocato ANCHE con `panic = "abort"` (l'abort segue
    // l'hook, non lo sostituisce) — vedi `panic_diagnostics` per i dettagli e
    // l'onestà sui limiti di questa mitigazione (diagnosticabile ≠ eliminato).
    panic_diagnostics::installa();

    // Registra sqlite-vec come auto-extension PRIMA che venga aperta qualunque
    // connessione SQLite (vault SQLCipher incluso). Idempotente via std::sync::Once.
    // Vedi docs/architettura/decisioni/sqlite-vec-sqlcipher.md.
    embeddings_store::registra_auto_extension();

    tauri::Builder::default()
        // Issue #144: single-instance DEVE essere il primo plugin
        // registrato (vedi docs Tauri 2). Quando una seconda istanza
        // viene lanciata, il callback focusa la finestra già attiva
        // e la seconda istanza si chiude → no più doppia tray icon.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(finestra) = app.get_webview_window("libreria") {
                let _ = finestra.show();
                let _ = finestra.unminimize();
                let _ = finestra.set_focus();
            }
        }))
        // v0.8.7 Sezione Sviluppo → Debug log: plugin ufficiale Tauri.
        // Plugin inizializzato con livello max (Trace) per accettare
        // qualunque chiamata; il filtro effettivo è applicato runtime
        // via `log::set_max_level()` in .setup() basato sulla preferenza
        // `debug_log_abilitato` dell'utente. Toggle ON/OFF non richiede
        // riavvio (vedi cmd `debug_log_imposta_livello`).
        //
        // Targets:
        // - LogDir: file `pap.log` in app_log_dir() (rotation 5MB × 5)
        // - Stdout: solo in dev (cargo run / tauri dev)
        // - Webview: bridge console.* JS → log file backend (frontend
        //   chiama `attachConsole()` da @tauri-apps/plugin-log)
        //
        // Fix sicurezza MEDIUM (CWE-532): `ureq` logga a `debug!` l'intero
        // preludio HTTP delle chiamate ai provider AI, mascherando da sé
        // solo `Authorization`/`Cookie` — le chiavi API in `x-api-key`
        // (Anthropic) e `x-goog-api-key` (Gemini) restavano in chiaro nel
        // record. `.format()` sostituisce il formatter di default:
        // `log_redazione::formatta_riga` riproduce ESATTAMENTE lo stesso
        // layout `[data][ora][target][LIVELLO] messaggio` (da cui dipende
        // `debug_log::parse_riga`) e redige il valore degli header
        // sensibili SOLO nei record il cui target inizia per `ureq` — mai
        // nei log applicativi (`pap_lib::…`), per non troncare messaggi
        // che contengono per coincidenza un testo tipo "cookie:" (vedi
        // doc del modulo `log_redazione`). Nessun record viene scartato:
        // `ureq` non emette `info!`/`warn!`, solo `debug!`/`trace!`/
        // `error!` — filtrare quei livelli renderebbe invisibile ogni
        // chiamata fallita a un provider.
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Trace)
                .format(|out, message, record| {
                    let messaggio = message.to_string();
                    let riga =
                        log_redazione::formatta_riga(record.target(), record.level(), &messaggio);
                    out.finish(format_args!("{riga}"));
                })
                .targets([
                    Target::new(TargetKind::LogDir {
                        file_name: Some("pap".to_string()),
                    }),
                    Target::new(TargetKind::Stdout),
                    Target::new(TargetKind::Webview),
                ])
                // v. `log_redazione::MAX_LOG_FILE_SIZE_BYTES` — stessa soglia
                // condivisa con il tetto applicato a `pap-crash.log`
                // (issue #591, `panic_diagnostics::tronca_se_troppo_grande`).
                .max_file_size(log_redazione::MAX_LOG_FILE_SIZE_BYTES as u128) // 5 MB
                .rotation_strategy(RotationStrategy::KeepAll)
                .build(),
        )
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        // v1.0 M1.4 — Tauri Updater: check + download + install di nuove
        // release verificando la firma Ed25519 di `latest.json`. Endpoint
        // configurato in tauri.conf.json punta agli asset GitHub Releases.
        // L'utente invoca `check()` da Impostazioni → Sviluppo (futuro M1.4b)
        // o automaticamente al boot (decisione di policy TBD).
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Avvio automatico al login del SO (Win registry Run per-utente,
        // macOS LaunchAgent, Linux .desktop). L'arg `--minimized` viene
        // aggiunto al comando registrato: al boot l'app parte e si nasconde
        // nel tray (vedi blocco "avvio minimizzato" in .setup()). Toggle in
        // Impostazioni → Sistema; escluso in versione portable.
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        // Fix #443: su Linux (AppImage/.deb) il processo sostituito in-place
        // dall'updater non si auto-rilancia come su Windows (NSIS). Il
        // frontend chiama `relaunch()` da `@tauri-apps/plugin-process` dopo
        // `downloadAndInstall()` per garantire il riavvio su tutte le piattaforme.
        .plugin(tauri_plugin_process::init())
        // Fix #554/#555/#557: apre link esterni (documentazione, sito,
        // repository, note di rilascio) nel browser di sistema. Nessun
        // plugin opener era mai stato registrato: i vecchi
        // `<a target="_blank">` nel frontend non hanno mai funzionato in
        // webview. Il frontend usa `apri-url.ts`, che valida lo schema
        // (solo http/https) prima di invocare questo plugin.
        .plugin(tauri_plugin_opener::init())
        // Issue #558 punto 2: l'export ZIP dei log chiede ora all'utente
        // dove salvare, invece di scrivere sempre nella stessa cartella
        // fissa. Fix HIGH (review avversariale pre-merge PR #570): il
        // dialog si apre dal comando Rust `debug_log_esporta_zip`
        // (`DialogExt::dialog().file().blocking_save_file()`), MAI più
        // invocato via IPC dal frontend — quindi **nessun permesso
        // `dialog:*` in capabilities/default.json**: l'ACL Tauri gate
        // solo il boundary IPC JS→Rust, non le chiamate dirette tra
        // funzioni Rust. Il plugin resta comunque registrato qui perché
        // `DialogExt::dialog()` legge lo stato gestito che `init()`
        // inserisce nell'AppHandle.
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("Impossibile ottenere la directory dati dell'app: {e}"))?;

            // Fix #586: appena la directory dei log è risolvibile, la comunica
            // all'hook di panic installato in cima a `run()` — così il file
            // `pap-crash.log` finisce accanto a `pap.log` invece che nella
            // temp-dir di fallback. Non-fatal se la risoluzione fallisce (resta
            // il fallback); questo è best-effort diagnostico, non deve mai
            // impedire l'avvio dell'app.
            match app.path().app_log_dir() {
                Ok(log_dir) => panic_diagnostics::imposta_directory_crash_log(log_dir),
                Err(e) => log::warn!("Impossibile determinare la cartella dei log per il crash log: {e}"),
            }

            // -- Migrazione one-shot dati legacy com.pap.app -> com.pap.client --
            // Prima esecuzione dopo il rename identifier (#389): sposta la
            // vecchia directory nella nuova posizione. Non-fatal, idempotente.
            if let Some((legacy, nuova)) = percorso_migrazione_legacy(&data_dir) {
                esegui_migrazione_legacy(&legacy, &nuova);
            }

            // v0.8.7 Sezione Sviluppo → Debug log: applica livello dalla
            // preferenza dell'utente. Default WARN (file leggero), DEBUG
            // se l'utente ha attivato il toggle in Impostazioni.
            let abilitato = carica_debug_log_abilitato(&data_dir);
            let livello_iniziale = if abilitato {
                log::LevelFilter::Debug
            } else {
                log::LevelFilter::Warn
            };
            log::set_max_level(livello_iniziale);
            log::info!(
                "PaP avviato — debug log: {} (livello {:?})",
                if abilitato { "ON" } else { "OFF" },
                livello_iniziale
            );

            app.manage(vault::VaultState::new(data_dir.clone()));
            app.manage(preferenze::PreferenzeState::new(data_dir.clone()));
            app.manage(embeddings::EmbeddingsState::new());
            // #767: una sentinella rimasta = il caricamento precedente è crashato.
            embeddings_stato::riconcilia_all_avvio(&data_dir);
            // #767: le ricerche non caricano mai il modello da sole sul
            // proprio thread: chiedono questo lanciatore, che esegue sonda +
            // caricamento su un thread in background.
            {
                let handle = app.handle().clone();
                let rt_state = app.state::<embeddings::EmbeddingsState>();
                embeddings_stato::imposta_avvio_bg(&rt_state, move || {
                    let handle = handle.clone();
                    std::thread::spawn(move || {
                        let vault = handle.state::<vault::VaultState>();
                        let rt_state = handle.state::<embeddings::EmbeddingsState>();
                        let esito =
                            embeddings_stato::esegui_caricamento_bg(&rt_state, vault.data_dir());
                        // Modello pronto: calcola gli embedding che mancano
                        // (prompt creati prima o mentre era scaricato).
                        if esito.caricato {
                            embeddings_backfill::avvia_in_background(&handle);
                        }
                        // Dopo il return il flag `bg_in_corso` è già libero.
                        if let Err(e) = handle
                            .emit(embeddings_stato::EVENTO_CARICAMENTO_TERMINATO, esito)
                        {
                            log::warn!("embeddings: evento di fine caricamento non inviato: {e}");
                        }
                    });
                });
                // Ricerca semantica attiva → il modello si ricarica da solo a
                // ogni avvio, in background. Prima restava «Pronto» finché
                // non si cercava qualcosa, e sembrava da reinizializzare.
                if embeddings_stato::avvio_automatico_richiesto(&data_dir) {
                    log::info!("embeddings: ricerca semantica attiva, carico il modello in background");
                    if let Err(e) =
                        embeddings_stato::assicura_senza_bloccare(&rt_state, &data_dir)
                    {
                        log::info!("embeddings: avvio automatico: {e}");
                    }
                }
            }

            // ── Menu contestuale del tray ──

            let apri = MenuItem::with_id(app, "apri_palette", "Apri palette", true, None::<&str>)?;
            let nuovo =
                MenuItem::with_id(app, "nuovo_prompt", "Nuovo prompt", true, None::<&str>)?;
            let libreria =
                MenuItem::with_id(app, "mostra_libreria", "Mostra libreria", true, None::<&str>)?;
            let impostazioni =
                MenuItem::with_id(app, "impostazioni", "Impostazioni", true, None::<&str>)?;
            let esci = MenuItem::with_id(app, "esci", "Esci", true, None::<&str>)?;

            let menu = Menu::with_items(app, &[&apri, &nuovo, &libreria, &impostazioni, &esci])?;

            // Icona del tray: usa l'icona di default della finestra (compilata
            // da tauri.conf.json bundle.icon). Senza questa, su Windows
            // l'icona del tray appare come spazio vuoto e Windows talvolta
            // mostra una seconda icona "running app" non hookata al menu.
            let icona_tray = app
                .default_window_icon()
                .cloned()
                .ok_or("Icona di default non disponibile")?;

            let _tray = TrayIconBuilder::new()
                .icon(icona_tray)
                .menu(&menu)
                .show_menu_on_left_click(false)
                .tooltip("Prompt a Porter")
                .on_tray_icon_event(|tray, event| {
                    // Click sinistro su tray → mostra/focus libreria.
                    // Click destro → menù contestuale (default Tauri 2 con
                    // show_menu_on_left_click(false)). Vedi issue #3.
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(finestra) =
                            tray.app_handle().get_webview_window("libreria")
                        {
                            let _ = finestra.show();
                            let _ = finestra.set_focus();
                        }
                    }
                })
                .on_menu_event(|app, event| {
                    // Issue #146: gli item "nuovo_prompt" e "impostazioni"
                    // facevano solo show+focus della finestra senza
                    // notificare l'azione al webview → utente vedeva la
                    // finestra ma niente accadeva. Ora dopo show+focus
                    // emette un event Tauri che il client ascolta in
                    // Shell.svelte e traduce in apriModale / dispatch
                    // pap:nuovo-prompt.
                    let mostra_libreria = || {
                        if let Some(finestra) = app.get_webview_window("libreria") {
                            let _ = finestra.show();
                            let _ = finestra.unminimize();
                            let _ = finestra.set_focus();
                        }
                    };
                    match event.id.as_ref() {
                        "apri_palette" => {
                            toggle_palette(app);
                        }
                        "nuovo_prompt" => {
                            mostra_libreria();
                            let _ = app.emit("tray:nuovo-prompt", ());
                        }
                        "mostra_libreria" => {
                            mostra_libreria();
                        }
                        "impostazioni" => {
                            mostra_libreria();
                            let _ = app.emit("tray:apri-impostazioni", ());
                        }
                        "esci" => {
                            app.exit(0);
                        }
                        _ => {}
                    }
                })
                .build(app)?;

            // ── Mantieni la finestra libreria viva alla chiusura ──
            // Quando l'utente chiude la finestra (X o Alt+F4), intercettiamo
            // CloseRequested e nascondiamo la finestra nel tray invece di
            // lasciarla distruggere. Questo garantisce che get_webview_window
            // ritorni sempre Some anche dopo la "chiusura", così le azioni del
            // menu contestuale del tray (nuovo_prompt, impostazioni, ecc.)
            // trovano sempre una finestra viva a cui emettere l'evento.
            // Fix issue #285.
            if let Some(finestra_libreria) = app.get_webview_window("libreria") {
                let finestra_clone = finestra_libreria.clone();
                finestra_libreria.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = finestra_clone.hide();
                    }
                });
            }

            // ── Registra hotkey globale ──

            let hotkey_combo = carica_hotkey_preferenze(&data_dir);
            if let Err(e) = registra_shortcut(app.handle(), &hotkey_combo) {
                log::warn!("Impossibile registrare hotkey '{hotkey_combo}': {e}");
            }

            // ── Task background: idle-unload Session embeddings (Step 10) ──
            //
            // Ogni IDLE_CHECK_INTERVAL_SEC controlla la preferenza
            // utente `idle_unload_secondi`. Se > 0 e la Session ort è
            // stata inattiva da almeno quella soglia, la droppa per
            // liberare RAM. La preferenza viene riletta a ogni tick così
            // l'utente può cambiarla dall'UI senza riavvio.
            //
            // Thread OS dedicato (no async) — il workload è molto leggero
            // (~1 lock check ogni 30s) e non richiede tokio.
            const IDLE_CHECK_INTERVAL_SEC: u64 = 30;
            let handle_idle = app.handle().clone();
            let data_dir_idle = data_dir.clone();
            std::thread::spawn(move || {
                let intervallo =
                    std::time::Duration::from_secs(IDLE_CHECK_INTERVAL_SEC);
                loop {
                    std::thread::sleep(intervallo);
                    let soglia_sec =
                        carica_idle_unload_pref(&data_dir_idle).unwrap_or(300);
                    if soglia_sec == 0 {
                        continue; // disattivata
                    }
                    let rt_state = handle_idle.state::<embeddings::EmbeddingsState>();
                    let _ = embeddings::unload_se_idle(
                        &rt_state,
                        std::time::Duration::from_secs(soglia_sec as u64),
                    );
                }
            });

            // ── Avvio minimizzato nel tray (autostart) ──
            // Se l'app è stata lanciata al login dal plugin autostart, l'arg
            // `--minimized` è presente: nascondiamo la finestra principale,
            // così l'utente trova solo l'icona nel tray (la finestra è solo
            // nascosta, non distrutta → l'app resta viva). Click sull'icona
            // o item "Mostra libreria" la riportano in primo piano.
            if std::env::args_os().any(|arg| arg == "--minimized") {
                if let Some(finestra) = app.get_webview_window("libreria") {
                    let _ = finestra.hide();
                }
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            vault::vault_esiste,
            vault::vault_aperto,
            vault::vault_crea,
            vault::vault_crea_aperto,
            vault::vault_cifrato,
            vault::vault_unlock,
            vault::vault_lock,
            vault::vault_cambia_password,
            vault::vault_cifra,
            vault::vault_percorso,
            vault::vault_elimina,
            preferenze::preferenze_carica,
            preferenze::preferenze_salva,
            prompt::prompt_cerca,
            ricerca_ibrida::prompt_cerca_ibrida,
            libreria::libreria_conteggi,
            libreria::libreria_lista,
            libreria::libreria_dettaglio,
            libreria::libreria_toggle_preferito,
            libreria::libreria_tag_lista,
            editor::prompt_crea,
            editor::prompt_aggiorna,
            editor::prompt_registra_uso,
            editor::prompt_elimina,
            editor::prompt_tag_aggiungi,
            editor::prompt_tag_rimuovi,
            versioning::prompt_get_history,
            versioning::prompt_rollback,
            sync::sync_applica_delta,
            sync::sync_token_carica,
            sync::sync_token_salva,
            audit::audit_lista,
            audit::audit_query,
            audit::audit_export_csv,
            audit::audit_cleanup_oltre_giorni,
            import_export::vault_export_json,
            import_export::vault_export_json_su_file,
            import_export::vault_export_folder_json,
            import_export::vault_import_json,
            import_export::prompt_export_markdown,
            import_export::prompt_export_markdown_su_file,
            import_export::prompt_export_markdown_bulk_su_file,
            import_export::prompt_import_markdown,
            import_export::vault_import_markdown_bulk,
            import_export::vault_export_markdown_zip,
            import_export::vault_export_markdown_zip_su_file,
            statistiche::statistiche_query,
            embeddings::embeddings_status,
            embeddings::embeddings_download,
            embeddings::embeddings_init,
            embeddings::embeddings_riprova,
            embeddings::embeddings_ripara,
            embeddings::embeddings_compute,
            embeddings_backfill::embeddings_conteggio,
            embeddings_backfill::embeddings_calcola,
            embeddings::embeddings_disattiva,
            tags_suggest::tags_suggest,
            linting::prompt_lint,
            linting::prompt_lint_regole,
            prompt_componibili::prompt_compila,
            prompt_componibili::prompt_compila_inline,
            prompt_componibili::prompt_resolve_import_preview,
            prompt_componibili::prompt_suggest_intellisense,
            prompt_componibili::prompt_dipendenti,
            prompt_componibili::import_rimuovi_da_dipendenti,
            cartelle::folder_lista,
            cartelle::folder_crea,
            cartelle::folder_rinomina,
            cartelle::folder_sposta,
            cartelle::folder_riordina,
            cartelle::folder_elimina,
            cartelle::prompt_sposta,
            cartelle::prompt_riordina,
            cestino::cestino_lista,
            cestino::prompt_ripristina,
            cestino::prompt_elimina_definitivo,
            cestino::cestino_svuota,
            regression::golden_crea,
            regression::golden_aggiorna,
            regression::golden_elimina,
            regression::golden_lista,
            regression::golden_esegui,
            regression::regression_report,
            regression::regression_report_csv,
            provider_ai::provider_ollama_genera,
            provider_ai::provider_config_lista,
            provider_ai::provider_config_salva,
            provider_ai::provider_config_elimina,
            ritocco::ritocco_esegui,
            varianti::prompt_crea_variante,
            varianti::varianti_lista,
            varianti::prompt_promuovi_variante,
            fork::prompt_fork,
            fork::fork_info,
            rating::rating_aggiungi,
            rating::rating_aggregato,
            segnaposti_globali::globale_placeholder_lista,
            segnaposti_globali::globale_placeholder_aggiorna,
            segnaposti_globali::globale_placeholder_elimina,
            debug_log_imposta_livello,
            debug_log::debug_log_info,
            debug_log::debug_log_apri_cartella,
            debug_log::debug_log_pulisci,
            debug_log::debug_log_esporta_zip,
            debug_log::debug_log_leggi,
            changelog::changelog_sezione_remota,
            collezioni::collezioni_elenca,
            collezioni::collezioni_importa,
            collezioni::collezioni_aggiorna,
            cartamodello::cartamodello_analizza,
            cartamodello_applica::cartamodello_applica,
            registra_hotkey,
            app_is_portable,
        ])
        .build(tauri::generate_context!())
        .expect("Errore durante l'avvio di Prompt a Porter")
        .run(|app_handle, evento| {
            // #767: un'uscita ordinaria durante il caricamento del modello
            // non deve lasciare la sentinella (sarebbe scambiata per un crash).
            if let tauri::RunEvent::Exit = evento {
                if let Some(vault) = app_handle.try_state::<vault::VaultState>() {
                    embeddings_stato::rimuovi_sentinella_in_uscita(vault.data_dir());
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_portable_falso_senza_marker() {
        // Nell'ambiente di test l'eseguibile è il test runner: non ha un
        // file `.portable` accanto, quindi deve risultare NON portable.
        // Copre il percorso current_exe()→parent()→join(".portable")→false.
        assert!(!is_portable());
    }


    #[test]
    fn migrazione_legacy_rilevata_quando_legacy_esiste_e_nuova_no() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let legacy = root.join("com.pap.app");
        let nuova = root.join("com.pap.client");
        std::fs::create_dir_all(&legacy).unwrap();
        let risultato = percorso_migrazione_legacy(&nuova);
        let (l, n) = risultato.expect("deve essere Some");
        assert_eq!(l, legacy);
        assert_eq!(n, nuova);
    }

    #[test]
    fn migrazione_legacy_none_quando_nuova_gia_esiste() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        let legacy = root.join("com.pap.app");
        let nuova = root.join("com.pap.client");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::create_dir_all(&nuova).unwrap();
        assert!(percorso_migrazione_legacy(&nuova).is_none());
    }

    #[test]
    fn migrazione_legacy_none_quando_legacy_assente() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let nuova = tmp.path().join("com.pap.client");
        std::fs::create_dir_all(&nuova).unwrap();
        assert!(percorso_migrazione_legacy(&nuova).is_none());
    }

    #[test]
    fn migrazione_legacy_none_fresh_install() {
        // Fresh install: nessuna directory esiste.
        let tmp = tempfile::tempdir().expect("tempdir");
        let nuova = tmp.path().join("com.pap.client");
        assert!(percorso_migrazione_legacy(&nuova).is_none());
    }

    /// Verifica che copia_dir_ricorsiva ignori i symlink invece di seguirli.
    /// Gated su Unix perché std::os::unix::fs::symlink non esiste su Windows.
    #[cfg(unix)]
    #[test]
    fn copia_dir_ricorsiva_salta_symlink() {
        use std::os::unix::fs::symlink;

        let tmp = tempfile::tempdir().expect("tempdir");
        let src = tmp.path().join("src");
        let dst = tmp.path().join("dst");
        std::fs::create_dir_all(&src).unwrap();

        // File normale: deve essere copiato.
        std::fs::write(src.join("file.txt"), b"ciao").unwrap();

        // Symlink che punta fuori dall'albero: non deve essere copiato.
        let fuori = tmp.path().join("segreto.txt");
        std::fs::write(&fuori, b"segreto").unwrap();
        symlink(&fuori, src.join("link_fuori")).unwrap();

        copia_dir_ricorsiva(&src, &dst).expect("copia ok");

        // Il file normale è stato copiato.
        assert!(dst.join("file.txt").exists(), "file normale mancante");

        // Il symlink NON è stato copiato (né seguito).
        assert!(
            !dst.join("link_fuori").exists(),
            "il symlink non deve essere copiato nella destinazione"
        );
    }
}
