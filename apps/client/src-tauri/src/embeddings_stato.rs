// Stato del caricamento del modello di embedding (#767).
//
// Pezzi:
// 1. Registro su disco (`<data_dir>/onnxruntime/stato-embeddings.json`) con
//    l'esito dell'ultima sonda o l'ultimo fallimento DETERMINISTICO, legato a
//    una chiave (versione app, versione ONNX Runtime, hash del modello): se
//    cambia uno dei tre, il registro non vale più e la sonda si rifà.
// 2. Fallimento «di sessione» (solo in memoria): timeout, errori di I/O del
//    genitore, errori del caricamento in-process. Evita la tempesta di
//    tentativi nella sessione corrente ma non condanna quelle future.
// 3. File sentinella `caricamento-in-corso`, scritto SOLO intorno al passo
//    nativo del caricamento in-process. Se all'avvio c'è ancora, l'app è
//    morta mentre caricava: si registra un fallimento e NON si riprova da
//    soli. Un'uscita ordinaria dell'app la rimuove.
// 4. Il flusso «assicura caricata» (single-flight) che li mette insieme, e
//    la variante non bloccante usata dalle ricerche: avvia il flusso su un
//    thread in background e risponde subito «si sta preparando».

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{MutexGuard, TryLockError};

use serde::{Deserialize, Serialize};

use crate::embeddings::{self, EmbeddingsState, ORT_VERSION, SHA256_MODEL_ONNX};
use crate::embeddings_sonda::{EsitoSonda, TIMEOUT_SONDA};
use crate::errore::PapErrore;

const NOME_FILE_STATO: &str = "stato-embeddings.json";
const NOME_SENTINELLA: &str = "caricamento-in-corso";
/// Quanti byte della sentinella si leggono al massimo.
const MAX_BYTE_SENTINELLA: u64 = 256;

/// Motivo registrato quando la sentinella è ancora presente all'avvio.
pub const MOTIVO_CHIUSURA_DURANTE_CARICAMENTO: &str =
    "L'app si è chiusa durante il caricamento del modello";

/// Motivo mostrato mentre il caricamento è in corso in background.
pub const MOTIVO_IN_PREPARAZIONE: &str =
    "Il modello di ricerca semantica si sta preparando: per ora la ricerca è testuale.";

const DETTAGLIO_ERRORE_IN_PROCESSO: &str =
    "Errore nel caricamento dentro l'app: i dettagli tecnici sono nel file di log (pap.log).";

// ─────────── Tipi persistiti ───────────

/// Chiave di validità del registro: se cambia, l'esito salvato è superato.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChiaveStato {
    pub versione_app: String,
    pub versione_ort: String,
    pub sha256_modello: String,
}

impl ChiaveStato {
    pub fn corrente() -> Self {
        Self {
            versione_app: env!("CARGO_PKG_VERSION").to_string(),
            versione_ort: ORT_VERSION.to_string(),
            sha256_modello: SHA256_MODEL_ONNX.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "esito", rename_all = "snake_case")]
pub enum EsitoSalvato {
    Ok {
        quando: String,
    },
    Fallito {
        motivo: String,
        dettaglio: Option<String>,
        quando: String,
        /// Il guasto è un problema di integrità dei file in cache: «Ripara»
        /// li riscarica. Assente nei file di stato scritti prima di questo
        /// campo: vale `false`.
        #[serde(default)]
        riparabile: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordStato {
    pub chiave: ChiaveStato,
    #[serde(flatten)]
    pub esito: EsitoSalvato,
}

/// Fallimento, in forma comoda per chi lo mostra.
#[derive(Debug, Clone, PartialEq)]
pub struct InfoFallimento {
    pub motivo: String,
    pub dettaglio: Option<String>,
    pub quando: String,
    /// Vedi `EsitoSalvato::Fallito::riparabile`.
    pub riparabile: bool,
}

// ─────────── Registro su disco ───────────

fn percorso_record(data_dir: &Path) -> PathBuf {
    data_dir.join("onnxruntime").join(NOME_FILE_STATO)
}

fn ora_iso_utc() -> String {
    let secondi = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    crate::debug_log::format_iso_utc(secondi)
}

/// Legge il registro. `None` se assente o illeggibile (in quel caso lo si
/// ignora con un avviso: è un file nostro, un suo danno non deve bloccare).
fn leggi_record(data_dir: &Path) -> Option<RecordStato> {
    let percorso = percorso_record(data_dir);
    let contenuto = match fs::read_to_string(&percorso) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            log::warn!("embeddings: registro di stato illeggibile, lo ignoro: {e}");
            return None;
        }
    };
    match serde_json::from_str(&contenuto) {
        Ok(r) => Some(r),
        Err(e) => {
            log::warn!("embeddings: registro di stato non valido, lo ignoro: {e}");
            None
        }
    }
}

/// Scrittura atomica: file temporaneo nella stessa cartella (creato con
/// `create_new`, che non segue symlink pre-piazzati) + `rename`.
fn scrivi_record(data_dir: &Path, record: &RecordStato) -> Result<(), PapErrore> {
    let percorso = percorso_record(data_dir);
    let cartella = percorso
        .parent()
        .ok_or_else(|| PapErrore::Generico("percorso del registro non valido".into()))?;
    fs::create_dir_all(cartella)
        .map_err(|e| PapErrore::dominio("Impossibile salvare lo stato del modello di embedding.", e))?;
    let tmp = cartella.join(format!("{NOME_FILE_STATO}.tmp-{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let dati = serde_json::to_vec_pretty(record)?;
    let mut file = embeddings::apri_tmp_symlink_safe(&tmp)?;
    let scritto = file
        .write_all(&dati)
        .and_then(|()| file.sync_all())
        .and_then(|()| {
            drop(file);
            fs::rename(&tmp, &percorso)
        });
    if let Err(e) = scritto {
        let _ = fs::remove_file(&tmp);
        return Err(PapErrore::dominio("Impossibile salvare lo stato del modello di embedding.", e));
    }
    Ok(())
}

/// Registro valido per la versione corrente (chiave identica), altrimenti `None`.
fn record_valido(data_dir: &Path) -> Option<RecordStato> {
    leggi_record(data_dir).filter(|r| r.chiave == ChiaveStato::corrente())
}

/// `true` se esiste un esito OK della sonda per la chiave corrente.
pub fn sonda_valida(data_dir: &Path) -> bool {
    matches!(
        record_valido(data_dir),
        Some(RecordStato { esito: EsitoSalvato::Ok { .. }, .. })
    )
}

/// Fallimento persistito e ancora valido (chiave corrente), se c'è.
pub fn fallimento_attivo(data_dir: &Path) -> Option<InfoFallimento> {
    match record_valido(data_dir)?.esito {
        EsitoSalvato::Fallito { motivo, dettaglio, quando, riparabile } => {
            Some(InfoFallimento { motivo, dettaglio, quando, riparabile })
        }
        EsitoSalvato::Ok { .. } => None,
    }
}

/// Fallimento da mostrare: quello di sessione (in memoria) o quello persistito.
pub fn fallimento_corrente(rt_state: &EmbeddingsState, data_dir: &Path) -> Option<InfoFallimento> {
    let sessione = rt_state
        .fallimento_sessione
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    sessione.or_else(|| fallimento_attivo(data_dir))
}

fn registra_ok(data_dir: &Path) {
    let record = RecordStato {
        chiave: ChiaveStato::corrente(),
        esito: EsitoSalvato::Ok { quando: ora_iso_utc() },
    };
    if let Err(e) = scrivi_record(data_dir, &record) {
        log::warn!("embeddings: esito della sonda non salvato (si rifarà): {e}");
    }
}

fn log_fallimento(motivo: &str, dettaglio: Option<&str>, persistente: bool) {
    log::warn!(
        "embeddings: caricamento del modello fallito ({}) — motivo: {motivo}{}",
        if persistente { "persistito su disco" } else { "solo per questa sessione" },
        dettaglio.map(|d| format!(" — dettaglio: {d}")).unwrap_or_default()
    );
}

/// Registra un fallimento DETERMINISTICO su disco (valido finché non cambia
/// la chiave o l'utente preme «Riprova») e ritorna l'errore da mostrare.
fn registra_fallito(
    data_dir: &Path,
    motivo: String,
    dettaglio: Option<String>,
    riparabile: bool,
) -> PapErrore {
    log_fallimento(&motivo, dettaglio.as_deref(), true);
    let record = RecordStato {
        chiave: ChiaveStato::corrente(),
        esito: EsitoSalvato::Fallito {
            riparabile,
            motivo: motivo.clone(),
            dettaglio,
            quando: ora_iso_utc(),
        },
    };
    if let Err(e) = scrivi_record(data_dir, &record) {
        log::warn!("embeddings: fallimento non salvato su disco: {e}");
    }
    PapErrore::Generico(motivo)
}

/// Registra un fallimento forse TRANSITORIO (timeout, I/O): solo in memoria,
/// così in questa sessione non c'è tempesta di tentativi ma al prossimo
/// avvio si riprova da soli.
fn registra_fallito_sessione(
    rt_state: &EmbeddingsState,
    motivo: String,
    dettaglio: Option<String>,
    riparabile: bool,
) -> PapErrore {
    log_fallimento(&motivo, dettaglio.as_deref(), false);
    *rt_state
        .fallimento_sessione
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(InfoFallimento {
        riparabile,
        motivo: motivo.clone(),
        dettaglio,
        quando: ora_iso_utc(),
    });
    PapErrore::Generico(motivo)
}

fn cancella_record(data_dir: &Path) {
    match fs::remove_file(percorso_record(data_dir)) {
        Ok(()) => log::info!("embeddings: stato persistito azzerato"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => log::warn!("embeddings: impossibile azzerare lo stato persistito: {e}"),
    }
}

/// Azzera sia il fallimento di sessione sia il registro su disco.
fn azzera_fallimenti(rt_state: &EmbeddingsState, data_dir: &Path) {
    *rt_state
        .fallimento_sessione
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = None;
    cancella_record(data_dir);
}

/// Dopo una riparazione dei file: azzera fallimenti di sessione, esito
/// persistito (anche un OK: gli artefatti sono cambiati, la sonda si rifà) e
/// sentinella.
pub(crate) fn azzera_per_ripristino(rt_state: &EmbeddingsState, data_dir: &Path) {
    azzera_fallimenti(rt_state, data_dir);
    let _ = fs::remove_file(percorso_sentinella(data_dir));
}

/// Azzera i fallimenti (di sessione e persistito) se ce n'è uno; un OK della
/// sonda resta. Usata dal download riuscito.
pub fn cancella_se_fallito(rt_state: &EmbeddingsState, data_dir: &Path) {
    if fallimento_corrente(rt_state, data_dir).is_some() {
        log::info!("embeddings: download riuscito, il fallimento precedente viene azzerato");
        *rt_state
            .fallimento_sessione
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = None;
        if fallimento_attivo(data_dir).is_some() {
            cancella_record(data_dir);
        }
    }
}

// ─────────── Sentinella ───────────

fn percorso_sentinella(data_dir: &Path) -> PathBuf {
    embeddings::percorso_runtime_dir_in(data_dir).join(NOME_SENTINELLA)
}

/// Sentinella RAII: il file esiste finché dura il passo nativo del
/// caricamento. Il `Drop` la rimuove dopo un successo o un errore pulito; un
/// crash o un abort (`panic = "abort"`) non eseguono il `Drop` e la lasciano.
pub(crate) struct Sentinella {
    percorso: PathBuf,
}

impl Sentinella {
    /// Crea la sentinella senza seguire symlink (coerente col fix #569):
    /// prima toglie qualunque voce esistente (un symlink viene rimosso, non
    /// seguito), poi crea con `create_new`.
    pub(crate) fn crea(data_dir: &Path) -> Option<Self> {
        let percorso = percorso_sentinella(data_dir);
        if let Some(cartella) = percorso.parent() {
            let _ = fs::create_dir_all(cartella);
        }
        let _ = fs::remove_file(&percorso);
        let contenuto = format!("pid={}\nquando={}\n", std::process::id(), ora_iso_utc());
        let scritta = embeddings::apri_tmp_symlink_safe(&percorso)
            .and_then(|mut f| f.write_all(contenuto.as_bytes()).map_err(PapErrore::from));
        match scritta {
            Ok(()) => Some(Self { percorso }),
            Err(e) => {
                log::warn!("embeddings: sentinella di caricamento non scritta: {e}");
                let _ = fs::remove_file(&percorso);
                None
            }
        }
    }
}

impl Drop for Sentinella {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.percorso);
    }
}

/// Legge `pid` e `quando` dalla sentinella, ammettendo solo caratteri attesi.
fn dettaglio_da_sentinella(contenuto: &str) -> String {
    let valore = |chiave: &str| {
        contenuto
            .lines()
            .find_map(|r| r.strip_prefix(chiave))
            .map(str::trim)
            .map(str::to_owned)
    };
    let pid = valore("pid=")
        .filter(|p| !p.is_empty() && p.len() <= 10 && p.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or_else(|| "sconosciuto".into());
    let quando = valore("quando=")
        .filter(|q| {
            q.len() <= 32 && q.chars().all(|c| c.is_ascii_digit() || matches!(c, '-' | ':' | 'T' | 'Z'))
        })
        .unwrap_or_else(|| "sconosciuto".into());
    format!("Processo {pid}, caricamento avviato il {quando}")
}

/// Se la sentinella è presente, il caricamento precedente non è terminato
/// (l'app è morta): la rimuove, registra il fallimento e lo ritorna.
/// Da chiamare solo quando nessun caricamento è in corso (all'avvio, o col
/// turno del single-flight in mano). Una sentinella che non è un file
/// regolare (symlink, cartella) viene scartata senza essere letta.
pub fn riconcilia_sentinella(data_dir: &Path) -> Option<InfoFallimento> {
    let percorso = percorso_sentinella(data_dir);
    let meta = fs::symlink_metadata(&percorso).ok()?;
    if !meta.file_type().is_file() {
        log::warn!("embeddings: la sentinella non è un file regolare, la scarto");
        let _ = fs::remove_file(&percorso);
        return None;
    }
    let mut grezzo = Vec::new();
    let letto = fs::File::open(&percorso).and_then(|f| f.take(MAX_BYTE_SENTINELLA).read_to_end(&mut grezzo));
    let _ = fs::remove_file(&percorso);
    if let Err(e) = letto {
        log::warn!("embeddings: sentinella illeggibile ({e})");
    }
    let dettaglio = dettaglio_da_sentinella(&String::from_utf8_lossy(&grezzo));
    log::warn!("embeddings: trovata la sentinella di un caricamento interrotto ({dettaglio})");
    let _ = registra_fallito(
        data_dir,
        MOTIVO_CHIUSURA_DURANTE_CARICAMENTO.to_string(),
        Some(dettaglio),
        false,
    );
    fallimento_attivo(data_dir)
}

/// Uscita ordinaria dell'app (`RunEvent::Exit`): se un caricamento è ancora in
/// corso la sentinella va tolta, altrimenti al prossimo avvio un normale
/// «Esci» verrebbe scambiato per un crash.
pub fn rimuovi_sentinella_in_uscita(data_dir: &Path) {
    if fs::remove_file(percorso_sentinella(data_dir)).is_ok() {
        log::info!("embeddings: uscita ordinaria durante il caricamento, sentinella rimossa");
    }
}

// ─────────── Flusso «assicura caricata» ───────────

/// Crea la guardia (sentinella) intorno al passo nativo.
pub(crate) type CreaGuardia<'a> = &'a dyn Fn() -> Option<Sentinella>;

/// Passi eseguibili, iniettabili per i test (la sonda reale rilancia
/// l'eseguibile, il caricamento reale richiede un vero modello ONNX).
pub(crate) struct PassiCaricamento<'a> {
    pub sonda: &'a dyn Fn() -> EsitoSonda,
    /// Prepara, apre la guardia solo intorno al passo nativo, carica e
    /// installa il modello nello state.
    pub carica: &'a dyn Fn(CreaGuardia<'_>) -> Result<(), PapErrore>,
}

/// Esegue `f` con i passi REALI (sonda in processo figlio, caricamento
/// in-process con sentinella stretta). Unico punto che li costruisce.
fn con_passi_reali<R>(
    rt_state: &EmbeddingsState,
    data_dir: &Path,
    f: impl FnOnce(&PassiCaricamento<'_>) -> R,
) -> R {
    let sonda = || crate::embeddings_sonda::sonda_reale(data_dir);
    let carica = |crea_guardia: CreaGuardia<'_>| {
        let preparato = embeddings::prepara_caricamento(data_dir)?;
        let guardia = crea_guardia();
        let modello = preparato.avvia_nativo()?;
        drop(guardia);
        embeddings::installa_modello(rt_state, modello);
        Ok(())
    };
    f(&PassiCaricamento { sonda: &sonda, carica: &carica })
}

/// Flusso reale (bloccante). `azzera`: «Riprova» — scarta fallimenti e
/// sentinella prima.
pub(crate) fn assicura_caricata(
    rt_state: &EmbeddingsState,
    data_dir: &Path,
    azzera: bool,
) -> Result<bool, PapErrore> {
    con_passi_reali(rt_state, data_dir, |passi| {
        assicura_caricata_con(rt_state, data_dir, azzera, passi)
    })
}

fn errore_da_fallimento(f: &InfoFallimento) -> PapErrore {
    PapErrore::Generico(f.motivo.clone())
}

/// Ritorna `Ok(true)` se ha appena caricato, `Ok(false)` se era già caricata.
///
/// Con un fallimento ricordato ritorna subito l'errore, senza hash, staging
/// né sonda. Il turno (`flusso`) si prende con `try_lock`: se un altro thread
/// sta già caricando, questo chiamante risponde subito invece di aspettare.
pub(crate) fn assicura_caricata_con(
    rt_state: &EmbeddingsState,
    data_dir: &Path,
    azzera: bool,
    passi: &PassiCaricamento<'_>,
) -> Result<bool, PapErrore> {
    if embeddings::session_caricata(rt_state) {
        return Ok(false);
    }
    embeddings::controlla_presenza_su_disco(data_dir)?;
    if !azzera {
        if let Some(f) = fallimento_corrente(rt_state, data_dir) {
            return Err(errore_da_fallimento(&f));
        }
    }

    let _turno = match rt_state.flusso.try_lock() {
        Ok(turno) => turno,
        Err(TryLockError::Poisoned(p)) => p.into_inner(),
        Err(TryLockError::WouldBlock) => {
            return Err(PapErrore::Generico(
                "Il modello è già in caricamento: riprova tra qualche istante.".into(),
            ))
        }
    };
    carica_col_turno(rt_state, data_dir, azzera, passi)
}

/// Prende il turno del flusso (download, «Ripara», «Riprova», caricamento)
/// senza attendere. Se un altro lavoro è in corso rifiuta con un messaggio
/// chiaro, invece di mettersi in coda.
pub(crate) fn prendi_turno(rt_state: &EmbeddingsState) -> Result<MutexGuard<'_, ()>, PapErrore> {
    match rt_state.flusso.try_lock() {
        Ok(turno) => Ok(turno),
        Err(TryLockError::Poisoned(p)) => Ok(p.into_inner()),
        Err(TryLockError::WouldBlock) => Err(PapErrore::Generico(
            "Caricamento del modello in corso: riprova tra qualche istante.".into(),
        )),
    }
}

/// Come `assicura_caricata` per il chiamante che HA GIÀ il turno (la
/// riparazione scarica e poi carica senza lasciarlo: nessuna finestra in cui
/// un caricamento in background possa inserirsi).
pub(crate) fn assicura_caricata_col_turno(
    rt_state: &EmbeddingsState,
    data_dir: &Path,
    azzera: bool,
) -> Result<bool, PapErrore> {
    embeddings::controlla_presenza_su_disco(data_dir)?;
    con_passi_reali(rt_state, data_dir, |passi| carica_col_turno(rt_state, data_dir, azzera, passi))
}

/// Corpo del flusso, col turno già in mano.
fn carica_col_turno(
    rt_state: &EmbeddingsState,
    data_dir: &Path,
    azzera: bool,
    passi: &PassiCaricamento<'_>,
) -> Result<bool, PapErrore> {
    // Ricontrollo col turno in mano: un altro thread può aver finito nel frattempo.
    if embeddings::session_caricata(rt_state) {
        return Ok(false);
    }

    if azzera {
        log::info!("embeddings: azzero fallimenti e sentinella prima di riprovare");
        azzera_fallimenti(rt_state, data_dir);
        let _ = fs::remove_file(percorso_sentinella(data_dir));
    } else {
        if let Some(f) = fallimento_corrente(rt_state, data_dir) {
            return Err(errore_da_fallimento(&f));
        }
        if let Some(f) = riconcilia_sentinella(data_dir) {
            return Err(errore_da_fallimento(&f));
        }
    }

    if !sonda_valida(data_dir) {
        esegui_sonda_e_registra(rt_state, data_dir, passi)?;
    }

    log::info!("embeddings: caricamento del modello nel processo dell'app");
    let crea_guardia = || Sentinella::crea(data_dir);
    match (passi.carica)(&crea_guardia) {
        Ok(()) => {
            log::info!("embeddings: modello caricato");
            Ok(true)
        }
        // Errore pulito dopo una sonda riuscita: può essere transitorio
        // (copia, I/O). Si ricorda solo per questa sessione.
        Err(e) => Err(registra_fallito_sessione(
            rt_state,
            e.to_string(),
            Some(DETTAGLIO_ERRORE_IN_PROCESSO.to_string()),
            embeddings::e_errore_riparabile(&e),
        )),
    }
}

/// Esegue la sonda, ne registra l'esito e logga ogni caso. `Err` se fallita.
///
/// Persistono su disco solo i fallimenti deterministici: crash del figlio ed
/// errore pulito riportato dal figlio. Timeout ed errori del genitore restano
/// in memoria: al prossimo avvio la sonda si rifà.
fn esegui_sonda_e_registra(
    rt_state: &EmbeddingsState,
    data_dir: &Path,
    passi: &PassiCaricamento<'_>,
) -> Result<(), PapErrore> {
    log::info!(
        "embeddings: sonda del modello in un processo figlio (timeout {}s)",
        TIMEOUT_SONDA.as_secs()
    );
    let esito = (passi.sonda)();
    let (motivo, dettaglio, persistente, ha_lasciato_copie, riparabile) = match esito {
        EsitoSonda::Ok => {
            log::info!("embeddings: sonda riuscita, il modello si carica senza problemi");
            registra_ok(data_dir);
            return Ok(());
        }
        EsitoSonda::ErrorePulito { messaggio, dettaglio, riparabile } => {
            (messaggio, non_vuoto(dettaglio), true, false, riparabile)
        }
        EsitoSonda::Crash { codice, descrizione, stderr } => {
            let dettaglio = format!("Il processo di verifica è terminato con {codice}.\n{stderr}");
            (descrizione, Some(dettaglio.trim().to_string()), true, true, false)
        }
        EsitoSonda::Timeout { stderr } => (
            format!(
                "Il caricamento del modello non è terminato entro {} secondi.",
                TIMEOUT_SONDA.as_secs()
            ),
            non_vuoto(stderr),
            false,
            true,
            false,
        ),
        EsitoSonda::Inattesa { messaggio, dettaglio } => {
            (messaggio, non_vuoto(dettaglio), false, false, false)
        }
    };
    if ha_lasciato_copie {
        embeddings::rimuovi_copie_private_orfane(rt_state, data_dir);
    }
    Err(if persistente {
        registra_fallito(data_dir, motivo, dettaglio, riparabile)
    } else {
        registra_fallito_sessione(rt_state, motivo, dettaglio, riparabile)
    })
}

fn non_vuoto(testo: String) -> Option<String> {
    let t = testo.trim();
    (!t.is_empty()).then(|| t.to_string())
}

// ─────────── Caricamento in background (mai sulla strada della ricerca) ───────────

/// Azzera `bg_in_corso` a fine lavoro, anche in caso di panic.
struct ResetBg<'a>(&'a EmbeddingsState);

impl Drop for ResetBg<'_> {
    fn drop(&mut self) {
        self.0.bg_in_corso.store(false, Ordering::SeqCst);
    }
}

/// Evento emesso a fine caricamento in background, riuscito o no: la palette
/// rilancia la ricerca in corso (passa da «si sta preparando» al modello, o
/// al motivo del guasto) e le Impostazioni rileggono lo stato.
pub const EVENTO_CARICAMENTO_TERMINATO: &str = "embeddings:caricamento:terminato";

/// Payload di [`EVENTO_CARICAMENTO_TERMINATO`].
#[derive(Debug, Clone, Copy, Serialize)]
pub struct CaricamentoTerminato {
    /// `true` se il modello è caricato e la ricerca semantica è pronta.
    pub caricato: bool,
}

/// Corpo del thread in background: l'intero flusso, poi libera il flag.
/// Ritorna l'esito da notificare al frontend. Il flag è già libero quando
/// la funzione ritorna, così chi reagisce all'evento può ripartire subito.
pub fn esegui_caricamento_bg(rt_state: &EmbeddingsState, data_dir: &Path) -> CaricamentoTerminato {
    let _reset = ResetBg(rt_state);
    let caricato = match assicura_caricata(rt_state, data_dir, false) {
        Ok(_) => {
            log::info!("embeddings: caricamento in background terminato");
            true
        }
        Err(e) => {
            log::info!("embeddings: caricamento in background non riuscito: {e}");
            false
        }
    };
    CaricamentoTerminato { caricato }
}

/// Installa il modo di lanciare il caricamento in background (da `run()`,
/// che ha l'`AppHandle`). Il lanciatore deve eseguire `esegui_caricamento_bg`
/// su un thread separato.
pub fn imposta_avvio_bg(rt_state: &EmbeddingsState, avvio: impl Fn() + Send + Sync + 'static) {
    *rt_state.avvio_bg.lock().unwrap_or_else(|p| p.into_inner()) = Some(std::sync::Arc::new(avvio));
}

fn avvia_in_background(rt_state: &EmbeddingsState) {
    if rt_state.bg_in_corso.swap(true, Ordering::SeqCst) {
        return; // già richiesto o in corso: single-flight
    }
    let avvio = rt_state
        .avvio_bg
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    match avvio {
        Some(avvio) => {
            log::info!("embeddings: avvio del caricamento del modello in background");
            avvio();
        }
        None => rt_state.bg_in_corso.store(false, Ordering::SeqCst),
    }
}

/// Variante NON BLOCCANTE per la strada della ricerca (e per chi tiene la
/// connessione al vault). Se il modello è caricato → `Ok(false)`. Se manca su
/// disco o c'è un fallimento → errore col motivo. Altrimenti avvia il
/// caricamento in background e ritorna subito `MOTIVO_IN_PREPARAZIONE`: il
/// chiamante degrada a ricerca testuale e la prossima volta troverà il
/// modello pronto. Qui non girano mai né sonda né caricamento.
/// All'avvio: il modello va caricato in background se la ricerca semantica
/// è attiva e i file sono su disco. Un fallimento registrato lo esclude già
/// `assicura_senza_bloccare`, che non ritenta da solo.
pub(crate) fn avvio_automatico_richiesto(data_dir: &Path) -> bool {
    let attiva = crate::preferenze::carica_pure(&data_dir.join("preferenze.json"))
        .map(|p| p.ricerca_semantica_abilitata)
        .unwrap_or(false);
    attiva && crate::embeddings::controlla_presenza_su_disco(data_dir).is_ok()
}

pub(crate) fn assicura_senza_bloccare(
    rt_state: &EmbeddingsState,
    data_dir: &Path,
) -> Result<bool, PapErrore> {
    if embeddings::session_caricata(rt_state) {
        return Ok(false);
    }
    embeddings::controlla_presenza_su_disco(data_dir)?;
    if let Some(f) = fallimento_corrente(rt_state, data_dir) {
        return Err(errore_da_fallimento(&f));
    }
    let flusso_occupato = matches!(rt_state.flusso.try_lock(), Err(TryLockError::WouldBlock));
    if !flusso_occupato {
        avvia_in_background(rt_state);
    }
    Err(PapErrore::Generico(MOTIVO_IN_PREPARAZIONE.into()))
}

/// All'avvio dell'app: se è rimasta la sentinella, il caricamento precedente
/// è crashato. Registra il fallimento (visibile in Impostazioni) senza
/// ricaricare nulla.
pub fn riconcilia_all_avvio(data_dir: &Path) {
    if riconcilia_sentinella(data_dir).is_some() {
        log::warn!("embeddings: all'avvio il caricamento precedente risulta interrotto");
    }
}

#[cfg(test)]
mod test {

    #[test]
    fn avvio_automatico_solo_con_ricerca_attiva_e_file_su_disco() {
        let dir = tempfile::tempdir().unwrap();
        // Nessuna preferenza e nessun file: niente avvio.
        assert!(!avvio_automatico_richiesto(dir.path()));
        // Attiva ma senza file su disco: niente avvio (non c'è nulla da caricare).
        crate::preferenze::imposta_ricerca_semantica(dir.path(), true).unwrap();
        assert!(!avvio_automatico_richiesto(dir.path()));
    }

    use super::*;
    use std::cell::Cell;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    /// Cartella dati con modello e libreria «presenti» (contenuto finto: nei
    /// test il caricamento è iniettato, nessun hash viene calcolato).
    fn data_dir_con_modello() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let modello = dir.path().join("models").join(embeddings::MODEL_ID);
        fs::create_dir_all(&modello).unwrap();
        fs::write(modello.join("model.onnx"), b"finto").unwrap();
        fs::write(modello.join("tokenizer.json"), b"finto").unwrap();
        let runtime = embeddings::percorso_runtime_dir_in(dir.path());
        fs::create_dir_all(&runtime).unwrap();
        fs::write(runtime.join(nome_lib()), b"finto").unwrap();
        dir
    }

    fn nome_lib() -> &'static str {
        if cfg!(target_os = "windows") {
            "onnxruntime.dll"
        } else if cfg!(target_os = "macos") {
            "libonnxruntime.dylib"
        } else {
            "libonnxruntime.so"
        }
    }

    fn crash_sigill() -> EsitoSonda {
        EsitoSonda::Crash {
            codice: "segnale 4".into(),
            descrizione: "La CPU non supporta le istruzioni richieste dal modello (ad esempio AVX).".into(),
            stderr: "coda stderr".into(),
        }
    }

    /// Carica che apre la guardia e non fa altro.
    fn carica_ok(crea: CreaGuardia<'_>) -> Result<(), PapErrore> {
        let _g = crea();
        Ok(())
    }

    // ─── Registro ───

    #[test]
    fn registro_roundtrip_ok_e_fallito() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!sonda_valida(dir.path()));
        assert!(fallimento_attivo(dir.path()).is_none());

        registra_ok(dir.path());
        assert!(sonda_valida(dir.path()), "un OK scritto deve essere riletto come valido");
        assert!(fallimento_attivo(dir.path()).is_none());

        let _ = registra_fallito(dir.path(), "motivo X".into(), Some("dettaglio Y".into()), false);
        assert!(!sonda_valida(dir.path()));
        let f = fallimento_attivo(dir.path()).expect("fallimento persistito");
        assert_eq!(f.motivo, "motivo X");
        assert_eq!(f.dettaglio.as_deref(), Some("dettaglio Y"));
        assert!(f.quando.ends_with('Z'), "timestamp ISO UTC: {}", f.quando);
    }

    #[test]
    fn registro_scrittura_atomica_non_lascia_temporanei() {
        let dir = tempfile::tempdir().unwrap();
        registra_ok(dir.path());
        let nomi: Vec<String> = fs::read_dir(dir.path().join("onnxruntime"))
            .unwrap()
            .flatten()
            .map(|v| v.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(nomi, vec![NOME_FILE_STATO.to_string()]);
    }

    #[test]
    fn registro_invalidato_se_cambia_una_parte_della_chiave() {
        let dir = tempfile::tempdir().unwrap();
        for variante in 0..3 {
            let mut chiave = ChiaveStato::corrente();
            match variante {
                0 => chiave.versione_app = "0.0.0-vecchia".into(),
                1 => chiave.versione_ort = "0.0.0".into(),
                _ => chiave.sha256_modello = "0".repeat(64),
            }
            let ok = RecordStato {
                chiave: chiave.clone(),
                esito: EsitoSalvato::Ok { quando: "2026-01-01T00:00:00Z".into() },
            };
            scrivi_record(dir.path(), &ok).unwrap();
            assert!(!sonda_valida(dir.path()), "OK con chiave diversa (variante {variante}) non vale");

            let fallito = RecordStato {
                chiave,
                esito: EsitoSalvato::Fallito {
                    motivo: "vecchio".into(),
                    dettaglio: None,
                    quando: "2026-01-01T00:00:00Z".into(),
                    riparabile: false,
                },
            };
            scrivi_record(dir.path(), &fallito).unwrap();
            assert!(
                fallimento_attivo(dir.path()).is_none(),
                "un fallimento di un'altra versione non deve bloccare (variante {variante})"
            );
        }
    }

    #[test]
    fn registro_corrotto_viene_ignorato() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("onnxruntime")).unwrap();
        fs::write(percorso_record(dir.path()), b"{non json").unwrap();
        assert!(!sonda_valida(dir.path()));
        assert!(fallimento_attivo(dir.path()).is_none());
    }

    #[test]
    fn cancella_se_fallito_non_tocca_un_ok_ma_azzera_anche_la_sessione() {
        let dir = tempfile::tempdir().unwrap();
        let rt = EmbeddingsState::new();
        registra_ok(dir.path());
        cancella_se_fallito(&rt, dir.path());
        assert!(sonda_valida(dir.path()), "l'OK deve restare");

        let _ = registra_fallito(dir.path(), "x".into(), None, false);
        let _ = registra_fallito_sessione(&rt, "y".into(), None, false);
        cancella_se_fallito(&rt, dir.path());
        assert!(fallimento_corrente(&rt, dir.path()).is_none());
        assert!(!percorso_record(dir.path()).exists());
    }

    // ─── Sentinella ───

    #[test]
    fn sentinella_assente_nessun_fallimento() {
        let dir = tempfile::tempdir().unwrap();
        assert!(riconcilia_sentinella(dir.path()).is_none());
    }

    #[test]
    fn sentinella_presente_registra_fallimento_e_si_rimuove() {
        let dir = tempfile::tempdir().unwrap();
        let sentinella = Sentinella::crea(dir.path()).expect("sentinella scritta");
        // Simula un crash: nessun Drop.
        std::mem::forget(sentinella);
        assert!(percorso_sentinella(dir.path()).exists());

        let f = riconcilia_sentinella(dir.path()).expect("fallimento registrato");
        assert_eq!(f.motivo, MOTIVO_CHIUSURA_DURANTE_CARICAMENTO);
        let dettaglio = f.dettaglio.unwrap();
        assert!(dettaglio.contains(&std::process::id().to_string()), "{dettaglio}");
        assert!(!percorso_sentinella(dir.path()).exists(), "la sentinella va rimossa");
        assert_eq!(
            fallimento_attivo(dir.path()).unwrap().motivo,
            MOTIVO_CHIUSURA_DURANTE_CARICAMENTO,
            "il fallimento deve essere persistito"
        );
    }

    #[test]
    fn sentinella_raii_si_rimuove_al_drop() {
        let dir = tempfile::tempdir().unwrap();
        {
            let _s = Sentinella::crea(dir.path()).unwrap();
            assert!(percorso_sentinella(dir.path()).exists());
        }
        assert!(!percorso_sentinella(dir.path()).exists());
    }

    #[test]
    fn uscita_ordinaria_toglie_la_sentinella_e_non_segnala_un_crash() {
        let dir = tempfile::tempdir().unwrap();
        // Un caricamento è in corso (sentinella scritta) quando l'utente esce.
        std::mem::forget(Sentinella::crea(dir.path()).unwrap());
        rimuovi_sentinella_in_uscita(dir.path());
        // Al prossimo avvio non risulta nessun crash.
        riconcilia_all_avvio(dir.path());
        assert!(fallimento_attivo(dir.path()).is_none());
    }

    #[test]
    fn sentinella_contenuto_ostile_non_finisce_nel_dettaglio() {
        let dir = tempfile::tempdir().unwrap();
        let percorso = percorso_sentinella(dir.path());
        fs::create_dir_all(percorso.parent().unwrap()).unwrap();
        let mut contenuto = String::from("pid=12x\nquando=<script>\nSEGRETO=hunter2\n");
        contenuto.push_str(&"A".repeat(10_000));
        fs::write(&percorso, contenuto).unwrap();

        let f = riconcilia_sentinella(dir.path()).unwrap();
        let dettaglio = f.dettaglio.unwrap();
        assert_eq!(dettaglio, "Processo sconosciuto, caricamento avviato il sconosciuto");
        assert!(!dettaglio.contains("hunter2"));
    }

    #[test]
    fn sentinella_valida_riporta_pid_e_quando() {
        let d = dettaglio_da_sentinella("pid=4242\nquando=2026-12-05T10:00:00Z\n");
        assert_eq!(d, "Processo 4242, caricamento avviato il 2026-12-05T10:00:00Z");
    }

    #[cfg(unix)]
    #[test]
    fn sentinella_symlink_non_viene_letta_ne_seguita() {
        let dir = tempfile::tempdir().unwrap();
        let segreto = dir.path().join("segreto.txt");
        fs::write(&segreto, "pid=1\nSEGRETO=hunter2\n").unwrap();
        let percorso = percorso_sentinella(dir.path());
        fs::create_dir_all(percorso.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&segreto, &percorso).unwrap();

        assert!(riconcilia_sentinella(dir.path()).is_none());
        assert!(fallimento_attivo(dir.path()).is_none(), "nulla da registrare");
        assert!(fs::symlink_metadata(&percorso).is_err(), "il symlink va rimosso");
        assert!(segreto.exists(), "il bersaglio non va toccato");
    }

    #[cfg(unix)]
    #[test]
    fn sentinella_crea_non_scrive_attraverso_un_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let bersaglio = dir.path().join("bersaglio.txt");
        fs::write(&bersaglio, "intatto").unwrap();
        let percorso = percorso_sentinella(dir.path());
        fs::create_dir_all(percorso.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&bersaglio, &percorso).unwrap();

        let s = Sentinella::crea(dir.path()).expect("sentinella creata");
        assert_eq!(fs::read_to_string(&bersaglio).unwrap(), "intatto");
        assert!(fs::symlink_metadata(&percorso).unwrap().file_type().is_file());
        drop(s);
    }

    // ─── Flusso ───

    #[test]
    fn flusso_modello_non_scaricato_non_lancia_nulla() {
        let dir = tempfile::tempdir().unwrap();
        let rt = EmbeddingsState::new();
        let chiamate = AtomicUsize::new(0);
        let sonda = || {
            chiamate.fetch_add(1, Ordering::SeqCst);
            EsitoSonda::Ok
        };
        let r = assicura_caricata_con(
            &rt,
            dir.path(),
            false,
            &PassiCaricamento { sonda: &sonda, carica: &carica_ok },
        );
        assert!(r.unwrap_err().to_string().contains("Modello non scaricato"));
        assert_eq!(chiamate.load(Ordering::SeqCst), 0);
        assert!(fallimento_corrente(&rt, dir.path()).is_none(), "non scaricato non è un fallimento");
    }

    #[test]
    fn flusso_primo_caricamento_ok_sonda_poi_caricamento_con_sentinella_stretta() {
        let dir = data_dir_con_modello();
        let rt = EmbeddingsState::new();
        let sonde = AtomicUsize::new(0);
        let prima = Cell::new(true);
        let durante = Cell::new(false);
        let sonda = || {
            sonde.fetch_add(1, Ordering::SeqCst);
            EsitoSonda::Ok
        };
        let carica = |crea: CreaGuardia<'_>| {
            // Fase preparatoria (hash, staging): la sentinella NON c'è ancora.
            prima.set(percorso_sentinella(dir.path()).exists());
            let g = crea();
            durante.set(percorso_sentinella(dir.path()).exists());
            drop(g);
            Ok(())
        };
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica };

        assert!(assicura_caricata_con(&rt, dir.path(), false, &passi).unwrap(), "ha caricato");
        assert_eq!(sonde.load(Ordering::SeqCst), 1);
        assert!(!prima.get(), "la sentinella non deve coprire hash e staging");
        assert!(durante.get(), "durante il passo nativo la sentinella deve esistere");
        assert!(!percorso_sentinella(dir.path()).exists(), "dopo il successo va rimossa");
        assert!(sonda_valida(dir.path()), "l'OK della sonda è persistito");
    }

    #[test]
    fn flusso_con_ok_valido_salta_la_sonda() {
        let dir = data_dir_con_modello();
        registra_ok(dir.path());
        let rt = EmbeddingsState::new();
        let sonde = AtomicUsize::new(0);
        let sonda = || {
            sonde.fetch_add(1, Ordering::SeqCst);
            EsitoSonda::Ok
        };
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica_ok };
        assert!(assicura_caricata_con(&rt, dir.path(), false, &passi).unwrap());
        assert_eq!(sonde.load(Ordering::SeqCst), 0, "la sonda non va ripetuta");
    }

    #[test]
    fn flusso_con_ok_di_altra_versione_rifa_la_sonda() {
        let dir = data_dir_con_modello();
        let mut chiave = ChiaveStato::corrente();
        chiave.versione_app = "0.0.1".into();
        scrivi_record(
            dir.path(),
            &RecordStato { chiave, esito: EsitoSalvato::Ok { quando: "x".into() } },
        )
        .unwrap();
        let rt = EmbeddingsState::new();
        let sonde = AtomicUsize::new(0);
        let sonda = || {
            sonde.fetch_add(1, Ordering::SeqCst);
            EsitoSonda::Ok
        };
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica_ok };
        assert!(assicura_caricata_con(&rt, dir.path(), false, &passi).unwrap());
        assert_eq!(sonde.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn flusso_crash_della_sonda_persiste_fallito_e_non_riprova() {
        let dir = data_dir_con_modello();
        let rt = EmbeddingsState::new();
        let sonde = AtomicUsize::new(0);
        let caricamenti = AtomicUsize::new(0);
        let sonda = || {
            sonde.fetch_add(1, Ordering::SeqCst);
            crash_sigill()
        };
        let carica = |_: CreaGuardia<'_>| {
            caricamenti.fetch_add(1, Ordering::SeqCst);
            Ok(())
        };
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica };

        let e = assicura_caricata_con(&rt, dir.path(), false, &passi).unwrap_err();
        assert!(e.to_string().contains("CPU"), "{e}");
        assert_eq!(caricamenti.load(Ordering::SeqCst), 0, "con la sonda fallita non si carica in-process");
        let f = fallimento_attivo(dir.path()).expect("Fallito persistito");
        assert!(f.motivo.contains("AVX"));
        assert!(f.dettaglio.unwrap().contains("segnale 4"));

        for _ in 0..2 {
            let e = assicura_caricata_con(&rt, dir.path(), false, &passi).unwrap_err();
            assert!(e.to_string().contains("CPU"));
        }
        assert_eq!(sonde.load(Ordering::SeqCst), 1, "niente tempesta di tentativi");
        assert_eq!(caricamenti.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn flusso_errore_pulito_del_figlio_e_persistito() {
        let dir = data_dir_con_modello();
        let rt = EmbeddingsState::new();
        let sonda = || EsitoSonda::ErrorePulito {
            messaggio: "Verifica integrità fallita".into(),
            dettaglio: "[ERROR] hash diverso".into(),
            riparabile: false,
        };
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica_ok };
        let e = assicura_caricata_con(&rt, dir.path(), false, &passi).unwrap_err();
        assert_eq!(e.to_string(), "Verifica integrità fallita");
        let f = fallimento_attivo(dir.path()).expect("persistito su disco");
        assert!(f.dettaglio.unwrap().contains("hash diverso"));
    }

    #[test]
    fn flusso_timeout_e_solo_di_sessione_non_persistito_e_senza_tempesta() {
        let dir = data_dir_con_modello();
        let rt = EmbeddingsState::new();
        let sonde = AtomicUsize::new(0);
        let sonda = || {
            sonde.fetch_add(1, Ordering::SeqCst);
            EsitoSonda::Timeout { stderr: "ancora al lavoro".into() }
        };
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica_ok };
        let e = assicura_caricata_con(&rt, dir.path(), false, &passi).unwrap_err();
        assert!(e.to_string().contains("90 secondi"), "{e}");
        assert!(fallimento_attivo(dir.path()).is_none(), "il timeout non va su disco");
        assert!(!percorso_record(dir.path()).exists());
        let f = fallimento_corrente(&rt, dir.path()).expect("ricordato in memoria");
        assert!(f.dettaglio.unwrap().contains("ancora al lavoro"));

        // Stessa sessione: nessun nuovo tentativo.
        assicura_caricata_con(&rt, dir.path(), false, &passi).unwrap_err();
        assert_eq!(sonde.load(Ordering::SeqCst), 1);

        // Nuova sessione (nuovo EmbeddingsState): si riprova da soli.
        let rt2 = EmbeddingsState::new();
        assicura_caricata_con(&rt2, dir.path(), false, &passi).unwrap_err();
        assert_eq!(sonde.load(Ordering::SeqCst), 2, "al prossimo avvio la sonda si rifà");
    }

    #[test]
    fn flusso_errore_inatteso_del_genitore_non_e_persistito() {
        let dir = data_dir_con_modello();
        let rt = EmbeddingsState::new();
        let sonda = || EsitoSonda::Inattesa {
            messaggio: "Impossibile avviare la verifica del modello.".into(),
            dettaglio: "permesso negato".into(),
        };
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica_ok };
        assicura_caricata_con(&rt, dir.path(), false, &passi).unwrap_err();
        assert!(fallimento_attivo(dir.path()).is_none());
        assert!(fallimento_corrente(&rt, dir.path()).is_some());
    }

    #[test]
    fn flusso_errore_in_processo_rimuove_sentinella_ed_e_solo_di_sessione() {
        let dir = data_dir_con_modello();
        registra_ok(dir.path());
        let rt = EmbeddingsState::new();
        let carichi = AtomicUsize::new(0);
        let sonda = || EsitoSonda::Ok;
        let carica = |crea: CreaGuardia<'_>| {
            let _g = crea();
            carichi.fetch_add(1, Ordering::SeqCst);
            Err(PapErrore::Generico("Inizializzazione del modello non riuscita.".into()))
        };
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica };

        let e = assicura_caricata_con(&rt, dir.path(), false, &passi).unwrap_err();
        assert!(e.to_string().contains("Inizializzazione"));
        assert!(!percorso_sentinella(dir.path()).exists(), "dopo un Err pulito la sentinella va rimossa");
        assert!(fallimento_attivo(dir.path()).is_none(), "non persistito");
        assert!(fallimento_corrente(&rt, dir.path()).is_some());

        assicura_caricata_con(&rt, dir.path(), false, &passi).unwrap_err();
        assert_eq!(carichi.load(Ordering::SeqCst), 1, "niente nuovi tentativi in questa sessione");
    }

    #[test]
    fn flusso_sentinella_orfana_registra_fallito_senza_ricaricare() {
        let dir = data_dir_con_modello();
        registra_ok(dir.path());
        std::mem::forget(Sentinella::crea(dir.path()).unwrap()); // crash simulato
        let rt = EmbeddingsState::new();
        let carichi = AtomicUsize::new(0);
        let sonda = || EsitoSonda::Ok;
        let carica = |_: CreaGuardia<'_>| {
            carichi.fetch_add(1, Ordering::SeqCst);
            Ok(())
        };
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica };

        let e = assicura_caricata_con(&rt, dir.path(), false, &passi).unwrap_err();
        assert_eq!(e.to_string(), MOTIVO_CHIUSURA_DURANTE_CARICAMENTO);
        assert_eq!(carichi.load(Ordering::SeqCst), 0, "non si ricarica da soli");
        assert!(!percorso_sentinella(dir.path()).exists());
    }

    #[test]
    fn fallimento_di_integrita_e_marcato_riparabile_altri_no_sia_su_disco_sia_di_sessione() {
        let dir = data_dir_con_modello();
        let rt = EmbeddingsState::new();
        let integrita = embeddings::errore_integrita("model.onnx", "/x", 1, "aa", "bb");
        let r = embeddings::e_errore_riparabile(&integrita);
        assert!(r);

        let _ = registra_fallito(dir.path(), integrita.to_string(), None, r);
        assert!(fallimento_attivo(dir.path()).unwrap().riparabile);
        let _ = registra_fallito(dir.path(), "La CPU non supporta le istruzioni.".into(), None, false);
        assert!(!fallimento_attivo(dir.path()).unwrap().riparabile);

        let _ = registra_fallito_sessione(&rt, integrita.to_string(), None, r);
        assert!(fallimento_corrente(&rt, dir.path()).unwrap().riparabile);
        let _ = registra_fallito_sessione(&rt, "timeout".into(), None, false);
        assert!(!fallimento_corrente(&rt, dir.path()).unwrap().riparabile);
    }

    #[test]
    fn sonda_con_errore_riparabile_del_figlio_lo_persiste_e_roundtrip_su_disco() {
        let dir = data_dir_con_modello();
        let rt = EmbeddingsState::new();
        let sonda = || EsitoSonda::ErrorePulito {
            messaggio: "Verifica integrità fallita per model.onnx: ...".into(),
            dettaglio: String::new(),
            riparabile: true,
        };
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica_ok };
        assert!(assicura_caricata_con(&rt, dir.path(), false, &passi).is_err());
        assert!(fallimento_attivo(dir.path()).unwrap().riparabile, "persistito e riletto da disco");
    }

    #[test]
    fn sonda_con_errore_non_riparabile_del_figlio_non_offre_ripara() {
        let dir = data_dir_con_modello();
        let rt = EmbeddingsState::new();
        // Stesso prefisso testuale di un errore di integrità, ma il figlio NON lo dichiara
        // riparabile (es. guardia della cartella privata): conta il campo, non il testo.
        let sonda = || EsitoSonda::ErrorePulito {
            messaggio: "Verifica integrità fallita per qualcosa".into(),
            dettaglio: String::new(),
            riparabile: false,
        };
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica_ok };
        assert!(assicura_caricata_con(&rt, dir.path(), false, &passi).is_err());
        assert!(!fallimento_attivo(dir.path()).unwrap().riparabile);
    }

    #[test]
    fn caricamento_in_processo_con_errore_tipizzato_di_integrita_e_riparabile_solo_di_sessione() {
        let dir = data_dir_con_modello();
        let rt = EmbeddingsState::new();
        let sonda = || EsitoSonda::Ok;
        let carica = |_: CreaGuardia<'_>| -> Result<(), PapErrore> {
            Err(embeddings::errore_integrita("model.onnx", "/x", 1, "aa", "bb"))
        };
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica };
        assert!(assicura_caricata_con(&rt, dir.path(), false, &passi).is_err());
        assert!(fallimento_corrente(&rt, dir.path()).unwrap().riparabile);

        let carica_dir = |_: CreaGuardia<'_>| -> Result<(), PapErrore> {
            Err(PapErrore::Generico("Cartella privata della libreria non sicura: x".into()))
        };
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica_dir };
        assert!(assicura_caricata_con(&rt, dir.path(), true, &passi).is_err());
        assert!(!fallimento_corrente(&rt, dir.path()).unwrap().riparabile);
    }

    #[test]
    fn registro_senza_il_campo_riparabile_si_legge_ancora_come_non_riparabile() {
        let dir = data_dir_con_modello();
        let chiave = serde_json::to_value(ChiaveStato::corrente()).unwrap();
        // File scritto da una versione precedente: nessun campo `riparabile`.
        let vecchio = serde_json::json!({
            "chiave": chiave,
            "esito": "fallito",
            "motivo": "vecchio motivo",
            "dettaglio": null,
            "quando": "2026-12-01T10:00:00Z",
        });
        let percorso = percorso_record(dir.path());
        fs::create_dir_all(percorso.parent().unwrap()).unwrap();
        fs::write(&percorso, serde_json::to_vec(&vecchio).unwrap()).unwrap();

        let f = fallimento_attivo(dir.path()).expect("il vecchio file deve ancora deserializzare");

        assert_eq!(f.motivo, "vecchio motivo");
        assert!(!f.riparabile);
    }

    #[test]
    fn registro_roundtrip_conserva_riparabile() {
        let dir = data_dir_con_modello();
        let record = RecordStato {
            chiave: ChiaveStato::corrente(),
            esito: EsitoSalvato::Fallito {
                motivo: "m".into(),
                dettaglio: None,
                quando: "q".into(),
                riparabile: true,
            },
        };
        scrivi_record(dir.path(), &record).unwrap();
        assert_eq!(leggi_record(dir.path()), Some(record));
    }

    #[test]
    fn azzera_per_ripristino_toglie_fallimenti_ok_e_sentinella() {
        let dir = data_dir_con_modello();
        let rt = EmbeddingsState::new();
        registra_ok(dir.path());
        let _ = registra_fallito_sessione(&rt, "g".into(), None, false);
        std::mem::forget(Sentinella::crea(dir.path()).unwrap());

        azzera_per_ripristino(&rt, dir.path());

        assert!(fallimento_corrente(&rt, dir.path()).is_none());
        assert!(!sonda_valida(dir.path()), "anche l'OK: gli artefatti sono cambiati");
        assert!(!percorso_sentinella(dir.path()).exists());
    }

    #[test]
    fn prendi_turno_rifiuta_se_occupato_e_si_rilascia_al_drop() {
        let rt = EmbeddingsState::new();
        {
            let _t = prendi_turno(&rt).unwrap();
            let err = prendi_turno(&rt).unwrap_err().to_string();
            assert_eq!(err, "Caricamento del modello in corso: riprova tra qualche istante.");
        }
        assert!(prendi_turno(&rt).is_ok());
    }

    #[test]
    fn riprova_azzera_ogni_fallimento_e_sentinella_poi_riesce() {
        let dir = data_dir_con_modello();
        let _ = registra_fallito(dir.path(), "vecchio guasto".into(), None, false);
        std::mem::forget(Sentinella::crea(dir.path()).unwrap());
        let rt = EmbeddingsState::new();
        let _ = registra_fallito_sessione(&rt, "guasto di sessione".into(), None, false);
        let sonda = || EsitoSonda::Ok;
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica_ok };

        assert!(assicura_caricata_con(&rt, dir.path(), false, &passi).is_err());
        assert!(assicura_caricata_con(&rt, dir.path(), true, &passi).unwrap());
        assert!(fallimento_corrente(&rt, dir.path()).is_none());
        assert!(sonda_valida(dir.path()));
        assert!(!percorso_sentinella(dir.path()).exists());
    }

    #[test]
    fn riprova_con_nuovo_fallimento_aggiorna_il_motivo() {
        let dir = data_dir_con_modello();
        let _ = registra_fallito(dir.path(), "vecchio guasto".into(), None, false);
        let rt = EmbeddingsState::new();
        let sonda = || EsitoSonda::ErrorePulito { messaggio: "nuovo guasto".into(), dettaglio: String::new(), riparabile: false };
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica_ok };
        assert!(assicura_caricata_con(&rt, dir.path(), true, &passi).is_err());
        assert_eq!(fallimento_attivo(dir.path()).unwrap().motivo, "nuovo guasto");
    }

    #[test]
    fn flusso_single_flight_secondo_chiamante_non_lancia_una_seconda_sonda() {
        let dir = data_dir_con_modello();
        let rt = EmbeddingsState::new();
        let sonda = || EsitoSonda::Ok;
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica_ok };

        let _occupato = rt.flusso.lock().unwrap(); // un altro thread sta caricando
        let e = assicura_caricata_con(&rt, dir.path(), false, &passi).unwrap_err();
        assert!(e.to_string().contains("già in caricamento"), "{e}");
        assert!(!sonda_valida(dir.path()), "il secondo chiamante non deve aver fatto nulla");
    }

    // ─── Caricamento non bloccante ───

    fn rt_con_lanciatore(contatore: &Arc<AtomicUsize>) -> EmbeddingsState {
        let rt = EmbeddingsState::new();
        let c = Arc::clone(contatore);
        imposta_avvio_bg(&rt, move || {
            c.fetch_add(1, Ordering::SeqCst);
        });
        rt
    }

    #[test]
    fn senza_bloccare_avvia_il_background_una_volta_e_risponde_subito() {
        let dir = data_dir_con_modello();
        let avvii = Arc::new(AtomicUsize::new(0));
        let rt = rt_con_lanciatore(&avvii);

        for _ in 0..3 {
            let e = assicura_senza_bloccare(&rt, dir.path()).unwrap_err();
            assert_eq!(e.to_string(), MOTIVO_IN_PREPARAZIONE);
        }
        assert_eq!(avvii.load(Ordering::SeqCst), 1, "single-flight: un solo avvio");
        assert!(!sonda_valida(dir.path()), "nessuna sonda sulla strada della ricerca");
        assert!(!percorso_sentinella(dir.path()).exists());
    }

    #[test]
    fn senza_bloccare_non_avvia_nulla_se_il_flusso_e_occupato() {
        let dir = data_dir_con_modello();
        let avvii = Arc::new(AtomicUsize::new(0));
        let rt = rt_con_lanciatore(&avvii);
        let _occupato = rt.flusso.lock().unwrap();
        let e = assicura_senza_bloccare(&rt, dir.path()).unwrap_err();
        assert_eq!(e.to_string(), MOTIVO_IN_PREPARAZIONE);
        assert_eq!(avvii.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn senza_bloccare_con_fallimento_riporta_il_motivo_e_non_avvia() {
        let dir = data_dir_con_modello();
        let avvii = Arc::new(AtomicUsize::new(0));
        let rt = rt_con_lanciatore(&avvii);
        let _ = registra_fallito(dir.path(), "CPU non supportata".into(), None, false);
        assert_eq!(
            assicura_senza_bloccare(&rt, dir.path()).unwrap_err().to_string(),
            "CPU non supportata"
        );
        let rt2 = rt_con_lanciatore(&avvii);
        let _ = registra_fallito_sessione(&rt2, "timeout".into(), None, false);
        assert_eq!(assicura_senza_bloccare(&rt2, dir.path()).unwrap_err().to_string(), "timeout");
        assert_eq!(avvii.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn senza_bloccare_senza_modello_su_disco_non_avvia() {
        let dir = tempfile::tempdir().unwrap();
        let avvii = Arc::new(AtomicUsize::new(0));
        let rt = rt_con_lanciatore(&avvii);
        let e = assicura_senza_bloccare(&rt, dir.path()).unwrap_err();
        assert!(e.to_string().contains("Modello non scaricato"));
        assert_eq!(avvii.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn corpo_del_background_libera_il_flag_e_ricorda_l_esito() {
        // Nei test la sonda reale è disattivata (errore inatteso): il corpo
        // deve comunque liberare il flag, così un «Riprova» o una nuova
        // richiesta possono ripartire.
        let dir = data_dir_con_modello();
        let avvii = Arc::new(AtomicUsize::new(0));
        let rt = rt_con_lanciatore(&avvii);
        assert!(assicura_senza_bloccare(&rt, dir.path()).is_err());
        assert!(rt.bg_in_corso.load(Ordering::SeqCst));

        let esito = esegui_caricamento_bg(&rt, dir.path());

        assert!(!esito.caricato, "sonda disattivata nei test: esito non riuscito");
        assert!(!rt.bg_in_corso.load(Ordering::SeqCst), "flag liberato");
        assert!(fallimento_corrente(&rt, dir.path()).is_some());
        assert!(fallimento_attivo(dir.path()).is_none(), "errore del genitore: non persistito");
    }

    #[test]
    fn download_riuscito_azzera_il_fallito_e_il_flusso_riparte() {
        let dir = data_dir_con_modello();
        let rt = EmbeddingsState::new();
        let _ = registra_fallito(dir.path(), "guasto".into(), None, false);
        cancella_se_fallito(&rt, dir.path());
        let sonda = || EsitoSonda::Ok;
        let passi = PassiCaricamento { sonda: &sonda, carica: &carica_ok };
        assert!(assicura_caricata_con(&rt, dir.path(), false, &passi).unwrap());
    }
}
