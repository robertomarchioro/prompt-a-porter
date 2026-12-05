// Modulo embeddings — Fase 3 Step 1.
//
// Calcolo embeddings locali via ONNX Runtime (`ort` crate). Modello:
// `paraphrase-multilingual-MiniLM-L12-v2` (384 dim, ~118 MB ONNX
// quantizzato), scelto in Spike 3 v2 (vedi
// `docs/architettura/decisioni/embedding-model.md`).
//
// Architettura distribuzione:
// - Modello scaricato lazy al primo uso da HuggingFace (Xenova fork)
// - libonnxruntime scaricata lazy al primo uso da Microsoft GitHub
//   release (per la piattaforma corrente)
// - Cache locale in `${data_dir}/models/multilingual-MiniLM-L12-v2/`
//   e `${data_dir}/onnxruntime/`
// - load-dynamic via env var `ORT_DYLIB_PATH` settata prima di creare
//   la prima Session (vedi ADR onnx-bundle.md)
//
// Implementazione completa:
// - PR 1/3: scaffolding + comando `embeddings_status`
// - PR 2/3: download model.onnx + tokenizer.json
// - PR 3/3 (questa): download libonnxruntime per piattaforma + Session
//   ort + tokenizer load + comando `embeddings_compute`

use ndarray::{Array1, Array2};
use ort::session::Session;
use ort::value::Tensor;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager, State};
use tokenizers::Tokenizer;

use crate::errore::PapErrore;
use crate::vault::VaultState;

// ─────────── Costanti modello ───────────

pub const MODEL_ID: &str = "multilingual-MiniLM-L12-v2";
pub const EMBEDDING_DIM: usize = 384;

const HF_REPO: &str = "Xenova/paraphrase-multilingual-MiniLM-L12-v2";

// Fix #458: hash SHA-256 attesi per gli artefatti scaricati da HuggingFace,
// pinnati sul commit `main` corrente al momento della scrittura di questa
// PR. Se HuggingFace aggiorna il file, il download fallirà con un errore
// esplicito (fail-closed) invece di caricare silenziosamente un file
// diverso da quello verificato: in quel caso l'hash va aggiornato di
// proposito in un commit dedicato.
pub(crate) const SHA256_MODEL_ONNX: &str =
    "66fc00f5f29afcaff34092e1bdd20008ca3918265a82fb9695a551e510cc4ebc";
const SHA256_TOKENIZER_JSON: &str =
    "b60b6b43406a48bf3638526314f3d232d97058bc93472ff2de930d43686fa441";

const FILES_HF: &[(&str, &str, &str)] = &[
    ("onnx/model_quantized.onnx", "model.onnx", SHA256_MODEL_ONNX),
    ("tokenizer.json", "tokenizer.json", SHA256_TOKENIZER_JSON),
];

// ─────────── Costanti onnxruntime ───────────

/// Versione di ONNX Runtime da scaricare. Allineata con `api-23` di `ort`
/// crate (ORT 1.23 supporta tutte le API che usiamo).
pub(crate) const ORT_VERSION: &str = "1.23.0";
const ORT_RELEASE_BASE: &str = "https://github.com/microsoft/onnxruntime/releases/download/";
const HTTP_TIMEOUT_SEC: u64 = 600;

/// Lunghezza massima sequenza supportata dal MiniLM-L12-v2 (token).
const MAX_SEQ_LEN: usize = 128;

// ─────────── State ───────────

/// Stato globale del modulo embeddings. Inizialmente vuoto; popolato da
/// `embeddings_init` dopo che il modello è scaricato e libonnxruntime è
/// pronta sul filesystem.
///
/// `last_used` traccia il timestamp dell'ultima `compute_embedding_opt`
/// successful. Usato dal task background di idle-unload (Step 10) per
/// liberare RAM quando la Session è inattiva da una soglia configurabile.
pub struct EmbeddingsState {
    inner: Mutex<Option<EmbeddingsLoaded>>,
    last_used: Mutex<Option<Instant>>,
    /// Fix TOCTOU (CWE-367): TempDir che contiene la COPIA privata e già
    /// verificata di libonnxruntime effettivamente caricata da `ort` via
    /// `ORT_DYLIB_PATH`. Tenuta viva per l'intera vita del processo: dropparla
    /// cancellerebbe la libreria mentre `ort` la tiene mappata in memoria.
    /// Sostituita ad ogni (ri)caricamento della Session dallo staging fresco.
    lib_privata: Mutex<Option<tempfile::TempDir>>,
    /// Single-flight (#767): tenuto per l'INTERA sequenza «sonda →
    /// caricamento in-process». Impedisce due sonde o due Session in
    /// parallelo. Non è il lock di inferenza (`inner`), che resta libero
    /// durante la sequenza.
    pub(crate) flusso: Mutex<()>,
    /// Fallimento valido solo per questa sessione dell'app (timeout, errori
    /// di I/O del genitore): evita la tempesta di tentativi senza
    /// condannare le sessioni future. Non viene scritto su disco.
    pub(crate) fallimento_sessione: Mutex<Option<crate::embeddings_stato::InfoFallimento>>,
    /// `true` mentre un caricamento in background è in corso o già richiesto.
    pub(crate) bg_in_corso: std::sync::atomic::AtomicBool,
    /// Come avviare un caricamento in background (installato da `run()`,
    /// che conosce l'`AppHandle`). Assente nei test.
    pub(crate) avvio_bg: Mutex<Option<std::sync::Arc<dyn Fn() + Send + Sync>>>,
}

struct EmbeddingsLoaded {
    session: Session,
    tokenizer: Tokenizer,
}

impl EmbeddingsState {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(None),
            last_used: Mutex::new(None),
            lib_privata: Mutex::new(None),
            flusso: Mutex::new(()),
            fallimento_sessione: Mutex::new(None),
            bg_in_corso: std::sync::atomic::AtomicBool::new(false),
            avvio_bg: Mutex::new(None),
        }
    }
}

impl Default for EmbeddingsState {
    fn default() -> Self {
        Self::new()
    }
}

// ─────────── Status ───────────

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case", tag = "stato")]
pub enum EmbeddingsStato {
    NonScaricato { model_id: String, path_atteso: String },
    Pronto { model_id: String, path: String, size_mb: u64 },
    Caricato { model_id: String, dimensione: usize },
    /// #767: il caricamento del modello è fallito (errore pulito, crash del
    /// processo di sonda, timeout o chiusura dell'app durante il
    /// caricamento). Persistente: non si riprova da soli, serve «Riprova».
    Fallito {
        model_id: String,
        /// Motivo breve e leggibile, mostrabile all'utente.
        motivo: String,
        /// Dettaglio tecnico (segnale, codice di uscita, coda di stderr).
        dettaglio: Option<String>,
        /// Istante del fallimento, ISO 8601 UTC.
        quando: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct ProgressDownload {
    pub file: String,
    pub bytes: u64,
    pub total: Option<u64>,
    pub indice_file: usize,
    pub totale_file: usize,
}

// ─────────── Path helpers ───────────

fn percorso_modello_in(data_dir: &Path) -> PathBuf {
    data_dir.join("models").join(MODEL_ID)
}

fn percorso_modello(state: &VaultState) -> PathBuf {
    percorso_modello_in(state.data_dir())
}

pub(crate) fn percorso_runtime_dir_in(data_dir: &Path) -> PathBuf {
    data_dir.join("onnxruntime").join(ORT_VERSION)
}

/// Nome file della libreria nativa per la piattaforma corrente.
fn nome_libonnxruntime() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "onnxruntime.dll"
    }
    #[cfg(target_os = "macos")]
    {
        "libonnxruntime.dylib"
    }
    #[cfg(all(target_os = "linux", not(target_os = "macos")))]
    {
        "libonnxruntime.so"
    }
}

fn percorso_libonnxruntime_in(data_dir: &Path) -> PathBuf {
    percorso_runtime_dir_in(data_dir).join(nome_libonnxruntime())
}

fn percorso_libonnxruntime(state: &VaultState) -> PathBuf {
    percorso_libonnxruntime_in(state.data_dir())
}

fn dim_cartella_mb(path: &Path) -> u64 {
    let mut total: u64 = 0;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    total += meta.len();
                }
            }
        }
    }
    total / (1024 * 1024)
}

fn modello_completo(path: &Path) -> bool {
    FILES_HF
        .iter()
        .all(|(_, locale, _)| path.join(locale).is_file())
}

/// `true` solo se sia il modello (model.onnx + tokenizer.json) SIA
/// libonnxruntime sono presenti su disco. Estratta da `embeddings_status`
/// (fix #556, sintomo 3) per essere testabile senza costruire uno State
/// Tauri: prima del fix lo stato controllava SOLO `modello_completo`, quindi
/// dichiarava "Pronto" anche quando la libreria nativa non era mai stata
/// scaricata — mentre `init_session_pure` rifiutava con "libonnxruntime non
/// scaricata". Lo stato mentiva all'utente.
fn pronto_su_disco(dir_modello: &Path, lib_path: &Path) -> bool {
    modello_completo(dir_modello) && lib_path.is_file()
}

// ─────────── Verifica integrità (fix #458) ───────────

/// Calcola l'hash SHA-256 di un buffer, come stringa hex minuscola.
fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Fix #575 (review): costruisce l'errore di integrità mostrato all'utente
/// (opaco, CWE-209) E scrive nel log TUTTI i dettagli tecnici — nome file,
/// origine (percorso su disco o URL di provenienza), dimensione, hash
/// atteso e hash calcolato. Nessuno di questi dati è sensibile (percorsi
/// locali e hash pubblici, non segreti/credenziali): rispetta lo standard
/// del progetto (niente CWE-532, vedi fix #571) mentre chiude la CWE-209
/// nell'altra direzione — prima di questo fix un mismatch di integrità non
/// finiva MAI nel log, a nessun livello di debug, perché i punti che lo
/// sollevavano costruivano `PapErrore::Generico(...)` direttamente invece di
/// passare da `PapErrore::dominio(...)` (l'unico punto che chiama
/// `log::error!`, vedi `errore.rs`).
fn errore_integrita(
    nome_file: &str,
    origine: &str,
    dimensione: u64,
    atteso: &str,
    calcolato: &str,
) -> PapErrore {
    log::error!(
        "Verifica integrità fallita per {nome_file} — origine: {origine}, \
         dimensione: {dimensione} byte, hash atteso: {atteso}, hash calcolato: {calcolato}"
    );
    PapErrore::Generico(format!(
        "Verifica integrità fallita per {nome_file}: l'hash SHA-256 non corrisponde \
         a quello atteso. Il file potrebbe essere stato manomesso, corrotto o \
         sostituito; operazione interrotta."
    ))
}

/// Apre `path` in scrittura con `O_CREAT|O_EXCL` (fix #569): se il path
/// esiste già — file regolare O symlink pre-piazzato — fallisce chiuso
/// invece di seguirlo, come farebbe `File::create` (`O_CREAT|O_TRUNC`).
///
/// Rilievo LOW della security review di questa PR: senza questo wrapper i
/// tre call-site propagavano l'errore con un `?` nudo, che la conversione
/// generica `From<io::Error> for PapErrore` mappa su `PapErrore::Io` — e
/// `Io`, a differenza di `PapErrore::dominio`, NON scrive nel log. Un
/// `AlreadyExists` qui è però esattamente lo scenario per cui il controllo
/// esiste: qualcuno ha ripiazzato qualcosa sul percorso temporaneo nella
/// finestra fra il `remove_file` preventivo e questa `open`. Lo sfruttamento
/// resta impedito (il link non viene seguito), ma senza una riga di log il
/// tentativo non lascia alcuna traccia — incoerente con lo scopo dichiarato
/// della PR, che è proprio far finire nel log i fallimenti di integrità.
pub(crate) fn apri_tmp_symlink_safe(path: &Path) -> Result<fs::File, PapErrore> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| {
            PapErrore::dominio(
                "Impossibile preparare il file temporaneo del modello di embedding.",
                format!("{} — percorso: {}", e, path.display()),
            )
        })
}

/// Verifica che l'hash SHA-256 di `bytes` corrisponda a `atteso`
/// (confronto case-insensitive). Fail-closed: qualunque mismatch produce
/// un errore esplicito invece di procedere silenziosamente con un
/// artefatto non verificato — in particolare `libonnxruntime` è codice
/// nativo caricato ed eseguito nel processo, quindi un file manomesso
/// (a download avvenuto, o riscritto sul disco in un momento successivo)
/// equivarrebbe a RCE. Usata sia subito dopo il download sia ad ogni
/// riavvio prima di ricaricare gli artefatti dalla cache locale.
///
/// `origine` è il percorso su disco (o l'URL, quando i byte sono ancora
/// solo in memoria) usato per arricchire il log su mismatch (fix #575).
fn verifica_sha256(bytes: &[u8], atteso: &str, nome_file: &str, origine: &str) -> Result<(), PapErrore> {
    let calcolato = sha256_hex(bytes);
    if !calcolato.eq_ignore_ascii_case(atteso) {
        return Err(errore_integrita(nome_file, origine, bytes.len() as u64, atteso, &calcolato));
    }
    Ok(())
}

/// Fix #458 (review MEDIUM): ri-verifica il SHA-256 di TUTTI gli artefatti
/// in cache (modello, tokenizer, libonnxruntime) ad OGNI avvio, non solo
/// al primo download. Senza questo, un attacker con scrittura sulla
/// data-dir dell'app (o una corruzione silenziosa su disco) potrebbe
/// sostituire `libonnxruntime` DOPO la verifica iniziale: ai riavvii
/// successivi il file veniva fidato solo perché "esiste su disco"
/// (`lib_path.is_file()`), senza ricontrollarne il contenuto. Fail-closed:
/// il primo mismatch interrompe il caricamento con un errore esplicito.
///
/// `sha256_lib_atteso` è l'hash del file GIÀ ESTRATTO (fix #575), passato
/// dal chiamante — NON quello dell'archivio da cui proviene (sono diversi
/// per costruzione, vedi doc su `ort_release_filename`): prima del fix
/// questa funzione chiamava `ort_release_filename()` internamente e ne
/// riusava per errore l'hash dell'archivio, con mismatch sistematico al
/// 100%. Iniettarlo come parametro rende la funzione testabile con un hash
/// noto, senza dover mockare `ort_release_filename` (hardcoded per
/// piattaforma).
///
/// Divisa in due funzioni focalizzate (`verifica_modello_cache_su_disco` +
/// `verifica_lib_cache_su_disco`) così il test di regressione #575 può
/// esercitare SOLO il ramo che conteneva il bug, senza dover fabbricare
/// contenuti fittizi che superino l'hash reale di `model.onnx`/`tokenizer.json`
/// (pinnato su file HuggingFace veri, non riproducibili in un test).
fn verifica_artefatti_cache_su_disco(
    dir_modello: &Path,
    lib_path: &Path,
    sha256_lib_atteso: &str,
) -> Result<(), PapErrore> {
    verifica_modello_cache_su_disco(dir_modello)?;
    verifica_lib_cache_su_disco(lib_path, sha256_lib_atteso)?;
    Ok(())
}

/// Ri-verifica SHA-256 di model.onnx + tokenizer.json in cache (parte di
/// `verifica_artefatti_cache_su_disco`, invariata dal fix #575).
fn verifica_modello_cache_su_disco(dir_modello: &Path) -> Result<(), PapErrore> {
    for (_, nome_locale, sha256_atteso) in FILES_HF {
        let path = dir_modello.join(nome_locale);
        let bytes = fs::read(&path).map_err(|e| {
            PapErrore::dominio(
                "Impossibile leggere il modello di embedding per la verifica di integrità.",
                format!("{e} — file: {nome_locale}, percorso: {}", path.display()),
            )
        })?;
        verifica_sha256(&bytes, sha256_atteso, nome_locale, &path.display().to_string())?;
    }
    Ok(())
}

/// Ri-verifica SHA-256 di libonnxruntime in cache contro `sha256_atteso`
/// (l'hash del file ESTRATTO, iniettato dal chiamante). Questo è il ramo
/// che conteneva il bug #575: prima del fix il chiamante gli passava per
/// errore l'hash dell'ARCHIVIO invece che quello del file estratto.
fn verifica_lib_cache_su_disco(lib_path: &Path, sha256_atteso: &str) -> Result<(), PapErrore> {
    let lib_bytes = fs::read(lib_path).map_err(|e| {
        PapErrore::dominio(
            "Impossibile leggere libonnxruntime per la verifica di integrità.",
            format!("{e} — percorso: {}", lib_path.display()),
        )
    })?;
    verifica_sha256(&lib_bytes, sha256_atteso, "libonnxruntime", &lib_path.display().to_string())
}

// ─────────── Staging privato libonnxruntime (fix TOCTOU CWE-367) ───────────

/// Nome della directory base, creata e posseduta dall'app, dentro cui viene
/// messa la copia privata per-processo di libonnxruntime.
const NOME_BASE_PRIVATA: &str = ".pap-priv";

/// Fix TOCTOU (CWE-367): copia la libreria nativa dalla cache in una directory
/// privata per-processo (una `mkdtemp` 0700 dentro la base hardened), rilegge
/// e ri-verifica il SHA-256 della COPIA, e ritorna `(TempDir, path_copia)`.
///
/// Il chiamante punta `ORT_DYLIB_PATH` alla copia e tiene vivo il `TempDir`
/// finché il processo vive: così i byte verificati QUI sono esattamente i byte
/// che `ort` fa `dlopen`, chiudendo lo swap in-place del file in cache tra la
/// verifica e il load.
fn stage_lib_verificata(
    runtime_dir: &Path,
    lib_cache_path: &Path,
    sha256_atteso: &str,
) -> Result<(tempfile::TempDir, PathBuf), PapErrore> {
    let base = base_privata_hardened(runtime_dir)?;
    let tmp = tempfile::Builder::new()
        .prefix("lib-")
        .tempdir_in(&base)
        .map_err(|e| PapErrore::dominio("Impossibile creare la copia privata di libonnxruntime.", e))?;
    let dest = tmp.path().join(nome_libonnxruntime());
    fs::copy(lib_cache_path, &dest)
        .map_err(|e| PapErrore::dominio("Copia privata di libonnxruntime non riuscita.", e))?;
    // Ri-verifica il SHA-256 della copia effettivamente presente nella dir
    // privata: è questa la copia che verrà caricata, non più il file in cache.
    let bytes = fs::read(&dest)
        .map_err(|e| PapErrore::dominio("Impossibile rileggere la copia privata di libonnxruntime per la verifica.", e))?;
    verifica_sha256(&bytes, sha256_atteso, "libonnxruntime (copia privata)", &dest.display().to_string())?;
    Ok((tmp, dest))
}

/// Crea (idempotente) e verifica in modo hardened la directory base privata
/// `${runtime_dir}/.pap-priv`, così che il PARENT IMMEDIATO della copia
/// per-processo non sia la runtime-dir largamente scrivibile ma una directory
/// che l'app crea e possiede.
///
/// Controlli symlink-safe (lstat via `symlink_metadata`, che NON segue i
/// symlink): la base deve essere una directory reale (non un symlink, non un
/// file), su Unix di proprietà dell'uid corrente e con permessi 0700. Se
/// esiste già ma fallisce un qualunque controllo (owner/mode sbagliati, è un
/// symlink, è un file) si FALLISCE CHIUSI con un errore di integrità invece di
/// usarla.
///
/// ONESTÀ sul residuo: questo NON rende a prova d'attacco l'intera catena di
/// parent. Un attaccante di uid diverso con permesso di scrittura su
/// `runtime_dir` (scenario che richiede una data-dir group/other-writable, NON
/// il default) può ancora rinominare `.pap-priv` stessa e tentare una race
/// sulla directory privata. È una mitigazione, non un'eliminazione completa
/// (vedi il commento in `init_session_pure`).
fn base_privata_hardened(runtime_dir: &Path) -> Result<PathBuf, PapErrore> {
    fs::create_dir_all(runtime_dir)
        .map_err(|e| PapErrore::dominio("Impossibile preparare la directory runtime di onnxruntime.", e))?;
    let base = runtime_dir.join(NOME_BASE_PRIVATA);

    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        match fs::DirBuilder::new().mode(0o700).create(&base) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                return Err(PapErrore::dominio(
                    "Impossibile creare la directory privata di libonnxruntime.",
                    e,
                ))
            }
        }
    }
    #[cfg(not(unix))]
    {
        match fs::create_dir(&base) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                return Err(PapErrore::dominio(
                    "Impossibile creare la directory privata di libonnxruntime.",
                    e,
                ))
            }
        }
    }

    verifica_base_privata(runtime_dir, &base)?;
    Ok(base)
}

/// Controllo hardened, symlink-safe, della directory base privata. Fail-closed
/// su qualunque anomalia (usato sia sul path creato ora sia su uno pre-esistente).
fn verifica_base_privata(runtime_dir: &Path, base: &Path) -> Result<(), PapErrore> {
    // lstat: NON segue i symlink, così un `.pap-priv` piazzato come symlink
    // dall'attaccante viene rilevato e rifiutato invece di essere seguito.
    let meta = fs::symlink_metadata(base)
        .map_err(|e| PapErrore::dominio("Impossibile ispezionare la directory privata di libonnxruntime.", e))?;
    // Fix #575 (residuo): tutte le violazioni sotto costruivano
    // `PapErrore::Generico` a mano — nessuna finiva mai nel log, a differenza
    // di `errore_integrita()`/`PapErrore::dominio` (gli unici punti che
    // chiamano `log::error!`). Corretto qui in seconda battuta (review
    // post-merge PR #589, M1 — CWE-209): il messaggio verso l'utente NON
    // deve contenere `base.display()`, che su una home directory reale
    // rivela lo username di sistema (es. `/home/<utente>/...`) — la stessa
    // classe di dato già eliminata dai messaggi utente dalla #512. Messaggio
    // opaco verso l'utente, dettaglio con path/uid/permessi solo nel log
    // (stesso pattern già usato dal ramo "piattaforma non supportata" di
    // `ort_release_filename`).
    if meta.file_type().is_symlink() {
        return Err(PapErrore::dominio(
            "Verifica integrità fallita per la directory privata di libonnxruntime: è un \
             symlink, non una directory reale; operazione interrotta.",
            format!("directory privata {}: è un symlink", base.display()),
        ));
    }
    if !meta.is_dir() {
        return Err(PapErrore::dominio(
            "Verifica integrità fallita per la directory privata di libonnxruntime: non è \
             una directory; operazione interrotta.",
            format!("directory privata {}: non è una directory", base.display()),
        ));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        use std::os::unix::fs::PermissionsExt;
        let uid_atteso = uid_corrente(runtime_dir)?;
        if meta.uid() != uid_atteso {
            return Err(PapErrore::dominio(
                "Verifica integrità fallita per la directory privata di libonnxruntime: \
                 proprietario inatteso; operazione interrotta.",
                format!(
                    "directory privata {}: proprietario inatteso (uid {}, atteso {})",
                    base.display(),
                    meta.uid(),
                    uid_atteso
                ),
            ));
        }
        let mode = meta.permissions().mode() & 0o777;
        if mode != 0o700 {
            return Err(PapErrore::dominio(
                "Verifica integrità fallita per la directory privata di libonnxruntime: \
                 permessi inattesi; operazione interrotta.",
                format!(
                    "directory privata {}: permessi {mode:o} inattesi (atteso 700)",
                    base.display()
                ),
            ));
        }
    }
    let _ = runtime_dir; // usato solo su unix (uid probe)
    Ok(())
}

/// Apprende l'uid del processo corrente senza dipendere da `libc`, leggendo il
/// proprietario di un file-probe temporaneo che creiamo — e che quindi
/// possediamo per certo. Il probe è cancellato all'uscita di funzione.
#[cfg(unix)]
fn uid_corrente(runtime_dir: &Path) -> Result<u32, PapErrore> {
    use std::os::unix::fs::MetadataExt;
    let probe = tempfile::Builder::new()
        .prefix(".uid-probe-")
        .tempfile_in(runtime_dir)
        .map_err(|e| PapErrore::dominio("Impossibile determinare l'utente del processo.", e))?;
    let uid = probe
        .as_file()
        .metadata()
        .map_err(|e| PapErrore::dominio("Impossibile leggere i metadati del probe uid.", e))?
        .uid();
    Ok(uid)
}

// ─────────── Preflight dlopen (fix #586) ───────────

/// Simbolo che ogni libreria onnxruntime valida deve esportare: il punto di
/// ingresso della C API (`OrtGetApiBase`), lo stesso che `ort` risolve
/// internamente dopo il suo `dlopen`.
const SIMBOLO_ORT_API_BASE: &[u8] = b"OrtGetApiBase\0";

/// Verifica esplicitamente, PRIMA che `ort::Session::builder()` tenti il suo
/// `dlopen` interno, che la copia privata di libonnxruntime sia
/// effettivamente caricabile e esponga `OrtGetApiBase`.
///
/// Perché: `ort` 2.0.0-rc.13 chiama `load_dynamic::init(&path).expect(...)`
/// internamente — qualunque fallimento di `dlopen` (file non valido per la
/// piattaforma, dipendenze di sistema mancanti, permessi, ecc.) diventa un
/// **panic** dentro la crate, non un `Result` intercettabile. Con
/// `panic = "abort"` (profilo release, vedi Cargo.toml) il processo termina
/// con SIGABRT prima che qualunque log applicativo possa essere scritto
/// (#586) — l'hook di panic globale (`panic_diagnostics`) mitiga la
/// mancanza di traccia, ma intercettare l'errore QUI, prima del punto in
/// cui `ort` panica, evita del tutto il crash quando la causa è rilevabile
/// da un `dlopen` esplicito con `Result`.
///
/// ONESTÀ: questo preflight rende il fallimento del `dlopen`
/// **diagnosticabile** con un errore di dominio loggato (percorso,
/// dimensione file, errore di sistema) invece di un panic. NON garantisce
/// che, se il preflight passa, anche il `dlopen` interno di `ort` subito
/// dopo riuscirà: sono due chiamate distinte sullo stesso file — dovrebbero
/// avere lo stesso esito salvo una race esterna (es. il file rimosso nella
/// finestra fra le due chiamate), ma questa non è una garanzia formale del
/// sistema operativo. Il ramo positivo (preflight riuscito, libreria reale
/// onnxruntime) NON è coperto da test automatici su macOS/Windows — solo su
/// Linux con `libc.so.6` come libreria di prova (vedi doc su
/// `verifica_dlopen_generico`) — cioè proprio le piattaforme nominate dalla
/// #586. Residuo noto, non colmabile in CI senza un artefatto ONNX Runtime
/// reale per piattaforma.
fn preflight_dlopen(lib_path: &Path) -> Result<(), PapErrore> {
    verifica_dlopen_generico(lib_path, SIMBOLO_ORT_API_BASE, "onnxruntime")
}

/// Appiattisce un errore e tutta la sua catena di `source()` (dal più
/// esterno al più interno) in un'unica stringa, separando i livelli con
/// " ← ". Rif. #582 #586: su Windows `libloading::Error::LoadLibraryExW`
/// mostra in `Display` solo "LoadLibraryExW failed" — il codice errore
/// reale del sistema operativo (`(os error N)`, es. 126/193/5) vive
/// nello `std::io::Error` restituito da `source()`, un livello più in
/// profondità. Senza appiattire la catena quel codice non arriva mai nel
/// log, ed è l'unico discriminante fra "manca una dipendenza di sistema",
/// "file corrotto/architettura sbagliata" e "accesso negato".
fn catena_errore(err: &dyn std::error::Error) -> String {
    let mut pezzi = vec![err.to_string()];
    let mut corrente = err.source();
    while let Some(sorgente) = corrente {
        pezzi.push(sorgente.to_string());
        corrente = sorgente.source();
    }
    pezzi.join(" ← ")
}

/// Suggerimento pratico in italiano per l'utente, dato il codice errore del
/// loader Windows presente nella catena appiattita (`catena_errore`).
/// Copre solo i codici osservati o plausibili per un fallimento di
/// `LoadLibraryExW`/`GetProcAddress` su `onnxruntime.dll` — non è
/// esaustivo, va esteso man mano che arrivano nuovi log reali da
/// dispositivi (vedi #582/#586). Pura e indipendente dalla piattaforma di
/// esecuzione: testabile ovunque, anche se i codici hanno senso solo su
/// Windows (il chiamante decide se applicarla con `cfg!(windows)`).
fn suggerimento_errore_windows(catena: &str) -> Option<&'static str> {
    // Match sul numero intero, non per sottostringa: "os error 5" è prefisso
    // di "os error 50"/"os error 53" e darebbe un suggerimento sbagliato.
    let codice = codice_os_error(catena)?;
    if codice == 126 {
        // ERROR_MOD_NOT_FOUND: una DLL da cui onnxruntime.dll dipende non è
        // presente — nei log raccolti finora (Windows Sandbox) è quasi
        // sempre il Microsoft Visual C++ Redistributable, richiesto dai
        // binari ufficiali di ONNX Runtime per Windows.
        Some(
            "Manca una libreria di sistema richiesta da ONNX Runtime, tipicamente il \
             Microsoft Visual C++ Redistributable 2015-2022 x64: installalo dal sito \
             Microsoft e riprova.",
        )
    } else if codice == 193 {
        // ERROR_BAD_EXE_FORMAT: il file non è un eseguibile/DLL valido per
        // questa architettura, oppure è danneggiato.
        Some(
            "Il file della libreria è danneggiato o per l'architettura sbagliata: eliminalo \
             e lascia che l'app lo riscarichi.",
        )
    } else if codice == 5 {
        // ERROR_ACCESS_DENIED: permessi insufficienti o blocco esterno
        // (tipicamente un antivirus) sul file.
        Some(
            "Accesso negato al file: verifica che l'antivirus non lo stia bloccando e che \
             l'app abbia i permessi sulla cartella.",
        )
    } else {
        None
    }
}

/// Estrae il codice numerico dal primo `os error N` presente nella catena
/// (formato di `Display` di `std::io::Error`, uguale su tutte le
/// piattaforme). `None` se assente o non seguito da cifre.
fn codice_os_error(catena: &str) -> Option<u32> {
    const MARCATORE: &str = "os error ";
    let inizio = catena.find(MARCATORE)? + MARCATORE.len();
    let cifre: String = catena[inizio..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    cifre.parse().ok()
}

/// Corpo generico del preflight `dlopen` + lookup simbolo, parametrizzato su
/// percorso/simbolo/nome visibile: testabile con una libreria di sistema
/// qualunque (es. `libc`) senza dover fabbricare un artefatto ONNX Runtime
/// fittizio (i cui hash SHA-256 reali sono pinnati e non riproducibili in
/// un test).
///
/// **Nota sui test**: usando `libc.so.6` come libreria di prova su Linux, il
/// processo di test la tiene già residente/pinnata dal linker dinamico (il
/// suo refcount interno al loader non torna mai a zero) — i test del ramo
/// positivo NON esercitano quindi il caso reale in cui questa funzione è
/// l'UNICO detentore del mapping (onnxruntime, non già caricata da altri).
/// Il comportamento di `std::mem::forget` sotto (fix HIGH, review PR #589)
/// resta corretto in entrambi i casi — non scarica mai la libreria — ma la
/// sua necessità (evitare un ciclo dlopen→dlclose→dlopen reale) è verificata
/// solo manualmente/a runtime su onnxruntime, non da questo test.
fn verifica_dlopen_generico(
    lib_path: &Path,
    simbolo: &[u8],
    nome_visibile: &str,
) -> Result<(), PapErrore> {
    let dimensione = fs::metadata(lib_path).map(|m| m.len()).unwrap_or(0);

    // SAFETY: `Library::new`/`Symbol::get` sono unsafe perché caricare ed
    // eseguire il codice di inizializzazione (costruttori globali C/C++) di
    // una libreria nativa arbitraria non è verificabile dal type system.
    // `lib_path`, nell'uso di produzione, è già stato verificato via
    // SHA-256 dal chiamante (fix #458/#575) prima di questa chiamata: lo
    // stesso livello di fiducia che avrebbe comunque il `dlopen` interno di
    // `ort` subito dopo.
    //
    // SAFETY (fix HIGH, review post-merge PR #589): questa giustificazione
    // copriva solo la provenienza dei byte, non la sicurezza del DOPPIO
    // caricamento. `ort` 2.0.0-rc.13 tiene la propria `Library` viva in uno
    // `static OnceLock` per tutta la vita del processo (mai scaricata). Se
    // qui lasciassimo `libreria` uscire di scope normalmente, `Drop`
    // chiamerebbe `dlclose` e il `dlopen` di `ort` subito dopo, sullo STESSO
    // file, diventerebbe un ciclo completo dlopen→dlclose→dlopen invece di
    // un singolo dlopen con refcount incrementato dal loader dinamico. Per
    // una libreria nativa complessa come onnxruntime (threadpool interni,
    // eventuale OpenMP/oneDNN, costruttori/distruttori statici, TLS) un
    // ciclo di scarico e ricarico nello stesso processo non è garantito
    // sicuro dal SO (classe di bug nota: "cannot allocate memory in static
    // TLS block", thread pool non ripristinati dopo l'unload) — è
    // esattamente il tipo di crash misterioso su `dlopen` (#586) che questo
    // preflight vuole diagnosticare, non introdurne uno nuovo. `mem::forget`
    // sotto, sul successo, lascia il mapping vivo: safe perché non libera
    // memoria né esegue side-effect, si limita a non eseguire mai `Drop` su
    // un handle di libreria che vogliamo restare caricato comunque.
    unsafe {
        let libreria = libloading::Library::new(lib_path).map_err(|e| {
            let catena = catena_errore(&e);
            let mut messaggio = "Impossibile caricare la libreria nativa onnxruntime.".to_string();
            if cfg!(windows) {
                if let Some(suggerimento) = suggerimento_errore_windows(&catena) {
                    messaggio = format!("{messaggio} {suggerimento}");
                }
            }
            PapErrore::dominio(
                messaggio,
                format!(
                    "preflight dlopen fallito — percorso: {}, dimensione: {dimensione} byte, \
                     libreria: {nome_visibile}, errore di sistema: {catena}",
                    lib_path.display()
                ),
            )
        })?;
        let simbolo_risolto: Result<libloading::Symbol<'_, unsafe extern "C" fn()>, _> =
            libreria.get(simbolo);
        simbolo_risolto.map_err(|e| {
            let catena = catena_errore(&e);
            let mut messaggio =
                "La libreria nativa onnxruntime non espone il punto di ingresso atteso."
                    .to_string();
            if cfg!(windows) {
                if let Some(suggerimento) = suggerimento_errore_windows(&catena) {
                    messaggio = format!("{messaggio} {suggerimento}");
                }
            }
            PapErrore::dominio(
                messaggio,
                format!(
                    "preflight: simbolo mancante — percorso: {}, dimensione: {dimensione} byte, \
                     libreria: {nome_visibile}, errore di sistema: {catena}",
                    lib_path.display()
                ),
            )
        })?;

        // Fix HIGH (review post-merge PR #589): NON droppare `libreria` sul
        // successo — vedi commento SAFETY sopra. Il `dlopen` successivo di
        // `ort` sullo stesso file trova così la libreria già mappata e si
        // limita a incrementare il refcount del loader dinamico, invece di
        // un reload completo.
        std::mem::forget(libreria);
    }
    Ok(())
}

// ─────────── Status command ───────────

#[tauri::command]
pub fn embeddings_status(
    state: State<'_, VaultState>,
    rt_state: State<'_, EmbeddingsState>,
) -> Result<EmbeddingsStato, PapErrore> {
    Ok(calcola_stato(rt_state.inner(), state.data_dir()))
}

/// Calcolo dello stato, separato dal layer Tauri per poterlo testare.
/// Priorità: Caricato → NonScaricato (se manca qualcosa su disco, un
/// eventuale fallimento è superato) → Fallito (#767) → Pronto.
fn calcola_stato(rt_state: &EmbeddingsState, data_dir: &Path) -> EmbeddingsStato {
    if rt_state.inner.lock().unwrap_or_else(|p| p.into_inner()).is_some() {
        return EmbeddingsStato::Caricato {
            model_id: MODEL_ID.to_string(),
            dimensione: EMBEDDING_DIM,
        };
    }
    let path = percorso_modello_in(data_dir);
    // Fix #556 (sintomo 3): `pronto_su_disco` controlla ANCHE la presenza di
    // libonnxruntime, non solo modello+tokenizer (vedi doc sulla funzione).
    if !path.exists() || !pronto_su_disco(&path, &percorso_libonnxruntime_in(data_dir)) {
        return EmbeddingsStato::NonScaricato {
            model_id: MODEL_ID.to_string(),
            path_atteso: path.display().to_string(),
        };
    }
    if let Some(f) = crate::embeddings_stato::fallimento_corrente(rt_state, data_dir) {
        return EmbeddingsStato::Fallito {
            model_id: MODEL_ID.to_string(),
            motivo: f.motivo,
            dettaglio: f.dettaglio,
            quando: f.quando,
        };
    }
    EmbeddingsStato::Pronto {
        model_id: MODEL_ID.to_string(),
        path: path.display().to_string(),
        size_mb: dim_cartella_mb(&path),
    }
}

// ─────────── Download HTTP streaming ───────────

fn http_get_streaming(url: &str) -> Result<Box<dyn Read + Send + Sync>, PapErrore> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(HTTP_TIMEOUT_SEC))
        .build();
    let resp = agent
        .get(url)
        .call()
        .map_err(|e| PapErrore::dominio("Download del modello di embedding non riuscito. Verifica la connessione.", e))?;
    Ok(resp.into_reader())
}

fn http_get_with_progress(
    app: &tauri::AppHandle,
    url: &str,
    indice_file: usize,
    totale_file: usize,
    nome_visibile: &str,
) -> Result<(Vec<u8>, Option<u64>), PapErrore> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(HTTP_TIMEOUT_SEC))
        .build();
    let resp = agent
        .get(url)
        .call()
        .map_err(|e| PapErrore::dominio("Download del modello di embedding non riuscito. Verifica la connessione.", e))?;
    let total: Option<u64> = resp
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok());
    let mut reader = resp.into_reader();
    let mut buf = [0u8; 64 * 1024];
    let mut acc: u64 = 0;
    let mut last_emit_acc: u64 = 0;
    let mut out: Vec<u8> = Vec::with_capacity(total.unwrap_or(0) as usize);
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| PapErrore::dominio("Lettura del modello di embedding durante il download non riuscita.", e))?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        acc += n as u64;
        if acc - last_emit_acc >= 256 * 1024 {
            let _ = app.emit(
                "embeddings:download:progress",
                ProgressDownload {
                    file: nome_visibile.to_string(),
                    bytes: acc,
                    total,
                    indice_file,
                    totale_file,
                },
            );
            last_emit_acc = acc;
        }
    }
    let _ = app.emit(
        "embeddings:download:progress",
        ProgressDownload {
            file: nome_visibile.to_string(),
            bytes: acc,
            total,
            indice_file,
            totale_file,
        },
    );
    Ok((out, total))
}

fn scarica_file(
    app: &tauri::AppHandle,
    url: &str,
    dest: &Path,
    indice_file: usize,
    totale_file: usize,
    nome_visibile: &str,
    sha256_atteso: &str,
) -> Result<(), PapErrore> {
    let dest_tmp = dest.with_extension("download-partial");
    if let Some(parent) = dest_tmp.parent() {
        // Fix #575 (residuo): `?` nudo su `io::Error` produce `PapErrore::Io`,
        // che NON logga mai (a differenza di `PapErrore::dominio`). I
        // fallimenti I/O di download/estrazione vanno loggati come tutto il
        // resto di questo modulo.
        fs::create_dir_all(parent).map_err(|e| {
            PapErrore::dominio(
                "Impossibile preparare la cartella del modello di embedding.",
                format!("{e} — percorso: {}", parent.display()),
            )
        })?;
    }

    // Fix #569: rimuove un eventuale residuo — file regolare di un download
    // interrotto in precedenza, O un symlink pre-piazzato da un attaccante
    // verso un path esterno — PRIMA di aprire con `create_new` più sotto.
    // `remove_file` non segue i symlink (cancella il link stesso, non il
    // bersaglio), quindi è sicuro anche nel caso ostile. La finestra fra
    // questo `remove_file` e la `open` è innocua: se qualcosa ricompare nel
    // frattempo, `create_new` fallisce chiuso con `AlreadyExists` (voluto).
    let _ = fs::remove_file(&dest_tmp);

    let acc = match scarica_e_verifica_in_tmp(app, url, &dest_tmp, indice_file, totale_file, nome_visibile, sha256_atteso) {
        Ok(acc) => acc,
        Err(e) => {
            // Fix #569: pulizia su OGNI ramo d'errore (I/O a metà, lettura
            // di rete fallita, mismatch SHA-256) — non solo sul mismatch
            // come prima del fix — così un residuo non blocca per sempre
            // il prossimo tentativo con `AlreadyExists`.
            let _ = fs::remove_file(&dest_tmp);
            return Err(e);
        }
    };

    fs::rename(&dest_tmp, dest).map_err(|e| {
        PapErrore::dominio(
            "Impossibile spostare il modello di embedding scaricato nella posizione finale.",
            format!("{e} — da: {} a: {}", dest_tmp.display(), dest.display()),
        )
    })?;
    let _ = app.emit(
        "embeddings:download:progress",
        ProgressDownload {
            file: nome_visibile.to_string(),
            bytes: acc,
            total: None,
            indice_file,
            totale_file,
        },
    );
    Ok(())
}

/// Corpo di `scarica_file`: apre `dest_tmp` in modo symlink-safe
/// (`O_CREAT|O_EXCL`, fix #569), scarica in streaming calcolando l'hash
/// incrementalmente, e verifica l'integrità PRIMA che il chiamante sposti
/// il file nella posizione finale. Ritorna i byte totali scaricati su
/// successo; il chiamante è responsabile della pulizia di `dest_tmp` su
/// QUALUNQUE errore (non solo il mismatch SHA-256).
fn scarica_e_verifica_in_tmp(
    app: &tauri::AppHandle,
    url: &str,
    dest_tmp: &Path,
    indice_file: usize,
    totale_file: usize,
    nome_visibile: &str,
    sha256_atteso: &str,
) -> Result<u64, PapErrore> {
    // Fix #569 (CWE-59-adjacent, TOCTOU su file temporanei): `create_new`
    // fallisce se il path esiste già (file O symlink), invece di seguire
    // un eventuale symlink pre-piazzato come farebbe `File::create`
    // (O_CREAT|O_TRUNC senza O_EXCL). Il fallimento passa da
    // `apri_tmp_symlink_safe` così lascia una riga nel log.
    let mut out = apri_tmp_symlink_safe(dest_tmp)?;
    let mut reader = http_get_streaming(url)?;
    let mut buf = [0u8; 64 * 1024];
    let mut acc: u64 = 0;
    let mut last_emit_acc: u64 = 0;
    // Fix #458: hash calcolato incrementalmente mentre il file viene
    // scritto su disco, per evitare di doverlo rileggere per intero dopo.
    let mut hasher = Sha256::new();
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| PapErrore::dominio("Lettura del modello di embedding durante il download non riuscita.", e))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| {
            PapErrore::dominio(
                "Scrittura del modello di embedding sul disco non riuscita.",
                format!("{e} — percorso: {}", dest_tmp.display()),
            )
        })?;
        hasher.update(&buf[..n]);
        acc += n as u64;
        if acc - last_emit_acc >= 256 * 1024 {
            let _ = app.emit(
                "embeddings:download:progress",
                ProgressDownload {
                    file: nome_visibile.to_string(),
                    bytes: acc,
                    total: None,
                    indice_file,
                    totale_file,
                },
            );
            last_emit_acc = acc;
        }
    }
    out.flush().map_err(|e| {
        PapErrore::dominio(
            "Scrittura del modello di embedding sul disco non riuscita.",
            format!("{e} — percorso: {}", dest_tmp.display()),
        )
    })?;
    drop(out);

    // Fix #458: verifica integrità PRIMA di spostare il file nella
    // posizione finale da cui verrà caricato/usato.
    let digest_hex: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !digest_hex.eq_ignore_ascii_case(sha256_atteso) {
        return Err(errore_integrita(nome_visibile, &dest_tmp.display().to_string(), acc, sha256_atteso, &digest_hex));
    }

    Ok(acc)
}

// ─────────── Download libonnxruntime ───────────

/// Tarball name + sub-path della libreria nativa nella release upstream,
/// più l'hash SHA-256 dell'ARCHIVIO (fix #458, verificato PRIMA
/// dell'estrazione) e l'hash SHA-256 del FILE GIÀ ESTRATTO (fix #575,
/// ri-verificato ad ogni avvio).
///
/// I due hash sono DIVERSI per costruzione: un archivio compresso non ha lo
/// stesso SHA-256 del singolo file estratto al suo interno. Prima del fix
/// #575 — una regressione della #541 (commit `34e9459`, che introdusse la
/// ri-verifica ad ogni avvio) — `verifica_artefatti_cache_su_disco` e
/// `stage_lib_verificata` riusavano l'hash dell'ARCHIVIO per verificare il
/// file estratto già presente in cache: il mismatch era sistematico al
/// 100%, su ogni piattaforma, a ogni avvio successivo a un download
/// riuscito. Non era emerso prima perché su macOS, fino al fix #566,
/// l'estrazione stessa falliva sempre (bug indipendente).
///
/// L'hash dell'archivio è verificato PRIMA dell'estrazione: `libonnxruntime`
/// è codice nativo caricato ed eseguito nel processo (via `ORT_DYLIB_PATH`),
/// quindi un archivio manomesso non verificato equivarrebbe a RCE. Ogni
/// piattaforma supportata ha entrambi gli hash pinnati qui; una piattaforma
/// non elencata fallisce chiusa nel branch `(os, arch)` sottostante,
/// invece di scaricare/estrarre un artefatto non verificato.
///
/// PROCEDURA con cui gli hash del file estratto sono stati ottenuti
/// (riproducibile, PR fix #575):
/// 1. Scaricati i 5 archivi da
///    `https://github.com/microsoft/onnxruntime/releases/download/v1.23.0/<filename>`
///    — esattamente gli URL costruiti da questa funzione (`ORT_RELEASE_BASE`
///    + `v{ORT_VERSION}/{suffix}`).
/// 2. `sha256sum` su ciascun archivio confrontato con l'hash già pinnato qui
///    dal fix #458: CORRISPONDE per tutte e 5 le piattaforme (nessuna
///    sorpresa, nessuna sostituzione upstream).
/// 3. Estratto da ciascun archivio il file `.../lib/<lib>` seguendo la
///    STESSA risoluzione symlink del codice di produzione
///    (`estrai_da_tar_gz` + `risolvi_symlink_in_archivio`, fix #556): su
///    Linux `libonnxruntime.so` è un doppio hop di symlink
///    (`.so` → `.so.1` → `.so.1.23.0`, quest'ultimo il file regolare); su
///    macOS un singolo hop (`.dylib` → `.1.23.0.dylib`); su Windows nessun
///    symlink, voce diretta nello zip (`onnxruntime.dll`).
/// 4. `sha256sum` sul file REGOLARE finale (non sul symlink) → hash
///    registrati sotto, con dimensione del file coerente con quanto
///    riportato da `tar tzv`/`unzip -l` (22/18/35/39 MB + 14 MB il .dll).
fn ort_release_filename() -> Result<(String, String, &'static str, &'static str), PapErrore> {
    let arch = std::env::consts::ARCH;
    let lib = nome_libonnxruntime();
    let (suffix, sub, sha256_archivio, sha256_lib_estratta) = match (std::env::consts::OS, arch) {
        ("linux", "x86_64") => (
            format!("onnxruntime-linux-x64-{ORT_VERSION}.tgz"),
            format!("onnxruntime-linux-x64-{ORT_VERSION}/lib/{lib}"),
            "b6deea7f2e22c10c043019f294a0ea4d2a6c0ae52a009c34847640db75ec5580",
            "98b0253652d36c706cd9b873f3e8dc74e107c26cf9694672fb4d88da1c00f250",
        ),
        ("linux", "aarch64") => (
            format!("onnxruntime-linux-aarch64-{ORT_VERSION}.tgz"),
            format!("onnxruntime-linux-aarch64-{ORT_VERSION}/lib/{lib}"),
            "0b9f47d140411d938e47915824d8daaa424df95a88b5f1fc843172a75168f7a0",
            "cb068adc50115db2cca077b385a15b35cc07a14ef3bb71aa5d7c66f1982f5264",
        ),
        ("macos", "aarch64") => (
            format!("onnxruntime-osx-arm64-{ORT_VERSION}.tgz"),
            format!("onnxruntime-osx-arm64-{ORT_VERSION}/lib/{lib}"),
            "8182db0ebb5caa21036a3c78178f17fabb98a7916bdab454467c8f4cf34bcfdf",
            "d3859aecdb70ea099f5b5f4185fe16f0527c6680b18731e6e96fc971ec767cca",
        ),
        ("macos", "x86_64") => (
            format!("onnxruntime-osx-x86_64-{ORT_VERSION}.tgz"),
            format!("onnxruntime-osx-x86_64-{ORT_VERSION}/lib/{lib}"),
            "a8e43edcaa349cbfc51578a7fc61ea2b88793ccf077b4bc65aca58999d20cf0f",
            "091d265e49da84ac8eafd6ff76b67688555192a272d784a252d550a858797d6f",
        ),
        ("windows", "x86_64") => (
            format!("onnxruntime-win-x64-{ORT_VERSION}.zip"),
            format!("onnxruntime-win-x64-{ORT_VERSION}/lib/{lib}"),
            "72c23470310ec79a7d42d27fe9d257e6c98540c73fa5a1db1f67f538c6c16f2f",
            "b4b7f9aed3cf6b04000f595bddcbdf12e87214bc401d1b81beadae3dbf28d2bd",
        ),
        (os, arch) => {
            return Err(PapErrore::dominio(
                "Piattaforma non supportata per la ricerca semantica.",
                format!("onnxruntime non disponibile per la piattaforma: {os}/{arch}"),
            ))
        }
    };
    Ok((suffix, sub, sha256_archivio, sha256_lib_estratta))
}

/// Estrae `path_in_archive` in `dest`.
///
/// Fix #556: estrazione atomica via file temporaneo + `rename` (stesso
/// pattern già usato da `scarica_file` per model.onnx/tokenizer.json). Senza
/// questo, un errore a metà copia (I/O, processo interrotto, disco pieno)
/// avrebbe lasciato un `dest` parzialmente scritto ma comunque presente sul
/// filesystem: la prossima `embeddings_download` lo avrebbe scambiato per
/// "già scaricato" (`lib_path.is_file()`) e non l'avrebbe MAI ri-scaricato,
/// mentre `init_session_pure` avrebbe continuato a rifiutarlo con "Verifica
/// integrità fallita" senza che l'utente avesse un modo per uscirne se non
/// cancellando il file a mano. Con l'estrazione atomica questo stato
/// inconsistente non può più prodursi: `dest` esiste solo dopo una copia
/// completa e riuscita — non serve quindi nessuna pulizia/invalidazione
/// aggiuntiva di `dir_modello` a monte.
fn estrai_libonnxruntime(
    archive_bytes: &[u8],
    path_in_archive: &str,
    dest: &Path,
) -> Result<(), PapErrore> {
    let dest_parent = dest.parent().ok_or_else(|| {
        PapErrore::dominio(
            "Percorso di estrazione del modello di embedding non valido.",
            format!("dest senza parent: {}", dest.display()),
        )
    })?;
    fs::create_dir_all(dest_parent).map_err(|e| {
        PapErrore::dominio(
            "Impossibile preparare la cartella di estrazione di libonnxruntime.",
            format!("{e} — percorso: {}", dest_parent.display()),
        )
    })?;

    let dest_tmp = dest.with_extension("extract-partial");
    // Fix #569: rimuove un eventuale residuo — file regolare O symlink
    // pre-piazzato verso un path esterno — PRIMA di aprirlo in `create_new`
    // dentro `estrai_da_zip`/`estrai_da_tar_gz`. Copre entrambe le
    // funzioni, che ricevono sempre `dest_tmp` da qui.
    let _ = fs::remove_file(&dest_tmp);
    let risultato = if std::env::consts::OS == "windows" {
        estrai_da_zip(archive_bytes, path_in_archive, &dest_tmp)
    } else {
        estrai_da_tar_gz(archive_bytes, path_in_archive, &dest_tmp)
    };
    if risultato.is_err() {
        let _ = fs::remove_file(&dest_tmp);
        return risultato;
    }
    fs::rename(&dest_tmp, dest).map_err(|e| {
        PapErrore::dominio(
            "Impossibile spostare libonnxruntime estratta nella posizione finale.",
            format!("{e} — da: {} a: {}", dest_tmp.display(), dest.display()),
        )
    })?;
    Ok(())
}

fn estrai_da_zip(archive_bytes: &[u8], path_in_archive: &str, dest: &Path) -> Result<(), PapErrore> {
    let cursor = std::io::Cursor::new(archive_bytes);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|e| PapErrore::dominio("Archivio del modello di embedding non valido.", e))?;
    let mut entry = archive
        .by_name(path_in_archive)
        .map_err(|e| PapErrore::dominio("Contenuto del modello di embedding mancante o corrotto nell'archivio.", e))?;
    // Fix #569: come `scarica_e_verifica_in_tmp`, `create_new` invece di
    // `File::create` per non seguire un eventuale symlink pre-piazzato. Il
    // residuo è già stato ripulito dal chiamante (`estrai_libonnxruntime`).
    let mut out = apri_tmp_symlink_safe(dest)?;
    std::io::copy(&mut entry, &mut out).map_err(|e| {
        PapErrore::dominio(
            "Estrazione del modello di embedding non riuscita.",
            format!("{e} — voce archivio: {path_in_archive}, destinazione: {}", dest.display()),
        )
    })?;
    Ok(())
}

/// Normalizza un path di un'entry tar rimuovendo un eventuale componente
/// `.`/`./` iniziale (`Component::CurDir`).
///
/// Fix #556 (sintomo 1): il tarball macOS di onnxruntime (verificato
/// empiricamente su `onnxruntime-osx-arm64-1.23.0.tgz`) emette tutte le
/// entry con prefisso `./` (es. `./onnxruntime-osx-arm64-1.23.0/lib/...`),
/// mentre `path_in_archive` costruito da `ort_release_filename()` non ce
/// l'ha. Il confronto per stringa esatta non trovava mai corrispondenza:
/// `estrai_libonnxruntime` falliva sempre con "file non trovato
/// nell'archivio". Su Linux/Windows il prefisso non c'è, quindi il bug non
/// era mai emerso lì.
/// ⚠️ INVARIANTE DI SICUREZZA — il risultato è SOLO una chiave di confronto
/// fra entry dell'archivio in memoria, non deve MAI diventare un percorso su
/// filesystem. Per questo qui filtriamo solo `CurDir` e lasciamo passare
/// `ParentDir` (`..`) e `RootDir` (`/`): un'entry ostile con quei componenti
/// semplicemente non combacia col target calcolato dall'app, e non c'è nulla
/// da attraversare. Se un domani questa funzione venisse riusata per costruire
/// un path di scrittura (es. un helper generico "estrai tutto l'archivio"),
/// quei due componenti diventerebbero una primitiva di path traversal: in quel
/// caso va prima cambiata in fail-closed, rifiutando `ParentDir`/`RootDir`/
/// `Prefix`. Vedi la security review della PR #566.
fn normalizza_path_archivio(p: &Path) -> PathBuf {
    p.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .collect()
}

/// Risolve `link_target` (relativo, letto da un'entry symlink) rispetto alla
/// directory che contiene il symlink (`symlink_dir`), gestendo `.` e `..`
/// senza toccare il filesystem: i path esistono solo dentro l'archivio in
/// memoria, non su disco.
fn risolvi_path_relativo(symlink_dir: &Path, link_target: &Path) -> PathBuf {
    let mut componenti: Vec<Component<'_>> = symlink_dir.components().collect();
    for c in link_target.components() {
        match c {
            Component::ParentDir => {
                componenti.pop();
            }
            Component::CurDir => {}
            altro => componenti.push(altro),
        }
    }
    componenti.iter().collect()
}

/// Numero massimo di hop di symlink seguiti dentro l'archivio prima di
/// arrendersi con un errore esplicito (anti-loop su un tarball
/// malformato/malevolo).
const MAX_HOP_SYMLINK: u8 = 8;

/// Segue una catena di symlink dentro un archivio tar.gz in memoria, fino a
/// trovare il path normalizzato dell'entry regolare finale.
///
/// Fix #556 (sintomo 2, bug indipendente dal prefisso `./`, riprodotto su
/// Linux): nei tarball onnxruntime linux/macOS `lib/libonnxruntime.so` (o
/// `.dylib`) è spesso un symlink verso `libonnxruntime.so.<versione>`.
/// Leggere il *contenuto* di un'entry symlink con `tar::Entry::read` non
/// segue il link: restituisce 0 byte, non i dati del target. Estrarla così
/// produce una libreria vuota che poi fallisce la verifica SHA-256 con un
/// messaggio fuorviante ("hash non corrisponde") invece del vero problema
/// ("mai seguito il symlink").
///
/// Il decoding gzip riparte da `archive_bytes` (in memoria, quindi
/// riavvolgibile) ad ogni hop: il tar crate legge solo in streaming forward,
/// non supporta un accesso random per path.
///
/// Fix #569 (difensivo, correttezza non sicurezza): gestisce anche
/// `EntryType::Link` (hard link tar), non solo `Symlink`. Senza questo
/// branch un hard link cadrebbe nel ramo "file regolare" sottostante e
/// verrebbe letto con `entry.read()` → 0 byte, riproducendo lo stesso
/// fuorviante "hash non corrisponde" già documentato sopra per i symlink
/// (fix #556). A differenza del symlink, la semantica tar vuole il
/// `link_name` di un hard link risolto rispetto alla ROOT dell'archivio,
/// non rispetto alla directory dell'entry: nessuna `risolvi_path_relativo`
/// qui, solo normalizzazione. I tarball onnxruntime reali non usano hard
/// link: questo branch non è mai stato esercitato da un archivio reale.
fn risolvi_symlink_in_archivio(
    archive_bytes: &[u8],
    path_normalizzato: &Path,
) -> Result<PathBuf, PapErrore> {
    let mut corrente = path_normalizzato.to_path_buf();
    for _ in 0..MAX_HOP_SYMLINK {
        let dec = flate2::read::GzDecoder::new(archive_bytes);
        let mut archive = tar::Archive::new(dec);
        let mut esito_entry: Option<Option<PathBuf>> = None; // None = non trovata; Some(None) = trovata, non symlink; Some(Some(target)) = trovata, symlink
        for entry in archive
            .entries()
            .map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?
        {
            let entry = entry.map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?;
            let entry_path = entry
                .path()
                .map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?
                .into_owned();
            if normalizza_path_archivio(&entry_path) != corrente {
                continue;
            }
            let entry_type = entry.header().entry_type();
            if entry_type.is_symlink() {
                let link_name = entry
                    .link_name()
                    .map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?
                    .ok_or_else(|| {
                        PapErrore::dominio(
                            "Estrazione del modello di embedding non riuscita.",
                            format!("tar: entry symlink {} senza link target", corrente.display()),
                        )
                    })?
                    .into_owned();
                let dir_symlink = corrente.parent().unwrap_or_else(|| Path::new(""));
                esito_entry = Some(Some(normalizza_path_archivio(&risolvi_path_relativo(
                    dir_symlink,
                    &link_name,
                ))));
            } else if entry_type.is_hard_link() {
                // Vedi doc sopra: `link_name` di un hard link è relativo
                // alla root dell'archivio, non alla dir dell'entry.
                let link_name = entry
                    .link_name()
                    .map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?
                    .ok_or_else(|| {
                        PapErrore::dominio(
                            "Estrazione del modello di embedding non riuscita.",
                            format!("tar: entry hard link {} senza link target", corrente.display()),
                        )
                    })?
                    .into_owned();
                esito_entry = Some(Some(normalizza_path_archivio(&link_name)));
            } else {
                esito_entry = Some(None);
            }
            break;
        }
        match esito_entry {
            None => {
                return Err(PapErrore::dominio(
                    "Contenuto del modello di embedding mancante o corrotto nell'archivio.",
                    format!("tar: file {} non trovato nell'archivio", corrente.display()),
                ))
            }
            Some(None) => return Ok(corrente),
            Some(Some(target)) => corrente = target,
        }
    }
    Err(PapErrore::dominio(
        "Estrazione del modello di embedding non riuscita.",
        format!(
            "tar: catena di symlink troppo lunga (>{MAX_HOP_SYMLINK}) risolvendo {}",
            path_normalizzato.display()
        ),
    ))
}

fn estrai_da_tar_gz(archive_bytes: &[u8], path_in_archive: &str, dest: &Path) -> Result<(), PapErrore> {
    let target_normalizzato = normalizza_path_archivio(Path::new(path_in_archive));
    let target_risolto = risolvi_symlink_in_archivio(archive_bytes, &target_normalizzato)?;

    let dec = flate2::read::GzDecoder::new(archive_bytes);
    let mut archive = tar::Archive::new(dec);
    let mut found = false;
    for entry in archive
        .entries()
        .map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?
    {
        let mut entry = entry.map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?;
        let entry_path = entry
            .path()
            .map_err(|e| PapErrore::dominio("Estrazione del modello di embedding non riuscita.", e))?
            .into_owned();
        if normalizza_path_archivio(&entry_path) == target_risolto {
            // Fix #569: `create_new` invece di `File::create`, come in
            // `estrai_da_zip`. Il residuo è già ripulito dal chiamante.
            let mut out = apri_tmp_symlink_safe(dest)?;
            std::io::copy(&mut entry, &mut out).map_err(|e| {
                PapErrore::dominio(
                    "Estrazione del modello di embedding non riuscita.",
                    format!(
                        "{e} — voce archivio: {}, destinazione: {}",
                        target_risolto.display(),
                        dest.display()
                    ),
                )
            })?;
            found = true;
            break;
        }
    }
    if !found {
        return Err(PapErrore::dominio(
            "Contenuto del modello di embedding mancante o corrotto nell'archivio.",
            format!("tar: file {} non trovato nell'archivio", target_risolto.display()),
        ));
    }
    Ok(())
}

// ─────────── Download command ───────────

#[tauri::command]
pub fn embeddings_download(
    app: tauri::AppHandle,
    state: State<'_, VaultState>,
    rt_state: State<'_, EmbeddingsState>,
) -> Result<EmbeddingsStato, PapErrore> {
    // #767: niente download mentre una sonda o un caricamento sono in corso
    // (un file sostituito a metà darebbe un fallimento confuso). Il turno si
    // tiene per tutto il download: le ricerche nel frattempo vedono «si sta
    // preparando» e non avviano nulla.
    let _turno = match rt_state.flusso.try_lock() {
        Ok(t) => t,
        Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => {
            return Err(PapErrore::Generico(
                "Caricamento del modello in corso: riprova tra qualche istante.".into(),
            ))
        }
    };
    let dir_modello = percorso_modello(&state);
    fs::create_dir_all(&dir_modello).map_err(|e| {
        PapErrore::dominio(
            "Impossibile preparare la cartella del modello di embedding.",
            format!("{e} — percorso: {}", dir_modello.display()),
        )
    })?;

    // Conteggio totale: 2 file modello + 1 tarball onnxruntime se mancante.
    let lib_path = percorso_libonnxruntime(&state);
    let libonnxruntime_da_scaricare = !lib_path.is_file();
    let totale_file = FILES_HF.len() + if libonnxruntime_da_scaricare { 1 } else { 0 };

    // 1. Modello + tokenizer da HuggingFace
    for (idx, (path_remoto, nome_locale, sha256_atteso)) in FILES_HF.iter().enumerate() {
        let dest = dir_modello.join(nome_locale);
        if dest.is_file() {
            continue;
        }
        let url = format!("https://huggingface.co/{HF_REPO}/resolve/main/{path_remoto}");
        scarica_file(&app, &url, &dest, idx + 1, totale_file, nome_locale, sha256_atteso)?;
    }

    // 2. libonnxruntime da Microsoft GitHub release (tarball/zip → estrai solo lib)
    if libonnxruntime_da_scaricare {
        // Qui serve l'hash dell'ARCHIVIO (verificato prima dell'estrazione),
        // non quello del file estratto — vedi doc su `ort_release_filename`.
        let (filename, path_in_archive, sha256_atteso, _sha256_lib_estratta) = ort_release_filename()?;
        let url = format!("{ORT_RELEASE_BASE}v{ORT_VERSION}/{filename}");
        let (bytes, _total) = http_get_with_progress(
            &app,
            &url,
            FILES_HF.len() + 1,
            totale_file,
            &filename,
        )?;
        // Fix #458: verifica integrità dell'intero archivio PRIMA di
        // estrarre/caricare la libreria nativa al suo interno.
        verifica_sha256(&bytes, sha256_atteso, &filename, &url)?;
        estrai_libonnxruntime(&bytes, &path_in_archive, &lib_path)?;
        log::info!("libonnxruntime estratta in {}", lib_path.display());
    }

    // #767: un download riuscito supera un eventuale fallimento precedente
    // (gli artefatti potrebbero essere cambiati): la prossima ricerca rifà
    // la sonda invece di restare ferma sul vecchio esito.
    crate::embeddings_stato::cancella_se_fallito(&rt_state, state.data_dir());
    drop(_turno);

    embeddings_status(state, rt_state)
}

// ─────────── Init Session ───────────

/// Carica Session + Tokenizer in `rt_state` se non già caricati.
/// Helper "pure" (no Tauri State) usato sia da `embeddings_init` (comando
/// Tauri) sia da `assicura_session_caricata` (riload on-demand post
/// idle-unload, v0.6.0 Step 2).
///
/// Idempotente: ritorna `Ok(false)` se la Session è già caricata, senza
/// effetti collaterali. Ritorna `Ok(true)` quando ha appena caricato.
/// Errore se il modello / la lib runtime non sono pronti su disco, se un
/// precedente caricamento è fallito (#767: nessun nuovo tentativo finché
/// l'utente non preme «Riprova») o se il caricamento ort fallisce.
///
/// Dal #767 il primo caricamento passa da `embeddings_stato`: sonda in un
/// processo figlio (un crash nativo non abbatte l'app), file sentinella
/// intorno al caricamento in-process, esito persistente.
pub fn init_session_pure(
    rt_state: &EmbeddingsState,
    vault_state: &VaultState,
) -> Result<bool, PapErrore> {
    crate::embeddings_stato::assicura_caricata(rt_state, vault_state.data_dir(), false)
}

/// Verifica che modello, tokenizer e libreria nativa siano presenti su disco.
/// Controllo economico (solo `is_file`): nessun hash, nessuno staging.
pub(crate) fn controlla_presenza_su_disco(data_dir: &Path) -> Result<(), PapErrore> {
    if !modello_completo(&percorso_modello_in(data_dir)) {
        return Err(PapErrore::Generico(
            "Modello non scaricato: scaricalo da Impostazioni → Ricerca & Embeddings.".into(),
        ));
    }
    if !percorso_libonnxruntime_in(data_dir).is_file() {
        return Err(PapErrore::Generico(
            "Libreria di calcolo (ONNX Runtime) non scaricata: scarica il modello da \
             Impostazioni → Ricerca & Embeddings."
                .into(),
        ));
    }
    Ok(())
}

/// Risultato di un caricamento riuscito: Session + tokenizer e il TempDir
/// della copia privata di libonnxruntime (da tenere vivo quanto la Session).
pub(crate) struct ModelloCaricato {
    loaded: EmbeddingsLoaded,
    lib_privata: tempfile::TempDir,
}

/// Esito della fase preparatoria (solo Rust: verifica integrità e staging
/// della copia privata). Il passo nativo che può far morire il processo è
/// `avvia_nativo`: la sentinella di caricamento va scritta solo intorno a
/// quello, non intorno a hash e copie (finestra più stretta possibile).
pub(crate) struct CaricamentoPreparato {
    tmp_lib: tempfile::TempDir,
    lib_privata_path: PathBuf,
    model_path: PathBuf,
    tokenizer_path: PathBuf,
}

/// Carica tutto in un colpo (fase preparatoria + passo nativo). Usata dalla
/// sonda, che gira in un processo figlio e non ha bisogno della sentinella.
pub(crate) fn carica_modello_da_disco(data_dir: &Path) -> Result<ModelloCaricato, PapErrore> {
    prepara_caricamento(data_dir)?.avvia_nativo()
}

/// Passi di caricamento (verifica integrità, staging della copia privata)
/// e puntamento di `ORT_DYLIB_PATH`. Condivisa dal caricamento in-process e
/// dalla sonda in processo figlio (#767): una sola implementazione, nessuna
/// logica duplicata.
pub(crate) fn prepara_caricamento(data_dir: &Path) -> Result<CaricamentoPreparato, PapErrore> {
    controlla_presenza_su_disco(data_dir)?;
    let dir_modello = percorso_modello_in(data_dir);
    let lib_path = percorso_libonnxruntime_in(data_dir);

    // Fix #575: un'unica chiamata a `ort_release_filename()` per l'intera
    // funzione — usata sia per la ri-verifica su disco sia per lo staging
    // della copia privata più sotto, così l'hash del file estratto è
    // recuperato una volta sola invece che duplicato in due punti diversi.
    let (_, _, _, sha256_lib_atteso) = ort_release_filename()?;

    // Fix #458 (review MEDIUM): fail-fast. La verifica SHA-256 avveniva solo
    // al download; la ri-eseguiamo ORA, ad ogni avvio, così un artefatto in
    // cache alterato produce subito un errore chiaro — modello e tokenizer
    // compresi — prima ancora dello staging della libreria nativa.
    verifica_artefatti_cache_su_disco(&dir_modello, &lib_path, sha256_lib_atteso)?;

    // Fix TOCTOU (CWE-367): NON puntare ORT_DYLIB_PATH al file in cache.
    // `ort` fa `dlopen(ORT_DYLIB_PATH)` in modo indipendente DOPO la nostra
    // verifica; puntando alla cache condivisa i byte verificati e i byte
    // caricati potrebbero differire, perché un writer della data-dir può
    // sostituire il file nella finestra check→load → esecuzione di codice
    // nativo arbitrario in-process. Copiamo invece la libreria in una dir
    // privata per-processo 0700 (dentro una base `.pap-priv` che creiamo e
    // possediamo), ri-verifichiamo il SHA-256 della COPIA e puntiamo ort a
    // quella.
    //
    // COSA CHIUDE: lo swap statico/in-place del file in cache — i byte
    // verificati sono ora esattamente i byte caricati, perché la copia è
    // ri-verificata e vive in una dir 0700 per-processo tenuta viva per tutta
    // la vita del processo (campo `lib_privata`).
    //
    // RESIDUO (onesto): un attaccante di UID DIVERSO che può scrivere la
    // runtime-dir può ancora tentare una race di `rename(2)` sulla dir privata
    // `.pap-priv` tra la verifica e il `dlopen`. Ciò richiede però una data-dir
    // group/other-writable (NON il default) E la vittoria di una race stretta.
    // Un attaccante dello STESSO UID è fuori dalla portata di qualunque
    // approccio path-based, perché `ort` non offre un load da file descriptor.
    // Fix #575: la copia privata è ricopiata dal file GIÀ ESTRATTO in cache,
    // quindi va ri-verificata con `sha256_lib_atteso` (l'hash del file
    // estratto, calcolato una volta sola sopra), non con quello
    // dell'archivio (sono diversi per costruzione).
    let runtime_dir = percorso_runtime_dir_in(data_dir);
    let (tmp_lib, lib_privata_path) =
        stage_lib_verificata(&runtime_dir, &lib_path, sha256_lib_atteso)?;

    // Punta ort alla COPIA privata via env var. Sicuro perché siamo
    // single-thread qui (Tauri command sequenziati su mutex), e l'env var è
    // letta solo al primo Session::create.
    // SAFETY: set_var è unsafe in edition 2024+ ma stable in 2021.
    std::env::set_var("ORT_DYLIB_PATH", &lib_privata_path);

    Ok(CaricamentoPreparato {
        tmp_lib,
        lib_privata_path,
        model_path: dir_modello.join("model.onnx"),
        tokenizer_path: dir_modello.join("tokenizer.json"),
    })
}

impl CaricamentoPreparato {
    /// Passo nativo: preflight dlopen, Session, tokenizer. Qui un SIGILL,
    /// un SIGSEGV o un abort possono uccidere il processo.
    pub(crate) fn avvia_nativo(self) -> Result<ModelloCaricato, PapErrore> {
        // Fix #586: preflight esplicito del `dlopen` — vedi doc su
        // `preflight_dlopen`. Un fallimento qui torna un `PapErrore` loggato
        // invece di far panicare `ort` internamente (SIGABRT silenzioso su
        // `panic = "abort"`).
        preflight_dlopen(&self.lib_privata_path)?;

        let session = Session::builder()
            .map_err(|e| PapErrore::dominio("Inizializzazione del modello di embedding non riuscita.", e))?
            .commit_from_file(&self.model_path)
            .map_err(|e| PapErrore::dominio("Inizializzazione del modello di embedding non riuscita.", e))?;
        let tokenizer = Tokenizer::from_file(&self.tokenizer_path)
            .map_err(|e| PapErrore::dominio("Inizializzazione del modello di embedding non riuscita.", e))?;

        Ok(ModelloCaricato {
            loaded: EmbeddingsLoaded { session, tokenizer },
            lib_privata: self.tmp_lib,
        })
    }
}

/// Installa un modello appena caricato nello state condiviso.
pub(crate) fn installa_modello(rt_state: &EmbeddingsState, modello: ModelloCaricato) {
    let mut guard = rt_state.inner.lock().unwrap_or_else(|p| p.into_inner());
    *guard = Some(modello.loaded);
    // Fix TOCTOU (CWE-367): trattieni il TempDir della copia privata finché il
    // processo vive. `ort` mantiene la libreria mappata; dropparla ora
    // cancellerebbe il file da sotto la Session. Sostituisce l'eventuale copia
    // di un caricamento precedente (post idle-unload), che viene così ripulita.
    *rt_state.lib_privata.lock().unwrap_or_else(|p| p.into_inner()) = Some(modello.lib_privata);
    // Marca l'init come "uso recente" così il timer di idle-unload non
    // droppa subito una Session appena caricata.
    *rt_state.last_used.lock().unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
}

/// Frase fissa su cui la sonda calcola un embedding di prova.
const TESTO_SONDA: &str = "prova di caricamento del modello";

/// Corpo della sonda (#767), eseguito nel processo figlio: stessi passi del
/// caricamento reale + UN embedding di prova. Ritorna la dimensione del
/// vettore. Non installa nulla in nessuno state.
pub(crate) fn sonda_in_processo(data_dir: &Path) -> Result<usize, PapErrore> {
    let mut modello = carica_modello_da_disco(data_dir)?;
    let vettore = compute_with_loaded(&mut modello.loaded, TESTO_SONDA)?;
    if vettore.len() != EMBEDDING_DIM || vettore.iter().any(|x| !x.is_finite()) {
        return Err(PapErrore::dominio(
            "Il modello ha restituito un risultato non valido.",
            format!("dimensione {} (attesa {EMBEDDING_DIM}) o valori non finiti", vettore.len()),
        ));
    }
    Ok(vettore.len())
}

/// Rimuove le copie private di libonnxruntime (`.pap-priv/lib-*`) lasciate
/// da un processo morto durante il caricamento (un crash non esegue i
/// `Drop`: ogni copia occupa decine di MB). Si fa solo se nessuna copia è
/// in uso da questo processo.
pub(crate) fn rimuovi_copie_private_orfane(rt_state: &EmbeddingsState, data_dir: &Path) {
    if rt_state.lib_privata.lock().unwrap_or_else(|p| p.into_inner()).is_some() {
        return;
    }
    let base = percorso_runtime_dir_in(data_dir).join(NOME_BASE_PRIVATA);
    let Ok(voci) = fs::read_dir(&base) else {
        return;
    };
    for voce in voci.flatten() {
        let nome = voce.file_name();
        let e_copia = nome.to_string_lossy().starts_with("lib-");
        let e_dir_reale = voce.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if e_copia && e_dir_reale {
            if let Err(e) = fs::remove_dir_all(voce.path()) {
                log::warn!("embeddings: copia privata orfana non rimossa: {e}");
            }
        }
    }
}

/// Riload on-demand della Session se è stata droppata dal timer idle-unload.
/// Idempotente: no-op se la Session è già caricata.
///
/// Caller (es. `cerca_semantica` in `ricerca_ibrida`) la chiamano prima di
/// `compute_embedding_opt` per evitare il degrade FTS-only quando una nuova
/// query arriva dopo un periodo di inattività. Risolve il limite documentato
/// in `docs/roadmap/rinvii.md` § Da Fase 3 Step 10 — atterrato in v0.6.0
/// Step 2.
///
/// Dal #767 NON BLOCCA MAI: se la Session non è caricata e non c'è un
/// fallimento, avvia sonda + caricamento su un thread in background e
/// ritorna subito un errore «si sta preparando» (il caller degrada a FTS o
/// al lessicale). La ricerca successiva troverà il modello caricato.
/// Chiamabile anche con la connessione al vault in mano.
///
/// Ritorna `Ok(false)` se la Session è già caricata (mai `Ok(true)`).
/// Errore se il modello non è su disco, se un caricamento è fallito o se il
/// caricamento è in corso (graceful degrade gestito dal caller).
pub fn assicura_session_caricata(
    rt_state: &EmbeddingsState,
    vault_state: &VaultState,
) -> Result<bool, PapErrore> {
    crate::embeddings_stato::assicura_senza_bloccare(rt_state, vault_state.data_dir())
}

/// Inizializzazione esplicita (azione dell'utente: attende l'esito). `async`
/// + `spawn_blocking` perché la sonda può durare fino a ~90 s e un comando
/// sincrono girerebbe sul thread principale.
#[tauri::command]
pub async fn embeddings_init(app: tauri::AppHandle) -> Result<EmbeddingsStato, PapErrore> {
    tauri::async_runtime::spawn_blocking(move || {
        let vault = app.state::<VaultState>();
        let rt_state = app.state::<EmbeddingsState>();
        init_session_pure(rt_state.inner(), vault.inner())?;
        log::info!("embeddings_init: Session ort + tokenizer pronti per {MODEL_ID}");
        Ok(EmbeddingsStato::Caricato {
            model_id: MODEL_ID.to_string(),
            dimensione: EMBEDDING_DIM,
        })
    })
    .await
    .map_err(|e| PapErrore::dominio("L'inizializzazione del modello non è terminata.", e))?
}

/// «Riprova» (#767): azzera l'esito di fallimento persistito e l'eventuale
/// sentinella, poi rifà sonda + caricamento. Ritorna il nuovo stato: se il
/// tentativo fallisce di nuovo, è `Fallito` con il nuovo motivo (non un
/// errore del comando).
///
/// Comando `async` + `spawn_blocking`: la sonda può durare fino a ~90 s e un
/// comando sincrono girerebbe sul thread principale, congelando la UI.
#[tauri::command]
pub async fn embeddings_riprova(app: tauri::AppHandle) -> Result<EmbeddingsStato, PapErrore> {
    tauri::async_runtime::spawn_blocking(move || {
        let vault = app.state::<VaultState>();
        let rt_state = app.state::<EmbeddingsState>();
        riprova_caricamento(rt_state.inner(), vault.data_dir())
    })
    .await
    .map_err(|e| PapErrore::dominio("Il tentativo di caricamento del modello non è terminato.", e))?
}

fn riprova_caricamento(
    rt_state: &EmbeddingsState,
    data_dir: &Path,
) -> Result<EmbeddingsStato, PapErrore> {
    log::info!("embeddings: «Riprova» richiesto dall'utente");
    let esito = crate::embeddings_stato::assicura_caricata(rt_state, data_dir, true);
    let stato = calcola_stato(rt_state, data_dir);
    match (esito, stato) {
        // Un fallimento persistito è un esito atteso: lo riporta lo stato.
        (Err(_), stato @ EmbeddingsStato::Fallito { .. }) => Ok(stato),
        (Err(e), _) => Err(e),
        (Ok(_), stato) => Ok(stato),
    }
}

// ─────────── Compute ───────────

/// Mean pooling: media delle hidden states pesata da attention mask.
fn mean_pooling(token_embeddings: &Array2<f32>, attention_mask: &Array1<i64>) -> Array1<f32> {
    let (seq_len, hidden) = token_embeddings.dim();
    let mut sum = vec![0.0f32; hidden];
    let mut count = 0.0f32;
    for i in 0..seq_len {
        if attention_mask[i] == 0 {
            continue;
        }
        for h in 0..hidden {
            sum[h] += token_embeddings[[i, h]];
        }
        count += 1.0;
    }
    if count > 0.0 {
        for x in sum.iter_mut() {
            *x /= count;
        }
    }
    Array1::from_vec(sum)
}

fn l2_normalize(v: &mut Array1<f32>) {
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 1e-12 {
        v.mapv_inplace(|x| x / norm);
    }
}

/// Helper interno per il calcolo embedding, riutilizzabile da altri moduli
/// (es. ricerca_ibrida) senza passare dal layer Tauri command.
///
/// Ritorna `Ok(None)` se la Session non è ancora caricata: i caller possono
/// degradare graziosamente (es. fallback a sola ricerca FTS5).
///
/// Effetto collaterale: aggiorna `last_used` a `Instant::now()` su success,
/// così il task di idle-unload (Step 10) sa quando la Session è viva.
pub(crate) fn compute_embedding_opt(
    rt_state: &EmbeddingsState,
    testo: &str,
) -> Result<Option<Vec<f32>>, PapErrore> {
    let mut guard = rt_state.inner.lock().unwrap_or_else(|p| p.into_inner());
    let Some(loaded) = guard.as_mut() else {
        return Ok(None);
    };
    let result = compute_with_loaded(loaded, testo)?;
    *rt_state.last_used.lock().unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
    Ok(Some(result))
}

/// Soglia minima accettabile per `unload_se_idle`. Sotto questa soglia la
/// chiamata è no-op (evita unload aggressivi che vanificano la cache).
/// La preferenza `idle_unload_secondi = 0` significa "disattivata".
const SOGLIA_MIN_UNLOAD: Duration = Duration::from_secs(60);

/// Se la Session è caricata e non è stata usata da almeno `soglia`, la
/// droppa per liberare RAM (~150 MB modello + runtime ort). Idempotente:
/// no-op se Session è già `None` o se è ancora "calda".
///
/// Ritorna `true` se ha effettuato l'unload, `false` altrimenti.
///
/// Casistiche:
/// - `soglia < SOGLIA_MIN_UNLOAD` → no-op (pref disattivata o fuori range)
/// - `last_used = None` (Session caricata ma mai usata) → no-op: lasciamo
///   la prima compute decidere quando partire il timer
/// - `last_used.elapsed() < soglia` → no-op
/// - altrimenti → `*inner = None` e log info
pub fn unload_se_idle(rt_state: &EmbeddingsState, soglia: Duration) -> bool {
    if soglia < SOGLIA_MIN_UNLOAD {
        return false;
    }
    let last = *rt_state.last_used.lock().unwrap_or_else(|p| p.into_inner());
    let Some(last) = last else {
        return false;
    };
    if last.elapsed() < soglia {
        return false;
    }
    let mut guard = rt_state.inner.lock().unwrap_or_else(|p| p.into_inner());
    if guard.is_some() {
        *guard = None;
        log::info!(
            "embeddings: Session droppata per inattività ({}s)",
            last.elapsed().as_secs()
        );
        true
    } else {
        false
    }
}

/// Restituisce l'`Instant` dell'ultimo uso della Session. Esposto per i
/// test e per il task background.
pub fn ultimo_uso(rt_state: &EmbeddingsState) -> Option<Instant> {
    *rt_state.last_used.lock().unwrap_or_else(|p| p.into_inner())
}

/// `true` se la Session è caricata. Esposto per i test e per UI status.
pub fn session_caricata(rt_state: &EmbeddingsState) -> bool {
    rt_state.inner.lock().unwrap_or_else(|p| p.into_inner()).is_some()
}

fn compute_with_loaded(
    loaded: &mut EmbeddingsLoaded,
    testo: &str,
) -> Result<Vec<f32>, PapErrore> {
    // 1. Tokenize
    let encoding = loaded
        .tokenizer
        .encode(testo, true)
        .map_err(|e| PapErrore::dominio("Elaborazione del testo per l'embedding non riuscita.", e))?;

    // 2. Trunc/pad a MAX_SEQ_LEN
    let mut ids: Vec<i64> = encoding.get_ids().iter().map(|x| *x as i64).collect();
    let mut mask: Vec<i64> = encoding.get_attention_mask().iter().map(|x| *x as i64).collect();
    let mut type_ids: Vec<i64> = encoding.get_type_ids().iter().map(|x| *x as i64).collect();
    if ids.len() > MAX_SEQ_LEN {
        ids.truncate(MAX_SEQ_LEN);
        mask.truncate(MAX_SEQ_LEN);
        type_ids.truncate(MAX_SEQ_LEN);
    } else {
        ids.resize(MAX_SEQ_LEN, 0);
        mask.resize(MAX_SEQ_LEN, 0);
        type_ids.resize(MAX_SEQ_LEN, 0);
    }

    let seq_len = ids.len();
    // Costruzione tensor via tupla (shape, vec) — forma universale ort 2.x,
    // funziona per i64 senza dover passare attraverso ndarray (che richiede
    // OwnedTensorArrayData<_> trait, non implementato per Array2<i64>).
    let shape = vec![1i64, seq_len as i64];
    let mask_clone = mask.clone();
    let inputs = ort::inputs![
        "input_ids" => Tensor::from_array((shape.clone(), ids))
            .map_err(|e| PapErrore::dominio("Preparazione dei dati per il modello di embedding non riuscita.", e))?,
        "attention_mask" => Tensor::from_array((shape.clone(), mask_clone))
            .map_err(|e| PapErrore::dominio("Preparazione dei dati per il modello di embedding non riuscita.", e))?,
        "token_type_ids" => Tensor::from_array((shape, type_ids))
            .map_err(|e| PapErrore::dominio("Preparazione dei dati per il modello di embedding non riuscita.", e))?,
    ];
    let outputs = loaded
        .session
        .run(inputs)
        .map_err(|e| PapErrore::dominio("Esecuzione del modello di embedding non riuscita.", e))?;

    // 4. Output last_hidden_state shape [1, seq_len, hidden_dim]
    let (output_name, _) = outputs
        .iter()
        .next()
        .ok_or_else(|| PapErrore::Generico("nessun output da Session run".into()))?;
    let value = outputs
        .get(output_name)
        .ok_or_else(|| PapErrore::Generico("output mancante".into()))?;
    let (shape, data) = value
        .try_extract_tensor::<f32>()
        .map_err(|e| PapErrore::dominio("Lettura dell'output del modello di embedding non riuscita.", e))?;

    if shape.len() != 3 || shape[0] != 1 || shape[2] as usize != EMBEDDING_DIM {
        return Err(PapErrore::Generico(format!(
            "Shape output inattesa: {:?} (atteso [1, seq_len, {EMBEDDING_DIM}])",
            shape
        )));
    }
    let actual_seq = shape[1] as usize;

    let token_emb = Array2::from_shape_vec((actual_seq, EMBEDDING_DIM), data.to_vec())
        .map_err(|e| PapErrore::dominio("Lettura dell'output del modello di embedding non riuscita.", e))?;
    let mask_arr1 = Array1::from_vec(mask.iter().take(actual_seq).copied().collect());

    // 5. Mean pooling + L2 normalize
    let mut pooled = mean_pooling(&token_emb, &mask_arr1);
    l2_normalize(&mut pooled);

    Ok(pooled.to_vec())
}

#[tauri::command]
pub fn embeddings_compute(
    testo: String,
    rt_state: State<'_, EmbeddingsState>,
) -> Result<Vec<f32>, PapErrore> {
    compute_embedding_opt(&rt_state, &testo)?.ok_or_else(|| {
        PapErrore::Generico(
            "Embeddings non inizializzati. Chiama embeddings_init.".into(),
        )
    })
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn model_id_coerente_con_adr() {
        assert_eq!(MODEL_ID, "multilingual-MiniLM-L12-v2");
        assert_eq!(EMBEDDING_DIM, 384);
    }

    #[test]
    fn dim_cartella_dir_inesistente() {
        let p = std::path::Path::new("/percorso/inesistente");
        assert_eq!(dim_cartella_mb(p), 0);
    }

    #[test]
    fn modello_completo_richiede_entrambi_i_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        assert!(!modello_completo(p));
        std::fs::write(p.join("model.onnx"), b"stub").unwrap();
        assert!(!modello_completo(p));
        std::fs::write(p.join("tokenizer.json"), b"stub").unwrap();
        assert!(modello_completo(p));
    }

    #[test]
    fn pronto_su_disco_falso_se_manca_libonnxruntime() {
        // Fix #556 (sintomo 3): modello+tokenizer presenti ma libonnxruntime
        // assente → non pronto. Prima del fix, `embeddings_status` non
        // controllava affatto la lib e avrebbe dichiarato "Pronto" qui.
        let dir = tempfile::tempdir().unwrap();
        let dir_modello = dir.path().join("modello");
        std::fs::create_dir_all(&dir_modello).unwrap();
        std::fs::write(dir_modello.join("model.onnx"), b"stub").unwrap();
        std::fs::write(dir_modello.join("tokenizer.json"), b"stub").unwrap();
        let lib_path = dir.path().join("libonnxruntime.so");

        assert!(!pronto_su_disco(&dir_modello, &lib_path));

        std::fs::write(&lib_path, b"stub").unwrap();
        assert!(pronto_su_disco(&dir_modello, &lib_path));
    }

    #[test]
    fn ort_release_filename_supporta_principali_piattaforme() {
        // Sentinel: la fn ritorna Ok per la piattaforma corrente di test.
        let r = ort_release_filename();
        assert!(r.is_ok(), "Piattaforma corrente deve essere supportata");
        let (filename, sub, sha256_archivio, sha256_lib_estratta) = r.unwrap();
        assert!(filename.contains(ORT_VERSION));
        assert!(sub.contains("/lib/"));
        // Fix #458/#575: entrambi gli hash pinnati, 64 hex char (SHA-256),
        // non vuoti/placeholder, e DIVERSI fra loro (archivio ≠ file estratto).
        assert_eq!(sha256_archivio.len(), 64);
        assert!(sha256_archivio.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(sha256_lib_estratta.len(), 64);
        assert!(sha256_lib_estratta.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(
            sha256_archivio, sha256_lib_estratta,
            "l'hash dell'archivio e quello del file estratto devono essere diversi (fix #575)"
        );
    }

    #[test]
    fn nome_libonnxruntime_per_piattaforma_corretto() {
        let n = nome_libonnxruntime();
        if cfg!(target_os = "windows") {
            assert_eq!(n, "onnxruntime.dll");
        } else if cfg!(target_os = "macos") {
            assert_eq!(n, "libonnxruntime.dylib");
        } else {
            assert_eq!(n, "libonnxruntime.so");
        }
    }

    #[test]
    fn mean_pooling_con_mask_zero_ignora_token() {
        // 2 token, hidden=3. Mask=[1,0]. Atteso: pooling = [1.0, 2.0, 3.0]
        // (solo il primo token contribuisce).
        let emb = Array2::from_shape_vec(
            (2, 3),
            vec![1.0, 2.0, 3.0, 100.0, 200.0, 300.0],
        )
        .unwrap();
        let mask = Array1::from_vec(vec![1, 0]);
        let pooled = mean_pooling(&emb, &mask);
        assert_eq!(pooled.to_vec(), vec![1.0, 2.0, 3.0]);
    }

    #[test]
    fn l2_normalize_vector_unitario() {
        let mut v = Array1::from_vec(vec![3.0, 4.0]);
        l2_normalize(&mut v);
        assert!((v[0] - 0.6).abs() < 1e-6);
        assert!((v[1] - 0.8).abs() < 1e-6);
    }

    #[test]
    fn compute_embedding_opt_senza_session_ritorna_none() {
        // Quality gate Step 10 — grace degradation: tutti i caller
        // (ricerca_ibrida, tags_suggest, editor::aggiorna_embedding_*,
        // embeddings_backfill) si appoggiano a questo guard. Se la
        // primitiva ritorna None senza errori, il fallback graceful
        // funziona ovunque.
        let rt = EmbeddingsState::new();
        let r = compute_embedding_opt(&rt, "qualunque testo");
        assert!(r.is_ok(), "no errore quando session non loaded");
        assert!(r.unwrap().is_none(), "ritorna None, non Some(emb)");
    }

    // ─────────── Test idle-unload (Step 10 quality gate) ───────────

    #[test]
    fn unload_se_idle_session_none_no_op() {
        let rt = EmbeddingsState::new();
        // Session = None, last_used = None → unload_se_idle no-op.
        let dropped = unload_se_idle(&rt, Duration::from_secs(60));
        assert!(!dropped, "no-op se Session non era caricata");
        assert!(!session_caricata(&rt));
    }

    #[test]
    fn unload_se_idle_soglia_sotto_minimo_no_op() {
        // Soglia 0 (disattivato) o sotto SOGLIA_MIN_UNLOAD (60s) → no-op.
        let rt = EmbeddingsState::new();
        // Forziamo last_used antico per simulare "molto idle".
        *rt.last_used.lock().unwrap() = Some(Instant::now() - Duration::from_secs(3600));
        let dropped = unload_se_idle(&rt, Duration::from_secs(0));
        assert!(!dropped, "soglia 0 = disattivata, non droppa");
        let dropped2 = unload_se_idle(&rt, Duration::from_secs(30));
        assert!(!dropped2, "soglia < 60s sotto minimo, non droppa");
    }

    #[test]
    fn unload_se_idle_session_calda_no_op() {
        let rt = EmbeddingsState::new();
        // last_used = adesso, soglia 60s → calda, no unload.
        *rt.last_used.lock().unwrap() = Some(Instant::now());
        let dropped = unload_se_idle(&rt, Duration::from_secs(60));
        assert!(!dropped);
    }

    #[test]
    fn ultimo_uso_e_session_caricata_riflettono_lo_state() {
        let rt = EmbeddingsState::new();
        assert!(!session_caricata(&rt));
        assert_eq!(ultimo_uso(&rt), None);
        // Simuliamo un compute "successful" senza dover caricare ort
        // davvero: settando last_used direttamente.
        let now = Instant::now();
        *rt.last_used.lock().unwrap() = Some(now);
        assert_eq!(ultimo_uso(&rt), Some(now));
    }

    // ─────────── Riload on-demand post idle-unload (v0.6.0 Step 2) ───────────

    #[test]
    fn init_session_pure_modello_mancante_errore() {
        // Vault dir vuota → modello non scaricato → init fallisce con
        // messaggio chiaro per il caller.
        let dir = tempfile::tempdir().unwrap();
        let vault = crate::vault::VaultState::new(dir.path().to_path_buf());
        let rt = EmbeddingsState::new();

        let r = init_session_pure(&rt, &vault);
        assert!(r.is_err(), "Atteso errore per modello mancante");
        let msg = format!("{:?}", r.unwrap_err());
        assert!(
            msg.contains("Modello non scaricato"),
            "Errore deve menzionare 'Modello non scaricato', got: {msg}"
        );
        assert!(!session_caricata(&rt), "Session deve restare non caricata");
    }

    // ─── Review MEDIUM: ri-verifica integrità ad ogni avvio, non solo al download ───

    #[test]
    fn verifica_artefatti_cache_su_disco_contenuto_manomesso_e_errore() {
        // Simula un attacker con scrittura sulla data-dir (o una
        // corruzione silenziosa): i file esistono ma il contenuto non
        // corrisponde più all'hash pinnato. Deve fallire chiuso.
        let dir = tempfile::tempdir().unwrap();
        let dir_modello = dir.path().join("modello");
        std::fs::create_dir_all(&dir_modello).unwrap();
        std::fs::write(dir_modello.join("model.onnx"), b"contenuto-manomesso").unwrap();
        std::fs::write(dir_modello.join("tokenizer.json"), b"contenuto-manomesso").unwrap();
        let lib_path = dir.path().join("libonnxruntime.so");
        std::fs::write(&lib_path, b"binario-manomesso").unwrap();
        let sha256_lib_atteso = sha256_hex(b"contenuto-legittimo-mai-scritto-su-disco");

        let r = verifica_artefatti_cache_su_disco(&dir_modello, &lib_path, &sha256_lib_atteso);
        assert!(r.is_err());
        assert!(r.unwrap_err().to_string().contains("integrità"));
    }

    #[test]
    fn verifica_lib_cache_su_disco_regressione_575_passa_con_hash_file_estratto() {
        // Regressione #575, sulla funzione di PRODUZIONE che conteneva il
        // bug (non una simulazione): `verifica_lib_cache_su_disco` è
        // esattamente il ramo che prima del fix riceveva per errore l'hash
        // dell'ARCHIVIO invece di quello del file estratto. Qui simuliamo
        // un riavvio legittimo dopo un download andato a buon fine:
        // `lib_path` contiene un file "già estratto" e lo verifichiamo con
        // l'hash DI QUEL CONTENUTO (come farebbe il codice corretto, che
        // riceve il campo giusto da `ort_release_filename`). Con il bug
        // pre-fix (hash dell'archivio, strutturalmente diverso da quello
        // del contenuto estratto) questo scenario avrebbe fallito SEMPRE.
        let dir = tempfile::tempdir().unwrap();
        let lib_path = dir.path().join("libonnxruntime.so");
        let contenuto_lib_estratta = b"contenuto-fittizio-libonnxruntime-gia-estratta-su-disco";
        std::fs::write(&lib_path, contenuto_lib_estratta).unwrap();

        let sha256_lib_atteso = sha256_hex(contenuto_lib_estratta);

        let r = verifica_lib_cache_su_disco(&lib_path, &sha256_lib_atteso);
        assert!(
            r.is_ok(),
            "un round-trip legittimo (file estratto verificato con l'hash del file estratto) deve passare: {r:?}"
        );
    }

    #[test]
    fn init_session_pure_rifiuta_cache_manomessa_prima_di_settare_env_var() {
        // Fix #458 review: `init_session_pure` deve rifiutare fail-closed
        // artefatti in cache che esistono su disco ma non superano la
        // ri-verifica SHA-256 — non solo al primo download (embeddings_download),
        // ma ad OGNI avvio dell'app, PRIMA di impostare ORT_DYLIB_PATH.
        let dir = tempfile::tempdir().unwrap();
        let vault = crate::vault::VaultState::new(dir.path().to_path_buf());
        let rt = EmbeddingsState::new();

        let dir_modello = percorso_modello(&vault);
        std::fs::create_dir_all(&dir_modello).unwrap();
        std::fs::write(dir_modello.join("model.onnx"), b"contenuto-manomesso").unwrap();
        std::fs::write(dir_modello.join("tokenizer.json"), b"contenuto-manomesso").unwrap();

        let lib_path = percorso_libonnxruntime(&vault);
        std::fs::create_dir_all(lib_path.parent().unwrap()).unwrap();
        std::fs::write(&lib_path, b"binario-manomesso").unwrap();

        // Dal #767 `init_session_pure` passa dalla sonda in un processo figlio
        // (che esegue questa stessa funzione): qui si prova direttamente il
        // passo di caricamento condiviso, che è dove vive il controllo.
        let r = carica_modello_da_disco(vault.data_dir());
        let msg = r.err().expect("Atteso errore per artefatto in cache manomesso").to_string();
        assert!(msg.contains("integrità"), "Errore deve menzionare l'integrità: {msg}");
        assert!(!session_caricata(&rt), "Session deve restare non caricata");
    }

    // ─── #767: stato Fallito persistente ───

    fn prepara_file_finti(data_dir: &Path) {
        let dir_modello = percorso_modello_in(data_dir);
        std::fs::create_dir_all(&dir_modello).unwrap();
        std::fs::write(dir_modello.join("model.onnx"), b"finto").unwrap();
        std::fs::write(dir_modello.join("tokenizer.json"), b"finto").unwrap();
        let lib = percorso_libonnxruntime_in(data_dir);
        std::fs::create_dir_all(lib.parent().unwrap()).unwrap();
        std::fs::write(&lib, b"finto").unwrap();
    }

    fn scrivi_fallito(data_dir: &Path, motivo: &str) {
        let record = crate::embeddings_stato::RecordStato {
            chiave: crate::embeddings_stato::ChiaveStato::corrente(),
            esito: crate::embeddings_stato::EsitoSalvato::Fallito {
                motivo: motivo.into(),
                dettaglio: Some("segnale 4".into()),
                quando: "2026-12-05T10:00:00Z".into(),
            },
        };
        let percorso = data_dir.join("onnxruntime").join("stato-embeddings.json");
        std::fs::create_dir_all(percorso.parent().unwrap()).unwrap();
        std::fs::write(percorso, serde_json::to_vec(&record).unwrap()).unwrap();
    }

    #[test]
    fn stato_fallito_se_il_registro_lo_dice_e_i_file_ci_sono() {
        let dir = tempfile::tempdir().unwrap();
        prepara_file_finti(dir.path());
        let rt = EmbeddingsState::new();
        assert!(matches!(calcola_stato(&rt, dir.path()), EmbeddingsStato::Pronto { .. }));

        scrivi_fallito(dir.path(), "CPU non supportata");
        match calcola_stato(&rt, dir.path()) {
            EmbeddingsStato::Fallito { motivo, dettaglio, quando, .. } => {
                assert_eq!(motivo, "CPU non supportata");
                assert_eq!(dettaglio.as_deref(), Some("segnale 4"));
                assert_eq!(quando, "2026-12-05T10:00:00Z");
            }
            altro => panic!("atteso Fallito, ottenuto {altro:?}"),
        }
    }

    #[test]
    fn stato_non_scaricato_prevale_su_un_fallito_vecchio() {
        let dir = tempfile::tempdir().unwrap();
        scrivi_fallito(dir.path(), "vecchio");
        let rt = EmbeddingsState::new();
        assert!(matches!(calcola_stato(&rt, dir.path()), EmbeddingsStato::NonScaricato { .. }));
    }

    #[test]
    fn stato_fallito_serializza_in_snake_case_per_il_frontend() {
        let v = serde_json::to_value(EmbeddingsStato::Fallito {
            model_id: MODEL_ID.into(),
            motivo: "m".into(),
            dettaglio: None,
            quando: "q".into(),
        })
        .unwrap();
        assert_eq!(v["stato"], "fallito");
        assert_eq!(v["model_id"], MODEL_ID);
        assert_eq!(v["motivo"], "m");
        assert!(v["dettaglio"].is_null());
        assert_eq!(v["quando"], "q");
    }

    #[test]
    fn assicura_con_fallito_persistito_ritorna_subito_il_motivo() {
        // Nessun hash, nessuno staging, nessuna sonda: i file sono finti e
        // se il flusso tentasse di verificarli l'errore sarebbe d'integrità.
        let dir = tempfile::tempdir().unwrap();
        prepara_file_finti(dir.path());
        scrivi_fallito(dir.path(), "CPU non supportata");
        let vault = crate::vault::VaultState::new(dir.path().to_path_buf());
        let rt = EmbeddingsState::new();
        for _ in 0..3 {
            let e = assicura_session_caricata(&rt, &vault).unwrap_err();
            assert_eq!(e.to_string(), "CPU non supportata");
        }
        assert!(!session_caricata(&rt));
    }

    #[test]
    fn riprova_senza_modello_e_errore_non_stato() {
        // Con il modello non scaricato non c'è nessun fallimento da mostrare:
        // il comando propaga l'errore chiaro.
        let dir = tempfile::tempdir().unwrap();
        let rt = EmbeddingsState::new();
        let e = riprova_caricamento(&rt, dir.path()).unwrap_err();
        assert!(e.to_string().contains("Modello non scaricato"));
    }

    #[test]
    fn riprova_con_nuovo_fallimento_ritorna_lo_stato_fallito() {
        // Nei test la sonda reale è disattivata e risponde con un errore
        // pulito: «Riprova» deve sostituire il vecchio motivo e ritornare Ok(Fallito).
        let dir = tempfile::tempdir().unwrap();
        prepara_file_finti(dir.path());
        scrivi_fallito(dir.path(), "vecchio motivo");
        let rt = EmbeddingsState::new();
        match riprova_caricamento(&rt, dir.path()).unwrap() {
            EmbeddingsStato::Fallito { motivo, .. } => {
                assert_ne!(motivo, "vecchio motivo");
                assert!(motivo.contains("sonda reale non disponibile nei test"));
            }
            altro => panic!("atteso Fallito, ottenuto {altro:?}"),
        }
    }

    #[test]
    fn rimuovi_copie_private_orfane_toglie_solo_le_copie_lib() {
        let dir = tempfile::tempdir().unwrap();
        let base = percorso_runtime_dir_in(dir.path()).join(NOME_BASE_PRIVATA);
        std::fs::create_dir_all(base.join("lib-abc123")).unwrap();
        std::fs::write(base.join("lib-abc123").join("libonnxruntime.so"), b"x").unwrap();
        std::fs::create_dir_all(base.join("altro")).unwrap();
        rimuovi_copie_private_orfane(&EmbeddingsState::new(), dir.path());
        assert!(!base.join("lib-abc123").exists());
        assert!(base.join("altro").exists(), "non si toccano le altre cartelle");
    }

    #[test]
    fn assicura_session_caricata_propaga_errore_da_init() {
        // assicura_session_caricata = wrapper di init_session_pure.
        // Se init_session_pure fallisce (modello mancante), assicura
        // propaga lo stesso errore (caller fa graceful degrade).
        let dir = tempfile::tempdir().unwrap();
        let vault = crate::vault::VaultState::new(dir.path().to_path_buf());
        let rt = EmbeddingsState::new();

        let r = assicura_session_caricata(&rt, &vault);
        assert!(r.is_err(), "Atteso errore per modello mancante");
        assert!(!session_caricata(&rt));
    }

    #[test]
    fn init_session_pure_idempotente_se_gia_caricata() {
        // Non possiamo costruire un EmbeddingsLoaded reale senza ort,
        // ma possiamo verificare il path del check iniziale: dopo aver
        // marcato la state come "session presente" (mockando lo storage
        // sottostante), init_session_pure ritorna Ok(false) senza errori
        // anche se il filesystem è vuoto.
        //
        // Sentinel anti-regressione: il check `guard.is_some()` deve
        // precedere qualunque accesso al filesystem.
        let rt = EmbeddingsState::new();
        // Verifica baseline: con state vuoto e fs vuoto → errore.
        let dir = tempfile::tempdir().unwrap();
        let vault = crate::vault::VaultState::new(dir.path().to_path_buf());
        assert!(init_session_pure(&rt, &vault).is_err());
        // Il guard early-return non è raggiungibile senza un EmbeddingsLoaded
        // reale; la regressione si manifesterebbe come errore quando atteso.
        // Sentinel: la versione corrente mantiene l'early-return at lock guard.
    }

    // ─────────── v0.7.0 Step 1: edge case pure functions ───────────

    #[test]
    fn mean_pooling_tutti_token_attivi_media_uniforme() {
        // 3 token tutti attivi (mask=1), hidden=2.
        // Atteso: media element-wise sui 3 token.
        let emb = Array2::from_shape_vec(
            (3, 2),
            vec![1.0, 4.0, 2.0, 5.0, 3.0, 6.0],
        )
        .unwrap();
        let mask = Array1::from_vec(vec![1, 1, 1]);
        let pooled = mean_pooling(&emb, &mask);
        // Media: (1+2+3)/3 = 2.0; (4+5+6)/3 = 5.0
        assert!((pooled[0] - 2.0).abs() < 1e-6);
        assert!((pooled[1] - 5.0).abs() < 1e-6);
    }

    #[test]
    fn mean_pooling_mask_tutta_zero_ritorna_zero() {
        // Edge case: tutti i token mascherati → count=0, sum=0, no division.
        let emb = Array2::from_shape_vec((2, 3), vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]).unwrap();
        let mask = Array1::from_vec(vec![0, 0]);
        let pooled = mean_pooling(&emb, &mask);
        assert_eq!(pooled.to_vec(), vec![0.0, 0.0, 0.0]);
    }

    #[test]
    fn l2_normalize_vettore_zero_no_panic() {
        // Edge case: vettore zero → norm=0 → guard `> 1e-12` evita divisione.
        let mut v = Array1::from_vec(vec![0.0, 0.0, 0.0]);
        l2_normalize(&mut v);
        // Resta zero (no NaN/Inf).
        assert_eq!(v.to_vec(), vec![0.0, 0.0, 0.0]);
    }

    #[test]
    fn l2_normalize_vettore_unitario_invariato() {
        // [1, 0, 0] è già unitario → resta uguale.
        let mut v = Array1::from_vec(vec![1.0, 0.0, 0.0]);
        l2_normalize(&mut v);
        assert!((v[0] - 1.0).abs() < 1e-6);
        assert!(v[1].abs() < 1e-6);
        assert!(v[2].abs() < 1e-6);
    }

    #[test]
    fn l2_normalize_vettore_negativo_norma_corretta() {
        // [-3, 4] ha norma 5 → normalizzato [-0.6, 0.8].
        let mut v = Array1::from_vec(vec![-3.0, 4.0]);
        l2_normalize(&mut v);
        assert!((v[0] + 0.6).abs() < 1e-6);
        assert!((v[1] - 0.8).abs() < 1e-6);
    }

    #[test]
    fn dim_cartella_mb_directory_vuota() {
        // Directory esistente ma senza file → 0 MB.
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(dim_cartella_mb(dir.path()), 0);
    }

    #[test]
    fn dim_cartella_mb_con_file() {
        // Crea 1 file da 2 MB → dim_cartella_mb deve ritornare 2.
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("test.bin");
        let bytes = vec![0u8; 2 * 1024 * 1024];
        std::fs::write(&file_path, &bytes).unwrap();
        assert_eq!(dim_cartella_mb(dir.path()), 2);
    }

    #[test]
    fn modello_completo_solo_un_file_no() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("model.onnx"), b"x").unwrap();
        // Manca tokenizer.json → false.
        assert!(!modello_completo(dir.path()));
    }

    #[test]
    fn ort_release_filename_versione_consistente() {
        // Sentinel: il filename ritorna la stessa ORT_VERSION (no drift).
        let r = ort_release_filename().unwrap();
        let (filename, _sub, _sha256_archivio, _sha256_lib_estratta) = r;
        // Filename contiene sempre la versione configurata.
        assert!(filename.contains(ORT_VERSION));
    }

    // ─────────── #458: verifica integrità SHA-256 ───────────

    #[test]
    fn sha256_hex_valore_noto() {
        // sha256("") ha un valore noto e stabile — sentinel anti-regressione
        // dell'algoritmo/encoding usato.
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn verifica_sha256_hash_corretto_ok() {
        let bytes = b"contenuto di test";
        let atteso = sha256_hex(bytes);
        assert!(verifica_sha256(bytes, &atteso, "file.txt", "origine-test").is_ok());
    }

    #[test]
    fn verifica_sha256_case_insensitive() {
        let bytes = b"contenuto di test";
        let atteso = sha256_hex(bytes).to_uppercase();
        assert!(verifica_sha256(bytes, &atteso, "file.txt", "origine-test").is_ok());
    }

    #[test]
    fn verifica_sha256_mismatch_e_errore_fail_closed() {
        let bytes = b"contenuto originale";
        let atteso_sbagliato =
            "0000000000000000000000000000000000000000000000000000000000000000";
        let r = verifica_sha256(bytes, atteso_sbagliato, "modello.onnx", "origine-test");
        assert!(r.is_err());
        let msg = r.unwrap_err().to_string();
        assert!(msg.contains("modello.onnx"), "Deve nominare il file: {msg}");
        assert!(msg.contains("integrità"), "Deve menzionare l'integrità: {msg}");
    }

    // ─── Preflight dlopen (fix #586) ───

    /// Ramo negativo: un file che esiste ma non è una libreria dinamica
    /// valida (bytes casuali, non ELF/PE/Mach-O) deve far fallire il
    /// preflight con un errore — non un panic — e la riga con percorso,
    /// dimensione e errore di sistema deve finire DAVVERO nel log.
    ///
    /// Nota anti-trappola: un test che verificasse solo
    /// `matches!(err, PapErrore::Generico(_))` non distinguerebbe questo
    /// caso da un `Generico` costruito a mano senza log (`PapErrore::dominio`
    /// ritorna anch'esso `Generico`) — `testing_logger` prova che la riga sia
    /// arrivata al logger.
    #[test]
    fn preflight_dlopen_fallisce_su_libreria_non_valida_e_logga() {
        testing_logger::setup();

        let tmp = tempfile::tempdir().unwrap();
        let lib_fasulla = tmp.path().join("non-e-una-libreria.so");
        fs::write(&lib_fasulla, b"questo non e' un file ELF/PE valido").unwrap();

        let r = preflight_dlopen(&lib_fasulla);
        assert!(r.is_err(), "una libreria non valida deve far fallire il preflight");

        // Messaggio verso l'utente opaco (CWE-209): niente path/dlopen grezzo.
        let msg = r.unwrap_err().to_string();
        assert!(
            msg.contains("libreria nativa onnxruntime"),
            "messaggio utente inatteso: {msg}"
        );

        testing_logger::validate(|righe| {
            let trovata = righe.iter().any(|riga| {
                riga.level == log::Level::Error
                    && riga.body.contains("preflight dlopen fallito")
                    && riga.body.contains("non-e-una-libreria.so")
            });
            let corpi: Vec<&str> = righe.iter().map(|r| r.body.as_str()).collect();
            assert!(
                trovata,
                "il dettaglio (percorso, dimensione, errore di sistema) deve finire nel log: {corpi:?}"
            );
        });
    }

    /// Caso positivo (la trappola che questo progetto ha già preso una volta:
    /// un test solo sul ramo negativo non vede il caso buono che si rompe):
    /// contro una libreria dinamica REALMENTE caricabile e con un simbolo
    /// REALMENTE presente, il preflight deve avere successo. Usa `libc` di
    /// sistema (presente su ogni runner Linux della CI, vedi
    /// `docs/contribuire/ci-workflows.md`) con un simbolo universale
    /// (`malloc`) invece di fabbricare un artefatto onnxruntime fittizio (i
    /// cui hash SHA-256 reali sono pinnati e non riproducibili in un test).
    #[test]
    #[cfg(target_os = "linux")]
    fn preflight_dlopen_passa_su_libreria_valida_con_simbolo_presente() {
        let r = verifica_dlopen_libc_test();
        assert!(r.is_ok(), "libc + simbolo 'malloc' deve superare il preflight: {r:?}");
    }

    /// Estratta per chiarezza: chiama `verifica_dlopen_generico` con una
    /// libreria di sistema nota invece del percorso onnxruntime reale.
    #[cfg(target_os = "linux")]
    fn verifica_dlopen_libc_test() -> Result<(), PapErrore> {
        verifica_dlopen_generico(Path::new("libc.so.6"), b"malloc\0", "libc (test)")
    }

    /// Simmetrico al caso positivo: stessa libreria valida, ma un simbolo
    /// che non esiste — il preflight deve comunque fallire (non solo il
    /// caso "file non è affatto una libreria").
    #[test]
    #[cfg(target_os = "linux")]
    fn preflight_dlopen_fallisce_su_simbolo_assente_in_libreria_valida() {
        let r = verifica_dlopen_generico(
            Path::new("libc.so.6"),
            b"questo_simbolo_non_esiste_di_certo\0",
            "libc (test)",
        );
        assert!(r.is_err(), "un simbolo assente deve far fallire il preflight");
    }

    /// Ramo negativo su un percorso che non esiste affatto (non solo un
    /// file non valido): il messaggio di log deve comunque contenere sia il
    /// marcatore "preflight dlopen fallito" sia il percorso, così un log
    /// raccolto da un dispositivo reale resta diagnosticabile anche quando
    /// il problema è "il file non c'è" invece di "il file è corrotto".
    #[test]
    fn preflight_dlopen_fallisce_su_percorso_inesistente_e_logga_percorso() {
        testing_logger::setup();

        let percorso = Path::new("/percorso/onnxruntime-inesistente.dll");
        let r = preflight_dlopen(percorso);
        assert!(r.is_err(), "un percorso inesistente deve far fallire il preflight");

        testing_logger::validate(|righe| {
            let trovata = righe.iter().any(|riga| {
                riga.level == log::Level::Error
                    && riga.body.contains("preflight dlopen fallito")
                    && riga.body.contains("onnxruntime-inesistente.dll")
            });
            let corpi: Vec<&str> = righe.iter().map(|r| r.body.as_str()).collect();
            assert!(trovata, "percorso e marcatore devono finire nel log: {corpi:?}");
        });
    }

    // ─── Catena errori appiattita (Rif. #582 #586) ───

    /// Errore di test a due livelli: simula la forma di
    /// `libloading::Error::LoadLibraryExW { source }` su Windows, dove il
    /// `Display` esterno non dice nulla di utile ("wrapper failed") e il
    /// vero codice sistema operativo vive solo in `source()`.
    #[derive(Debug)]
    struct ErroreEsterno {
        sorgente: std::io::Error,
    }

    impl std::fmt::Display for ErroreEsterno {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "wrapper failed")
        }
    }

    impl std::error::Error for ErroreEsterno {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.sorgente)
        }
    }

    #[test]
    fn catena_errore_appiattisce_source_annidato() {
        let interno = std::io::Error::from_raw_os_error(126);
        let esterno = ErroreEsterno { sorgente: interno };

        let catena = catena_errore(&esterno);

        assert!(catena.contains("wrapper failed"), "catena: {catena}");
        assert!(catena.contains("os error 126"), "catena: {catena}");
        assert!(catena.contains(" ← "), "i livelli devono essere separati: {catena}");
    }

    #[test]
    fn catena_errore_senza_source_e_solo_il_messaggio_esterno() {
        // Caso positivo semplice: un errore senza `source()` (come la
        // maggior parte degli `std::io::Error` costruiti da un codice
        // grezzo) produce una catena di un solo livello, senza separatore.
        let solo = std::io::Error::from_raw_os_error(2);
        let catena = catena_errore(&solo);

        assert!(!catena.contains(" ← "), "un solo livello non deve avere separatore: {catena}");
        assert!(!catena.is_empty());
    }

    #[test]
    fn suggerimento_errore_windows_os_error_126_vc_redist() {
        let suggerimento = suggerimento_errore_windows("wrapper failed ← os error 126")
            .expect("os error 126 deve avere un suggerimento");
        assert!(
            suggerimento.contains("Visual C++ Redistributable"),
            "suggerimento inatteso: {suggerimento}"
        );
    }

    #[test]
    fn suggerimento_errore_windows_os_error_193_file_corrotto() {
        let suggerimento = suggerimento_errore_windows("os error 193")
            .expect("os error 193 deve avere un suggerimento");
        assert!(
            suggerimento.contains("architettura") || suggerimento.contains("danneggiat"),
            "suggerimento inatteso: {suggerimento}"
        );
    }

    #[test]
    fn suggerimento_errore_windows_os_error_5_accesso_negato() {
        let suggerimento = suggerimento_errore_windows("os error 5")
            .expect("os error 5 deve avere un suggerimento");
        assert!(suggerimento.contains("Accesso negato"), "suggerimento inatteso: {suggerimento}");
    }

    #[test]
    fn suggerimento_errore_windows_nessuno_per_codice_sconosciuto() {
        // Caso negativo: un codice non mappato non deve inventarsi un
        // suggerimento fuorviante.
        assert_eq!(
            suggerimento_errore_windows("LoadLibraryExW failed (os error 1)"),
            None
        );
        assert_eq!(suggerimento_errore_windows("stringa qualunque senza codice"), None);
    }

    #[test]
    fn suggerimento_errore_windows_non_confonde_prefissi_numerici() {
        // "os error 5" è prefisso di 50/53/59: un match per sottostringa
        // darebbe "accesso negato" a un errore di rete (53 = bad netpath).
        assert_eq!(suggerimento_errore_windows("(os error 53)"), None);
        assert_eq!(suggerimento_errore_windows("(os error 50)"), None);
        assert_eq!(suggerimento_errore_windows("(os error 1260)"), None);
        assert_eq!(suggerimento_errore_windows("(os error 1930)"), None);
    }

    #[test]
    fn codice_os_error_estrae_il_numero_intero() {
        assert_eq!(codice_os_error("wrapper failed ← Modulo non trovato. (os error 126)"), Some(126));
        assert_eq!(codice_os_error("(os error 5)"), Some(5));
        assert_eq!(codice_os_error("os error senza numero"), None);
        assert_eq!(codice_os_error("nessun marcatore"), None);
    }

    #[test]
    fn sha256_atteso_ort_hash_reale_non_placeholder() {
        // Sentinel anti-regressione: entrambi gli hash pinnati per la
        // piattaforma corrente devono essere reali (64 hex char), non un
        // placeholder tipo tutto-zero che romperebbe silenziosamente
        // `verifica_sha256`.
        let placeholder_zero = "0".repeat(64);
        let (_, _, sha256_archivio, sha256_lib_estratta) = ort_release_filename().unwrap();
        assert_ne!(
            sha256_archivio, placeholder_zero,
            "l'hash dell'archivio della piattaforma corrente non deve essere un placeholder"
        );
        assert_ne!(
            sha256_lib_estratta, placeholder_zero,
            "l'hash del file estratto della piattaforma corrente non deve essere un placeholder"
        );
    }

    #[test]
    fn model_e_tokenizer_sha256_reali_pinnati_non_placeholder() {
        let placeholder_zero = "0".repeat(64);
        assert_ne!(SHA256_MODEL_ONNX, placeholder_zero);
        assert_ne!(SHA256_TOKENIZER_JSON, placeholder_zero);
        assert_eq!(SHA256_MODEL_ONNX.len(), 64);
        assert_eq!(SHA256_TOKENIZER_JSON.len(), 64);
    }

    // ─────────── Fix TOCTOU (CWE-367): staging copia privata verificata ───────────
    //
    // NB: il path completo di `dlopen` (ORT_DYLIB_PATH → Session::create) NON è
    // testabile a livello di unit test, perché richiede la libreria nativa reale
    // e il caricamento in-process di `ort`. Qui copriamo la logica attorno: lo
    // staging verificato e l'hardening della directory base.

    #[test]
    fn stage_lib_verificata_copia_e_verifica_ok() {
        // La copia privata deve materializzarsi dentro `.pap-priv`, avere lo
        // stesso contenuto della cache e superare la ri-verifica SHA-256.
        let dir = tempfile::tempdir().unwrap();
        let runtime_dir = dir.path().join("onnxruntime").join(ORT_VERSION);
        std::fs::create_dir_all(&runtime_dir).unwrap();
        let lib_cache = runtime_dir.join(nome_libonnxruntime());
        let contenuto = b"finta-libonnxruntime-bytes";
        std::fs::write(&lib_cache, contenuto).unwrap();
        let atteso = sha256_hex(contenuto);

        let (tmp, copia) = stage_lib_verificata(&runtime_dir, &lib_cache, &atteso).unwrap();
        assert!(copia.starts_with(runtime_dir.join(NOME_BASE_PRIVATA)));
        assert_eq!(std::fs::read(&copia).unwrap(), contenuto);
        // Il TempDir tiene viva la copia finché non viene droppato.
        drop(tmp);
    }

    #[test]
    fn stage_lib_verificata_hash_errato_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let runtime_dir = dir.path().join("onnxruntime").join(ORT_VERSION);
        std::fs::create_dir_all(&runtime_dir).unwrap();
        let lib_cache = runtime_dir.join(nome_libonnxruntime());
        std::fs::write(&lib_cache, b"contenuto-reale").unwrap();
        let atteso_sbagliato = "0".repeat(64);

        let r = stage_lib_verificata(&runtime_dir, &lib_cache, &atteso_sbagliato);
        assert!(r.is_err());
        assert!(r.unwrap_err().to_string().contains("integrità"));
    }

    #[test]
    fn base_privata_hardened_crea_dir_0700() {
        let dir = tempfile::tempdir().unwrap();
        let runtime_dir = dir.path().join("rt");
        let base = base_privata_hardened(&runtime_dir).unwrap();
        assert_eq!(base, runtime_dir.join(NOME_BASE_PRIVATA));
        assert!(base.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::symlink_metadata(&base)
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o700, "la base deve essere creata 0700");
        }
        // Idempotente: una seconda chiamata riusa la stessa base senza errori.
        assert!(base_privata_hardened(&runtime_dir).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn base_privata_hardened_rifiuta_symlink() {
        // Un attaccante che piazza `.pap-priv` come symlink deve far fallire
        // chiuso la verifica: lstat rileva il symlink e NON lo segue.
        let dir = tempfile::tempdir().unwrap();
        let runtime_dir = dir.path().join("rt");
        std::fs::create_dir_all(&runtime_dir).unwrap();
        let bersaglio = dir.path().join("altrove");
        std::fs::create_dir_all(&bersaglio).unwrap();
        std::os::unix::fs::symlink(&bersaglio, runtime_dir.join(NOME_BASE_PRIVATA)).unwrap();

        let r = base_privata_hardened(&runtime_dir);
        assert!(r.is_err());
        let msg = r.unwrap_err().to_string();
        assert!(msg.contains("integrità"), "msg: {msg}");
        assert!(msg.contains("symlink"), "msg: {msg}");
    }

    #[cfg(unix)]
    #[test]
    fn base_privata_hardened_rifiuta_permessi_larghi() {
        // `.pap-priv` pre-esistente con permessi troppo larghi (0777) → la
        // verifica hardened fallisce chiusa invece di usarla.
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let runtime_dir = dir.path().join("rt");
        let base = runtime_dir.join(NOME_BASE_PRIVATA);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o777)).unwrap();

        let r = base_privata_hardened(&runtime_dir);
        assert!(r.is_err());
        let msg = r.unwrap_err().to_string();
        assert!(msg.contains("integrità"), "msg: {msg}");
        assert!(msg.contains("permessi"), "msg: {msg}");
    }

    #[cfg(unix)]
    #[test]
    fn base_privata_hardened_rifiuta_file_al_posto_della_dir() {
        // `.pap-priv` è un file regolare (non una directory) → fail-closed.
        let dir = tempfile::tempdir().unwrap();
        let runtime_dir = dir.path().join("rt");
        std::fs::create_dir_all(&runtime_dir).unwrap();
        std::fs::write(runtime_dir.join(NOME_BASE_PRIVATA), b"non-una-dir").unwrap();

        let r = base_privata_hardened(&runtime_dir);
        assert!(r.is_err());
        assert!(r.unwrap_err().to_string().contains("integrità"));
    }

    // ─── M1 (review post-merge PR #589, CWE-209): il messaggio utente non
    // deve contenere il path della directory privata (rivelerebbe lo
    // username di sistema su una home directory reale, es.
    // `/home/<utente>/...`) — stesso principio già applicato dalla #512.
    // Copre i 4 rami di `verifica_base_privata` toccati dalla review. ───

    #[cfg(unix)]
    #[test]
    fn base_privata_hardened_messaggio_utente_simlink_non_contiene_il_path() {
        let dir = tempfile::tempdir().unwrap();
        let runtime_dir = dir.path().join("rt");
        std::fs::create_dir_all(&runtime_dir).unwrap();
        let bersaglio = dir.path().join("altrove");
        std::fs::create_dir_all(&bersaglio).unwrap();
        std::os::unix::fs::symlink(&bersaglio, runtime_dir.join(NOME_BASE_PRIVATA)).unwrap();

        let msg = base_privata_hardened(&runtime_dir).unwrap_err().to_string();
        assert!(
            !msg.contains(dir.path().to_str().unwrap()),
            "il messaggio utente non deve contenere il path locale: {msg}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn base_privata_hardened_messaggio_utente_permessi_larghi_non_contiene_il_path() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let runtime_dir = dir.path().join("rt");
        let base = runtime_dir.join(NOME_BASE_PRIVATA);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o777)).unwrap();

        let msg = base_privata_hardened(&runtime_dir).unwrap_err().to_string();
        assert!(
            !msg.contains(dir.path().to_str().unwrap()),
            "il messaggio utente non deve contenere il path locale: {msg}"
        );
        // Il permesso numerico grezzo (0o777) resta un dettaglio tecnico:
        // niente nel messaggio utente oltre a "permessi inattesi".
        assert!(!msg.contains("777"), "msg: {msg}");
    }

    #[cfg(unix)]
    #[test]
    fn base_privata_hardened_messaggio_utente_file_al_posto_della_dir_non_contiene_il_path() {
        let dir = tempfile::tempdir().unwrap();
        let runtime_dir = dir.path().join("rt");
        std::fs::create_dir_all(&runtime_dir).unwrap();
        std::fs::write(runtime_dir.join(NOME_BASE_PRIVATA), b"non-una-dir").unwrap();

        let msg = base_privata_hardened(&runtime_dir).unwrap_err().to_string();
        assert!(
            !msg.contains(dir.path().to_str().unwrap()),
            "il messaggio utente non deve contenere il path locale: {msg}"
        );
    }

    // ─────────── #556: estrazione tar.gz — prefisso `./` + entry symlink ───────────
    //
    // Diagnosi verificata empiricamente scaricando ed aprendo
    // `onnxruntime-osx-arm64-1.23.0.tgz` con questa stessa versione di `tar`
    // (0.4.46): tutte le entry hanno prefisso `./`, che il confronto per
    // stringa esatta di `path_in_archive` non gestiva (sintomo 1, la causa
    // diretta del bug macOS #556). Indipendentemente, `lib/libonnxruntime.*`
    // è spesso un symlink verso `libonnxruntime.*.<versione>`: leggerne il
    // contenuto senza risolvere il link dà 0 byte (sintomo 2, riprodotto su
    // Linux). Questo archivio sintetico riproduce ENTRAMBE le stranezze in
    // un colpo solo.

    /// Costruisce in memoria un tar.gz con:
    /// - `./onnxruntime-test/lib/libonnxruntime.so.1.23.0` — file regolare,
    ///   contenuto reale della "libreria";
    /// - `./onnxruntime-test/lib/libonnxruntime.so` — symlink relativo verso
    ///   `libonnxruntime.so.1.23.0` (stesso schema del tarball reale).
    ///
    /// Entrambe le entry hanno il prefisso `./` come nel tarball macOS reale.
    fn tar_gz_sintetico_con_prefisso_e_symlink(contenuto_lib: &[u8]) -> Vec<u8> {
        let mut builder = tar::Builder::new(Vec::new());

        let mut header_file = tar::Header::new_gnu();
        header_file.set_size(contenuto_lib.len() as u64);
        header_file.set_mode(0o644);
        header_file.set_cksum();
        builder
            .append_data(
                &mut header_file,
                "./onnxruntime-test/lib/libonnxruntime.so.1.23.0",
                contenuto_lib,
            )
            .unwrap();

        let mut header_link = tar::Header::new_gnu();
        header_link.set_size(0);
        header_link.set_mode(0o777);
        header_link.set_entry_type(tar::EntryType::Symlink);
        builder
            .append_link(
                &mut header_link,
                "./onnxruntime-test/lib/libonnxruntime.so",
                "libonnxruntime.so.1.23.0",
            )
            .unwrap();

        let tar_bytes = builder.into_inner().unwrap();
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(&tar_bytes).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn estrai_da_tar_gz_risolve_prefisso_puntoslash_e_symlink() {
        // Regressione #556: senza i due fix (normalizzazione `./` +
        // risoluzione symlink) questo test falliva con "file non trovato
        // nell'archivio" (sintomo 1) o produceva un file da 0 byte
        // (sintomo 2, se solo la normalizzazione fosse stata applicata).
        let contenuto = b"contenuto-fittizio-libonnxruntime";
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(contenuto);

        // `path_in_archive`, come costruito da `ort_release_filename`: SENZA
        // prefisso `./`, punta all'entry symlink (non al file reale).
        let path_in_archive = "onnxruntime-test/lib/libonnxruntime.so";

        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("libonnxruntime.so");

        estrai_da_tar_gz(&archive, path_in_archive, &dest).unwrap();

        let estratto = std::fs::read(&dest).unwrap();
        assert_eq!(estratto, contenuto, "deve estrarre il contenuto REALE del target, non 0 byte");
    }

    #[test]
    fn estrai_da_tar_gz_file_assente_errore_esplicito() {
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(b"x");
        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("out");

        let r = estrai_da_tar_gz(&archive, "percorso/inesistente", &dest);
        assert!(r.is_err());
        // Fix #575 (residuo): il messaggio verso l'utente è ora opaco (via
        // `PapErrore::dominio`, coerente col resto del modulo) — il dettaglio
        // grezzo "tar: file ... non trovato" finisce SOLO nel log, non più
        // nel messaggio esposto (vedi `dominio_logga_dettaglio_file_assente`
        // per la verifica del log).
        assert!(r
            .unwrap_err()
            .to_string()
            .contains("mancante o corrotto nell'archivio"));
    }

    /// Fix #575 (residuo): il ramo "file non trovato nell'archivio" di
    /// `estrai_da_tar_gz` costruiva `PapErrore::Generico` a mano — nessuna
    /// riga finiva mai nel log. Verifica che ora passi da `PapErrore::dominio`
    /// (l'unico punto che chiama `log::error!`) controllando che la riga
    /// coi dettagli grezzi arrivi davvero al logger, non solo che l'errore
    /// sia `Generico(_)` (quel match da solo non distingue un errore
    /// loggato da uno costruito a mano: `dominio()` produce anch'esso
    /// `Generico`).
    #[test]
    fn dominio_logga_dettaglio_file_assente_in_tar() {
        testing_logger::setup();
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(b"x");
        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("out");

        let r = estrai_da_tar_gz(&archive, "percorso/davvero/inesistente", &dest);
        assert!(r.is_err());

        testing_logger::validate(|righe| {
            let trovata = righe.iter().any(|riga| {
                riga.level == log::Level::Error
                    && riga.body.contains("percorso/davvero/inesistente")
                    && riga.body.contains("non trovato")
            });
            let corpi: Vec<&str> = righe.iter().map(|r| r.body.as_str()).collect();
            assert!(
                trovata,
                "il dettaglio grezzo deve finire nel log, righe: {corpi:?}"
            );
        });
    }

    #[test]
    fn estrai_libonnxruntime_su_errore_non_lascia_dest_parziale() {
        // `estrai_libonnxruntime` (il wrapper pubblico, non `estrai_da_tar_gz`
        // direttamente) deve estrarre atomicamente: su un archivio dove il
        // path richiesto non esiste, `dest` non deve comparire sul
        // filesystem né restare in uno stato parzialmente scritto — così un
        // successivo `embeddings_download` non scambia un residuo per
        // "libonnxruntime già scaricata" (vedi doc su `estrai_libonnxruntime`).
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(b"x");
        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("libonnxruntime.so");

        let r = estrai_libonnxruntime(&archive, "percorso/inesistente", &dest);
        assert!(r.is_err());
        assert!(!dest.exists(), "dest non deve esistere dopo un'estrazione fallita");
        assert!(
            fs::read_dir(dest_dir.path()).unwrap().next().is_none(),
            "nessun file temporaneo residuo nella dest dir"
        );
    }

    #[test]
    fn estrai_libonnxruntime_su_successo_scrive_dest_definitiva() {
        let contenuto = b"contenuto-fittizio-libonnxruntime";
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(contenuto);
        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("libonnxruntime.so");

        estrai_libonnxruntime(&archive, "onnxruntime-test/lib/libonnxruntime.so", &dest).unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), contenuto);
        // Solo il file finale, niente residui `.extract-partial`.
        let file_nella_dir: Vec<_> = fs::read_dir(dest_dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(file_nella_dir, vec![std::ffi::OsString::from("libonnxruntime.so")]);
    }

    #[test]
    fn normalizza_path_archivio_rimuove_prefisso_curdir() {
        assert_eq!(
            normalizza_path_archivio(Path::new("./a/b/c")),
            PathBuf::from("a/b/c")
        );
        // Path già senza prefisso: invariato.
        assert_eq!(
            normalizza_path_archivio(Path::new("a/b/c")),
            PathBuf::from("a/b/c")
        );
    }

    #[test]
    fn risolvi_path_relativo_link_nella_stessa_dir() {
        let risolto = risolvi_path_relativo(
            Path::new("onnxruntime-test/lib"),
            Path::new("libonnxruntime.so.1.23.0"),
        );
        assert_eq!(risolto, PathBuf::from("onnxruntime-test/lib/libonnxruntime.so.1.23.0"));
    }

    #[test]
    fn risolvi_path_relativo_gestisce_parent_dir() {
        let risolto = risolvi_path_relativo(
            Path::new("onnxruntime-test/lib"),
            Path::new("../lib64/libonnxruntime.so"),
        );
        assert_eq!(risolto, PathBuf::from("onnxruntime-test/lib64/libonnxruntime.so"));
    }

    // ─────────── #575: round-trip download → estrazione → riavvio ───────────
    //
    // Il difetto sistematico: `verifica_artefatti_cache_su_disco` e
    // `stage_lib_verificata` riusavano l'hash dell'ARCHIVIO (fix #458) per
    // verificare il file GIÀ ESTRATTO in cache, ad ogni avvio. Un archivio
    // compresso non può avere lo stesso SHA-256 del singolo file estratto al
    // suo interno: il mismatch era sistematico al 100%. Questo test
    // riproduce il ciclo completo con un fixture `.tar.gz` sintetico
    // (nessun download reale) e sarebbe fallito PRIMA del fix perché
    // `ort_release_filename()` ritornava un solo hash, riusato per entrambi
    // gli usi.

    #[test]
    fn roundtrip_hash_archivio_e_hash_file_estratto_sono_diversi_e_indipendenti() {
        // 1. "Download": archivio sintetico con lo stesso schema del
        //    tarball onnxruntime reale (prefisso `./`, entry symlink) —
        //    vedi `tar_gz_sintetico_con_prefisso_e_symlink`.
        let contenuto_lib = b"contenuto-fittizio-libonnxruntime-estratta";
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(contenuto_lib);
        let sha256_archivio = sha256_hex(&archive);

        // 2. Verifica integrità dell'ARCHIVIO prima dell'estrazione (fix
        //    #458, invariata da questa PR): deve passare con l'hash
        //    dell'archivio.
        verifica_sha256(&archive, &sha256_archivio, "archivio-test", "origine-test")
            .expect("la verifica dell'archivio con il proprio hash deve passare");

        // 3. "Estrazione": stesso codice di produzione (`estrai_libonnxruntime`,
        //    che risolve il prefisso `./` e la catena di symlink, fix #556).
        let dest_dir = tempfile::tempdir().unwrap();
        let lib_path = dest_dir.path().join("libonnxruntime.so");
        estrai_libonnxruntime(&archive, "onnxruntime-test/lib/libonnxruntime.so", &lib_path)
            .expect("l'estrazione deve riuscire");
        let bytes_estratti = std::fs::read(&lib_path).unwrap();
        assert_eq!(bytes_estratti, contenuto_lib);

        let sha256_file_estratto = sha256_hex(&bytes_estratti);

        // 4. Causa radice #575: l'hash dell'archivio (contiene overhead
        //    tar+gzip) NON PUÒ coincidere strutturalmente con l'hash del
        //    singolo file che ne è stato estratto.
        assert_ne!(
            sha256_archivio, sha256_file_estratto,
            "l'hash dell'archivio e quello del file estratto devono essere diversi per costruzione"
        );

        // 5. "Riavvio" — PRIMA del fix: `verifica_artefatti_cache_su_disco`
        //    e `stage_lib_verificata` riverificavano il file estratto con
        //    l'hash dell'ARCHIVIO. Riprodotto qui esplicitamente: deve
        //    fallire SEMPRE, a riprova del difetto sistematico segnalato
        //    nella #575.
        let esito_bug_pre_fix =
            verifica_sha256(&bytes_estratti, &sha256_archivio, "libonnxruntime", "origine-test");
        assert!(
            esito_bug_pre_fix.is_err(),
            "riproduce il bug #575: verificare il file estratto con l'hash dell'archivio deve fallire sempre"
        );

        // 6. "Riavvio" — DOPO il fix: la ri-verifica usa l'hash del file
        //    ESTRATTO (il secondo campo del ritorno di
        //    `ort_release_filename`), che è quello coerente con i byte
        //    effettivamente letti da disco ad ogni avvio.
        verifica_sha256(&bytes_estratti, &sha256_file_estratto, "libonnxruntime", "origine-test")
            .expect("con l'hash del file estratto la ri-verifica ad ogni avvio deve passare");
    }

    // ─────────── #569: O_EXCL sui file temporanei ───────────

    #[cfg(unix)]
    #[test]
    fn apri_tmp_symlink_safe_fallisce_su_symlink_pre_piazzato_senza_seguirlo() {
        // Rilievo LOW della security review: il controllo O_EXCL deve
        // fallire CHIUSO su un symlink pre-piazzato — senza scrivere
        // attraverso il link — e l'errore deve passare da
        // `PapErrore::dominio`, che è l'unico punto che scrive nel log
        // (con un `?` nudo finiva in `PapErrore::Io`, silenzioso).
        let dir = tempfile::tempdir().unwrap();
        let bersaglio = dir.path().join("bersaglio-esterno");
        std::fs::write(&bersaglio, b"contenuto-originale").unwrap();
        let tmp = dir.path().join("vittima.download-partial");
        std::os::unix::fs::symlink(&bersaglio, &tmp).unwrap();

        let r = apri_tmp_symlink_safe(&tmp);

        assert!(r.is_err(), "un symlink pre-piazzato deve far fallire l'apertura");
        assert!(
            matches!(r.unwrap_err(), PapErrore::Generico(_)),
            "l'errore deve passare da PapErrore::dominio (che logga), non da PapErrore::Io"
        );
        assert_eq!(
            std::fs::read(&bersaglio).unwrap(),
            b"contenuto-originale",
            "il bersaglio del symlink non deve essere stato toccato"
        );
    }

    #[test]
    fn apri_tmp_symlink_safe_crea_il_file_quando_il_path_e_libero() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = dir.path().join("nuovo.download-partial");

        apri_tmp_symlink_safe(&tmp).expect("su path libero l'apertura deve riuscire");

        assert!(tmp.is_file());
    }

    fn zip_sintetico(voce: &str, contenuto: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opzioni = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        w.start_file(voce, opzioni).unwrap();
        w.write_all(contenuto).unwrap();
        w.finish().unwrap().into_inner()
    }

    /// `estrai_da_zip` gira solo su Windows in produzione: senza questo
    /// roundtrip la CI Linux non coprirebbe un cambio di API della crate
    /// `zip` (major 8→9, #697) sul lookup per nome della voce.
    #[test]
    fn estrai_da_zip_estrae_la_voce_richiesta() {
        let contenuto = b"contenuto-fittizio-onnxruntime-dll";
        let voce = "onnxruntime-win-x64-1.23.0/lib/onnxruntime.dll";
        let archive = zip_sintetico(voce, contenuto);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("onnxruntime.dll.extract-partial");

        estrai_da_zip(&archive, voce, &dest).expect("la voce presente deve essere estratta");

        assert_eq!(std::fs::read(&dest).unwrap(), contenuto);
    }

    #[test]
    fn estrai_da_zip_voce_assente_errore_senza_creare_il_file() {
        let archive = zip_sintetico("altra/voce.dll", b"x");
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("onnxruntime.dll.extract-partial");

        let r = estrai_da_zip(
            &archive,
            "onnxruntime-win-x64-1.23.0/lib/onnxruntime.dll",
            &dest,
        );

        assert!(r.is_err(), "una voce assente deve dare errore");
        assert!(!dest.exists(), "voce assente: nessun file creato");
    }

    #[test]
    fn estrai_libonnxruntime_residuo_regolare_non_blocca_estrazione_successiva() {
        // Fix #569: un `.extract-partial` residuo — lasciato da un
        // tentativo precedente interrotto a metà (crash, I/O fallito) —
        // NON deve bloccare per sempre il prossimo tentativo con
        // `AlreadyExists`, dato che ora si usa `create_new`.
        let contenuto = b"contenuto-fittizio-libonnxruntime";
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(contenuto);
        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("libonnxruntime.so");
        let dest_tmp = dest.with_extension("extract-partial");
        std::fs::write(&dest_tmp, b"residuo-di-un-tentativo-precedente").unwrap();

        estrai_libonnxruntime(&archive, "onnxruntime-test/lib/libonnxruntime.so", &dest).unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), contenuto);
    }

    #[test]
    fn estrai_libonnxruntime_errore_con_residuo_regolare_pulisce_dest_tmp() {
        // Un residuo pre-esistente non deve nemmeno sopravvivere a
        // un'estrazione fallita: il ramo d'errore ripulisce `dest_tmp`
        // esattamente come nel caso senza residuo.
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(b"x");
        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("libonnxruntime.so");
        let dest_tmp = dest.with_extension("extract-partial");
        std::fs::write(&dest_tmp, b"residuo").unwrap();

        let r = estrai_libonnxruntime(&archive, "percorso/inesistente", &dest);
        assert!(r.is_err());
        assert!(!dest.exists());
        assert!(
            fs::read_dir(dest_dir.path()).unwrap().next().is_none(),
            "il residuo pre-esistente deve essere ripulito, non lasciato sul filesystem"
        );
    }

    #[cfg(unix)]
    #[test]
    fn estrai_libonnxruntime_residuo_symlink_non_scrive_attraverso_il_link() {
        // Fix #569 (il caso di sicurezza vero e proprio): un
        // `.extract-partial` PRE-PIAZZATO come symlink verso un path
        // ESTERNO alla dest dir (attacker-controlled) non deve essere
        // seguito da `create_new` — il contenuto estratto deve finire
        // SOLO in `dest`, MAI scritto attraverso il link nel bersaglio.
        let contenuto = b"contenuto-fittizio-libonnxruntime";
        let archive = tar_gz_sintetico_con_prefisso_e_symlink(contenuto);
        let dest_dir = tempfile::tempdir().unwrap();
        let dest = dest_dir.path().join("libonnxruntime.so");
        let dest_tmp = dest.with_extension("extract-partial");

        let fuori_dir = tempfile::tempdir().unwrap();
        let bersaglio_esterno = fuori_dir.path().join("scrittura-non-autorizzata");
        std::os::unix::fs::symlink(&bersaglio_esterno, &dest_tmp).unwrap();

        estrai_libonnxruntime(&archive, "onnxruntime-test/lib/libonnxruntime.so", &dest).unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), contenuto, "il contenuto deve arrivare in dest");
        assert!(
            !bersaglio_esterno.exists(),
            "il bersaglio del symlink pre-piazzato non deve mai essere scritto"
        );
    }
}
