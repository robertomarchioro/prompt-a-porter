// Sonda di caricamento del modello di embedding in un processo figlio (#767).
//
// ONNX Runtime è C++: un SIGILL (CPU senza AVX), un SIGSEGV o un abort da
// eccezione uccidono il processo che lo carica, e il panic hook di Rust non
// li vede. Per questo, prima del PRIMO caricamento nell'app, l'eseguibile
// viene rilanciato con `--sonda-embeddings`: il figlio fa gli stessi passi
// del caricamento reale (integrità, staging, preflight, Session, tokenizer)
// più UN embedding di prova. Se il figlio muore o si pianta, l'app resta in
// piedi e registra il perché.
//
// Due metà:
// - lato figlio: `esegui_da_cli`, chiamata da `main` PRIMA di costruire
//   Tauri (la single-instance inghiottirebbe un secondo avvio);
// - lato genitore: `esegui_comando_sonda`, che lancia un `Command`, attende
//   con timeout, uccide il figlio se serve e classifica l'uscita.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// Argomento che attiva la modalità sonda in `main`.
pub const FLAG_SONDA: &str = "--sonda-embeddings";
/// Argomento che precede la cartella dati dell'app.
pub const FLAG_DIR_DATI: &str = "--dir-dati";

/// Tempo massimo concesso al figlio (caricare ~120 MB e fare un embedding su
/// una macchina lenta o con antivirus che scansiona la DLL può richiedere
/// diversi secondi).
pub const TIMEOUT_SONDA: Duration = Duration::from_secs(90);

/// Quanto stderr si conserva per il log (si tiene la CODA).
const MAX_STDERR_BYTES: usize = 4096;
/// Quanto stdout si legge (la riga JSON di esito è l'ultima).
const MAX_STDOUT_BYTES: usize = 64 * 1024;
/// Dopo l'uscita del figlio, quanto attendere i thread lettori (un nipote
/// che eredita le pipe potrebbe tenerle aperte).
const ATTESA_LETTORI: Duration = Duration::from_secs(2);
const INTERVALLO_POLL: Duration = Duration::from_millis(25);
/// Codice di uscita del figlio per un errore pulito (≠ da un crash).
const CODICE_ERRORE_PULITO: i32 = 2;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ─────────── Lato genitore ───────────

/// Esito della sonda, già classificato.
#[derive(Debug, Clone, PartialEq)]
pub enum EsitoSonda {
    /// Il figlio ha caricato il modello e calcolato l'embedding di prova.
    Ok,
    /// Il figlio ha riportato un errore gestito (o non si è potuto avviare).
    ErrorePulito { messaggio: String, dettaglio: String },
    /// Il figlio è morto per un segnale / codice di eccezione.
    Crash {
        /// Es. «segnale 4» oppure «0xC000001D».
        codice: String,
        /// Descrizione leggibile in italiano (diventa il motivo mostrato).
        descrizione: String,
        stderr: String,
    },
    /// Il figlio non ha finito entro il timeout ed è stato ucciso.
    Timeout { stderr: String },
}

/// Costruisce il comando reale: l'eseguibile corrente con `--sonda-embeddings`.
/// Niente shell. Su Windows nessuna finestra di console.
pub fn comando_sonda(exe: &Path, data_dir: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.arg(FLAG_SONDA).arg(FLAG_DIR_DATI).arg(data_dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Lancia la sonda reale. Nei test non si rilancia mai il binario di test.
#[cfg(not(test))]
pub fn sonda_reale(data_dir: &Path) -> EsitoSonda {
    match std::env::current_exe() {
        Ok(exe) => esegui_comando_sonda(comando_sonda(&exe, data_dir), TIMEOUT_SONDA),
        Err(e) => EsitoSonda::ErrorePulito {
            messaggio: "Impossibile avviare la verifica del modello.".into(),
            dettaglio: format!("percorso dell'eseguibile non disponibile: {e}"),
        },
    }
}

#[cfg(test)]
pub fn sonda_reale(_data_dir: &Path) -> EsitoSonda {
    EsitoSonda::ErrorePulito {
        messaggio: "sonda reale non disponibile nei test".into(),
        dettaglio: String::new(),
    }
}

/// Esegue `cmd` con stdout/stderr su pipe, attende fino a `timeout` e lo
/// uccide se scade. Classifica l'uscita.
pub fn esegui_comando_sonda(mut cmd: Command, timeout: Duration) -> EsitoSonda {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut figlio = match cmd.spawn() {
        Ok(f) => f,
        Err(e) => {
            return EsitoSonda::ErrorePulito {
                messaggio: "Impossibile avviare la verifica del modello.".into(),
                dettaglio: e.to_string(),
            }
        }
    };
    let rx_out = leggi_coda_in_thread(figlio.stdout.take(), MAX_STDOUT_BYTES);
    let rx_err = leggi_coda_in_thread(figlio.stderr.take(), MAX_STDERR_BYTES);

    let scadenza = Instant::now() + timeout;
    let stato = loop {
        match figlio.try_wait() {
            Ok(Some(stato)) => break Some(stato),
            Ok(None) if Instant::now() >= scadenza => {
                let _ = figlio.kill();
                let _ = figlio.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(INTERVALLO_POLL),
            Err(e) => {
                let _ = figlio.kill();
                let _ = figlio.wait();
                return EsitoSonda::ErrorePulito {
                    messaggio: "Impossibile attendere la verifica del modello.".into(),
                    dettaglio: e.to_string(),
                };
            }
        }
    };

    let stdout = rx_out.recv_timeout(ATTESA_LETTORI).unwrap_or_default();
    let stderr = rx_err.recv_timeout(ATTESA_LETTORI).unwrap_or_default();
    match stato {
        None => EsitoSonda::Timeout { stderr },
        Some(stato) => interpreta_uscita(&stato, &stdout, stderr),
    }
}

/// Legge `lettore` fino a EOF in un thread, conservando solo gli ultimi
/// `max` byte; il testo arriva sul canale restituito.
fn leggi_coda_in_thread<R: Read + Send + 'static>(
    lettore: Option<R>,
    max: usize,
) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut coda: Vec<u8> = Vec::new();
        if let Some(mut lettore) = lettore {
            let mut blocco = [0u8; 1024];
            while let Ok(n) = lettore.read(&mut blocco) {
                if n == 0 {
                    break;
                }
                coda.extend_from_slice(&blocco[..n]);
                if coda.len() > max {
                    coda.drain(..coda.len() - max);
                }
            }
        }
        let _ = tx.send(String::from_utf8_lossy(&coda).into_owned());
    });
    rx
}

fn interpreta_uscita(stato: &ExitStatus, stdout: &str, stderr: String) -> EsitoSonda {
    if let Some((codice, descrizione)) = crash_da_stato(stato) {
        return EsitoSonda::Crash { codice, descrizione, stderr };
    }
    let json = ultima_riga_json(stdout);
    if stato.success() {
        let ok = json.as_ref().and_then(|v| v.get("ok")).and_then(Value::as_bool) == Some(true);
        if ok {
            return EsitoSonda::Ok;
        }
        return EsitoSonda::ErrorePulito {
            messaggio: "La verifica del modello è terminata senza un esito leggibile.".into(),
            dettaglio: stderr,
        };
    }
    let messaggio = json
        .as_ref()
        .and_then(|v| v.get("errore"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| ultima_riga_non_vuota(&stderr))
        .unwrap_or_else(|| match stato.code() {
            Some(c) => format!("La verifica del modello è terminata con codice {c}."),
            None => "La verifica del modello è terminata in modo anomalo.".into(),
        });
    EsitoSonda::ErrorePulito { messaggio, dettaglio: stderr }
}

fn ultima_riga_json(testo: &str) -> Option<Value> {
    testo
        .lines()
        .rev()
        .find(|r| !r.trim().is_empty())
        .and_then(|r| serde_json::from_str(r.trim()).ok())
}

fn ultima_riga_non_vuota(testo: &str) -> Option<String> {
    testo
        .lines()
        .rev()
        .map(str::trim)
        .find(|r| !r.is_empty())
        .map(str::to_owned)
}

/// `Some((codice, descrizione))` se il processo è morto per segnale (Unix) o
/// con un codice di eccezione NTSTATUS (Windows).
fn crash_da_stato(stato: &ExitStatus) -> Option<(String, String)> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(segnale) = stato.signal() {
            return Some((format!("segnale {segnale}"), descrivi_segnale(segnale)));
        }
    }
    let codice = stato.code()? as u32;
    if codice & 0xC000_0000 == 0xC000_0000 {
        return Some((format!("0x{codice:08X}"), descrivi_ntstatus(codice)));
    }
    None
}

#[cfg(target_os = "linux")]
const SIGBUS: i32 = 7;
#[cfg(not(target_os = "linux"))]
const SIGBUS: i32 = 10;

/// Descrizione in italiano dei segnali di terminazione più comuni.
pub(crate) fn descrivi_segnale(segnale: i32) -> String {
    match segnale {
        4 => "La CPU non supporta le istruzioni richieste dal modello (ad esempio AVX).".into(),
        11 => "Il motore di ricerca semantica ha fatto un accesso non valido alla memoria (SIGSEGV).".into(),
        s if s == SIGBUS => "Il motore di ricerca semantica ha fatto un accesso non valido alla memoria (SIGBUS).".into(),
        6 => "Il motore di ricerca semantica si è interrotto in modo anomalo (SIGABRT).".into(),
        9 => "Il caricamento del modello è stato terminato dal sistema (forse per memoria insufficiente).".into(),
        s => format!("Il caricamento del modello si è interrotto con il segnale {s}."),
    }
}

/// Descrizione in italiano dei codici NTSTATUS di terminazione più comuni.
pub(crate) fn descrivi_ntstatus(codice: u32) -> String {
    match codice {
        0xC000_001D => "La CPU non supporta le istruzioni richieste dal modello (ad esempio AVX).".into(),
        0xC000_0005 => "Il motore di ricerca semantica ha fatto un accesso non valido alla memoria.".into(),
        0xC000_0409 => "Il motore di ricerca semantica si è interrotto in modo anomalo (errore critico).".into(),
        0xC000_0135 => "Manca una libreria di sistema necessaria: installa il runtime Visual C++ (VC++ Redistributable) e riprova.".into(),
        c => format!("Il caricamento del modello si è interrotto con il codice 0x{c:08X}."),
    }
}

// ─────────── Lato figlio ───────────

/// Punto d'ingresso dal `main`: installa un logger su stderr (così la coda
/// di stderr riporta anche i dettagli tecnici degli errori) ed esegue la
/// sonda. Ritorna il codice di uscita del processo; scrive UNA riga JSON su
/// stdout.
pub fn esegui_da_cli(args: &[String]) -> i32 {
    installa_logger_stderr();
    esegui_sonda(args, &mut std::io::stdout())
}

fn esegui_sonda(args: &[String], out: &mut dyn Write) -> i32 {
    let Some(dir_dati) = valore_argomento(args, FLAG_DIR_DATI) else {
        scrivi_riga(out, &json!({"ok": false, "errore": "cartella dati mancante (--dir-dati)"}));
        return CODICE_ERRORE_PULITO;
    };
    match crate::embeddings::sonda_in_processo(Path::new(dir_dati)) {
        Ok(dimensione) => {
            scrivi_riga(out, &json!({"ok": true, "dimensione": dimensione}));
            0
        }
        Err(e) => {
            scrivi_riga(out, &json!({"ok": false, "errore": e.to_string()}));
            CODICE_ERRORE_PULITO
        }
    }
}

fn scrivi_riga(out: &mut dyn Write, valore: &Value) {
    let _ = writeln!(out, "{valore}");
    let _ = out.flush();
}

fn valore_argomento<'a>(args: &'a [String], nome: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == nome)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

struct LoggerStderr;

impl log::Log for LoggerStderr {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!("[{}] {}", record.level(), record.args());
        }
    }

    fn flush(&self) {}
}

static LOGGER_STDERR: LoggerStderr = LoggerStderr;

fn installa_logger_stderr() {
    if log::set_logger(&LOGGER_STDERR).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    const TIMEOUT_TEST: Duration = Duration::from_secs(10);

    fn sh(script: &str) -> Command {
        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg(script);
        cmd
    }

    // I test del runner usano `sh`: solo Unix.
    #[cfg(unix)]
    mod runner_unix {
        use super::*;

        #[test]
        fn uscita_pulita_con_json_ok_e_ok() {
            let esito = esegui_comando_sonda(sh(r#"echo '{"ok":true}'"#), TIMEOUT_TEST);
            assert_eq!(esito, EsitoSonda::Ok);
        }

        #[test]
        fn uscita_zero_senza_json_non_e_ok() {
            let esito = esegui_comando_sonda(sh("echo ciao"), TIMEOUT_TEST);
            assert!(matches!(esito, EsitoSonda::ErrorePulito { .. }), "{esito:?}");
        }

        #[test]
        fn errore_pulito_con_stderr_e_codice_3() {
            let esito = esegui_comando_sonda(sh("echo boom >&2; exit 3"), TIMEOUT_TEST);
            match esito {
                EsitoSonda::ErrorePulito { messaggio, dettaglio } => {
                    assert_eq!(messaggio, "boom");
                    assert!(dettaglio.contains("boom"));
                }
                altro => panic!("atteso ErrorePulito, ottenuto {altro:?}"),
            }
        }

        #[test]
        fn errore_pulito_preferisce_il_messaggio_del_json() {
            let esito = esegui_comando_sonda(
                sh(r#"echo '{"ok":false,"errore":"modello corrotto"}'; echo rumore >&2; exit 2"#),
                TIMEOUT_TEST,
            );
            match esito {
                EsitoSonda::ErrorePulito { messaggio, .. } => assert_eq!(messaggio, "modello corrotto"),
                altro => panic!("atteso ErrorePulito, ottenuto {altro:?}"),
            }
        }

        #[test]
        fn sigsegv_e_un_crash() {
            let esito = esegui_comando_sonda(sh("kill -SEGV $$"), TIMEOUT_TEST);
            match esito {
                EsitoSonda::Crash { codice, descrizione, .. } => {
                    assert_eq!(codice, "segnale 11");
                    assert!(descrizione.contains("memoria"), "{descrizione}");
                }
                altro => panic!("atteso Crash, ottenuto {altro:?}"),
            }
        }

        #[test]
        fn sigill_e_cpu_non_supportata() {
            let esito = esegui_comando_sonda(sh("kill -ILL $$"), TIMEOUT_TEST);
            match esito {
                EsitoSonda::Crash { codice, descrizione, .. } => {
                    assert_eq!(codice, "segnale 4");
                    assert!(descrizione.contains("CPU"), "{descrizione}");
                    assert!(descrizione.contains("AVX"), "{descrizione}");
                }
                altro => panic!("atteso Crash, ottenuto {altro:?}"),
            }
        }

        #[test]
        fn timeout_uccide_il_figlio() {
            let inizio = Instant::now();
            let esito = esegui_comando_sonda(
                sh("echo in-attesa >&2; exec sleep 30"),
                Duration::from_millis(300),
            );
            assert!(matches!(esito, EsitoSonda::Timeout { .. }), "{esito:?}");
            assert!(
                inizio.elapsed() < Duration::from_secs(10),
                "il figlio deve essere stato ucciso, non atteso"
            );
        }

        #[test]
        fn avvio_impossibile_e_errore_pulito() {
            let cmd = Command::new("/percorso/che/non/esiste/pap-sonda");
            let esito = esegui_comando_sonda(cmd, TIMEOUT_TEST);
            assert!(matches!(esito, EsitoSonda::ErrorePulito { .. }), "{esito:?}");
        }

        #[test]
        fn stderr_conserva_solo_la_coda() {
            // 10 000 'a' poi «FINE»: la coda da 4 KB deve contenere FINE e
            // non superare il limite.
            let esito = esegui_comando_sonda(
                sh("head -c 10000 /dev/zero | tr '\\0' a >&2; echo FINE >&2; exit 3"),
                TIMEOUT_TEST,
            );
            match esito {
                EsitoSonda::ErrorePulito { dettaglio, .. } => {
                    assert!(dettaglio.len() <= MAX_STDERR_BYTES);
                    assert!(dettaglio.contains("FINE"));
                }
                altro => panic!("atteso ErrorePulito, ottenuto {altro:?}"),
            }
        }
    }

    #[test]
    fn descrizioni_ntstatus_windows() {
        assert!(descrivi_ntstatus(0xC000_001D).contains("CPU"));
        assert!(descrivi_ntstatus(0xC000_0005).contains("memoria"));
        assert!(descrivi_ntstatus(0xC000_0409).contains("critico"));
        assert!(descrivi_ntstatus(0xC000_0135).contains("Visual C++"));
        assert!(descrivi_ntstatus(0xC000_0999).contains("0xC0000999"));
    }

    #[test]
    fn descrizioni_segnali_unix() {
        assert!(descrivi_segnale(4).contains("AVX"));
        assert!(descrivi_segnale(11).contains("SIGSEGV"));
        assert!(descrivi_segnale(SIGBUS).contains("SIGBUS"));
        assert!(descrivi_segnale(6).contains("SIGABRT"));
        assert!(descrivi_segnale(9).contains("memoria"));
        assert!(descrivi_segnale(31).contains("31"));
    }

    #[test]
    fn comando_reale_ha_flag_e_cartella_dati_senza_shell() {
        let cmd = comando_sonda(Path::new("/opt/pap/pap"), Path::new("/dati"));
        assert_eq!(cmd.get_program(), "/opt/pap/pap");
        let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, vec![FLAG_SONDA, FLAG_DIR_DATI, "/dati"]);
    }

    #[test]
    fn valore_argomento_trova_il_valore_successivo() {
        let args: Vec<String> = ["pap", FLAG_SONDA, FLAG_DIR_DATI, "/dati"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(valore_argomento(&args, FLAG_DIR_DATI), Some("/dati"));
        assert_eq!(valore_argomento(&args, "--assente"), None);
        let senza_valore: Vec<String> = vec![FLAG_DIR_DATI.to_string()];
        assert_eq!(valore_argomento(&senza_valore, FLAG_DIR_DATI), None);
    }

    #[test]
    fn sonda_cli_senza_cartella_dati_e_errore_pulito_json() {
        let mut out: Vec<u8> = Vec::new();
        let codice = esegui_sonda(&[FLAG_SONDA.to_string()], &mut out);
        assert_eq!(codice, CODICE_ERRORE_PULITO);
        let v = ultima_riga_json(&String::from_utf8(out).unwrap()).unwrap();
        assert_eq!(v["ok"], false);
        assert!(v["errore"].as_str().unwrap().contains("--dir-dati"));
    }

    #[test]
    fn sonda_cli_con_modello_assente_e_errore_pulito_json() {
        let dir = tempfile::tempdir().unwrap();
        let args: Vec<String> = vec![
            FLAG_SONDA.into(),
            FLAG_DIR_DATI.into(),
            dir.path().display().to_string(),
        ];
        let mut out: Vec<u8> = Vec::new();
        let codice = esegui_sonda(&args, &mut out);
        assert_eq!(codice, CODICE_ERRORE_PULITO);
        let v = ultima_riga_json(&String::from_utf8(out).unwrap()).unwrap();
        assert_eq!(v["ok"], false);
        assert!(v["errore"].as_str().unwrap().contains("Modello non scaricato"));
    }
}
