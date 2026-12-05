// Download e riparazione della cache del modello di embedding (#767).
//
// Cosa fa questo modulo:
// - elenca gli artefatti da scaricare (`Sorgenti`: modello, tokenizer, archivio
//   di ONNX Runtime) con URL, destinazione e hash SHA-256 pinnati;
// - `pianifica` verifica l'hash dei file GIÀ presenti: un file danneggiato non
//   è più scambiato per «già scaricato» (la forma della vecchia #575);
// - `scarica_o_ripara` riscarica solo i file mancanti o danneggiati, con un
//   tentativo in più per gli errori transitori, dopo aver controllato lo spazio
//   libero su disco;
// - estrae libonnxruntime dall'archivio (tar.gz / zip) in modo atomico e
//   sicuro rispetto ai symlink.
//
// Proprietà di sicurezza mantenute dal vecchio codice di `embeddings.rs`:
// file temporanei con `O_CREAT|O_EXCL` (`apri_tmp_symlink_safe`), hash SHA-256
// pinnati verificati PRIMA di rendere visibile il file, `rename` atomico,
// estrazione senza seguire symlink dell'archivio fuori dal percorso atteso.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::embeddings::{
    apri_tmp_symlink_safe, errore_integrita, nome_libonnxruntime, percorso_libonnxruntime_in,
    percorso_modello_in, ProgressDownload, FILES_HF, ORT_VERSION,
};
use crate::embeddings_archivio::estrai_libonnxruntime;
use crate::errore::PapErrore;

// ─────────── Costanti ───────────

const HF_REPO: &str = "Xenova/paraphrase-multilingual-MiniLM-L12-v2";

/// Revisione IMMUTABILE del repository Hugging Face da cui si scarica
/// (commit del 2025-07-22). Con `resolve/main` un aggiornamento upstream
/// avrebbe rotto il download per tutti (gli hash pinnati fanno fallire chiuso,
/// ma non ripristinano nulla). I due file qui sotto hanno, a questa revisione,
/// esattamente gli hash di `FILES_HF` (verificato scaricandoli dall'URL
/// `resolve/<revisione>/...`). Per cambiarla: riverificare entrambi gli hash.
const HF_REVISIONE: &str = "2c4055b12046f11709e9df2c122e59ffbdc2f900";

const ORT_RELEASE_BASE: &str = "https://github.com/microsoft/onnxruntime/releases/download/";

const TIMEOUT_CONNESSIONE_SEC: u64 = 30;
const TIMEOUT_LETTURA_SEC: u64 = 600;

/// Tentativi totali per ogni file: il primo più UNO automatico in caso di
/// errore transitorio.
const TENTATIVI_PER_FILE: u32 = 2;

/// Pausa prima del secondo tentativo.
pub(crate) const ATTESA_PRIMA_DEL_RIPROVO: Duration = Duration::from_secs(3);

const MB: u64 = 1024 * 1024;
/// Dimensioni APPROSSIMATE (per eccesso) usate solo per il controllo dello
/// spazio libero: model_quantized.onnx ≈ 118 MB, tokenizer.json ≈ 17 MB,
/// archivio ONNX Runtime fino a ≈ 39 MB, libreria estratta fino a ≈ 35 MB.
pub(crate) const DIM_STIMATA_MODELLO: u64 = 120 * MB;
pub(crate) const DIM_STIMATA_TOKENIZER: u64 = 18 * MB;
const DIM_STIMATA_ARCHIVIO_ORT: u64 = 45 * MB;
const DIM_STIMATA_LIBRERIA_ORT: u64 = 40 * MB;
/// Margine oltre il necessario (file temporanei, metadati, altre scritture).
const MARGINE_SPAZIO: u64 = 50 * MB;

const EVENTO_PROGRESSO_OGNI_BYTE: u64 = 256 * 1024;

/// Un file non può superare questo multiplo della dimensione attesa: un
/// server che continua a mandare dati oltre il limite viene interrotto subito.
const FATTORE_LIMITE_DIMENSIONE: u64 = 2;
/// Durata massima complessiva di UN tentativo di download (a prescindere dal
/// timeout di lettura per singolo blocco): un server che gocciola byte non può
/// tenere vivo il download all'infinito. Generosa: ~120 MB a 150 KB/s.
pub(crate) const DURATA_MASSIMA_TENTATIVO: Duration = Duration::from_secs(15 * 60);
/// Redirect seguiti al massimo (HF e GitHub rimandano a una CDN).
const REDIRECT_MASSIMI: u32 = 5;

// ─────────── Modello dei dati ───────────

/// File del modello (modello ONNX, tokenizer) scaricato da Hugging Face.
#[derive(Debug, Clone)]
pub(crate) struct ArtefattoModello {
    pub url: String,
    pub nome: String,
    pub dest: PathBuf,
    pub sha256: String,
    pub dim_stimata: u64,
}

/// Archivio di ONNX Runtime e libreria nativa da estrarne.
#[derive(Debug, Clone)]
pub(crate) struct ArtefattoRuntime {
    pub url: String,
    pub nome_archivio: String,
    /// Hash dell'ARCHIVIO (verificato prima dell'estrazione).
    pub sha256_archivio: String,
    pub path_in_archivio: String,
    pub lib_path: PathBuf,
    /// Hash del file GIÀ ESTRATTO (diverso da quello dell'archivio, vedi
    /// `ort_release_filename`).
    pub sha256_lib: String,
}

#[derive(Debug, Clone)]
pub(crate) struct Sorgenti {
    /// Cartella dati dell'app: su di essa si misura lo spazio libero.
    pub dir_dati: PathBuf,
    pub modello: Vec<ArtefattoModello>,
    pub runtime: ArtefattoRuntime,
}

/// URL di un file del repository Hugging Face, alla revisione pinnata.
fn url_hf(path_remoto: &str) -> String {
    format!("https://huggingface.co/{HF_REPO}/resolve/{HF_REVISIONE}/{path_remoto}")
}

/// Sorgenti reali per la piattaforma corrente. `Err` se la piattaforma non è
/// supportata da ONNX Runtime.
pub(crate) fn sorgenti_reali(data_dir: &Path) -> Result<Sorgenti, PapErrore> {
    let dir_modello = percorso_modello_in(data_dir);
    let modello = FILES_HF
        .iter()
        .map(|(remoto, locale, sha256, dim_stimata)| ArtefattoModello {
            url: url_hf(remoto),
            nome: (*locale).to_string(),
            dest: dir_modello.join(locale),
            sha256: (*sha256).to_string(),
            dim_stimata: *dim_stimata,
        })
        .collect();
    let (nome_archivio, path_in_archivio, sha256_archivio, sha256_lib) = ort_release_filename()?;
    Ok(Sorgenti {
        dir_dati: data_dir.to_path_buf(),
        modello,
        runtime: ArtefattoRuntime {
            url: format!("{ORT_RELEASE_BASE}v{ORT_VERSION}/{nome_archivio}"),
            nome_archivio,
            sha256_archivio: sha256_archivio.to_string(),
            path_in_archivio,
            lib_path: percorso_libonnxruntime_in(data_dir),
            sha256_lib: sha256_lib.to_string(),
        },
    })
}

/// Dipendenze «di ambiente» del download, iniettabili nei test.
pub(crate) struct Opzioni<'a> {
    /// Chiamata a ogni avanzamento (in produzione emette l'evento Tauri).
    pub progresso: &'a dyn Fn(ProgressDownload),
    /// Pausa prima del secondo tentativo.
    pub attesa_riprova: Duration,
    /// Spazio libero (byte) sul volume che contiene il percorso.
    pub spazio_libero: &'a dyn Fn(&Path) -> std::io::Result<u64>,
    /// Durata massima complessiva di un tentativo.
    pub durata_massima: Duration,
    /// `false` in produzione: un redirect deve puntare a https. `true` solo nei
    /// test, dove i server locali parlano http.
    pub redirect_http_ammessi: bool,
}

impl<'a> Opzioni<'a> {
    pub(crate) fn reali(progresso: &'a dyn Fn(ProgressDownload)) -> Self {
        Self {
            progresso,
            attesa_riprova: ATTESA_PRIMA_DEL_RIPROVO,
            spazio_libero: &spazio_libero_reale,
            durata_massima: DURATA_MASSIMA_TENTATIVO,
            redirect_http_ammessi: false,
        }
    }
}

/// Che cosa c'è da fare per avere la cache completa e integra.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Piano {
    /// Indici (in `Sorgenti::modello`) dei file da (ri)scaricare.
    pub modello_da_scaricare: Vec<usize>,
    pub runtime_da_scaricare: bool,
    /// Nomi dei file presenti ma con hash errato (sottoinsieme del precedente).
    pub danneggiati: Vec<String>,
}

impl Piano {
    fn numero_file(&self) -> usize {
        self.modello_da_scaricare.len() + usize::from(self.runtime_da_scaricare)
    }
}

/// Esito di `scarica_o_ripara`.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Rapporto {
    /// Nomi dei file scaricati (mancanti o danneggiati).
    pub scaricati: Vec<String>,
    /// Nomi dei file che c'erano ma erano danneggiati.
    pub danneggiati: Vec<String>,
}

// ─────────── Hash di file su disco ───────────

/// SHA-256 di un file letto a blocchi (nessun buffer da 120 MB in memoria).
fn hash_file(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// `true` se il file esiste ed ha l'hash atteso. Un file illeggibile o con
/// hash diverso va riscaricato: viene loggato a `warn`.
fn file_integro(path: &Path, nome: &str, sha256_atteso: &str) -> bool {
    match hash_file(path) {
        Ok(h) if h.eq_ignore_ascii_case(sha256_atteso) => true,
        Ok(h) => {
            log::warn!(
                "embeddings: {nome} in cache danneggiato (hash {h}, atteso {sha256_atteso}) — \
                 percorso: {}; verrà riscaricato",
                path.display()
            );
            false
        }
        Err(e) => {
            log::warn!(
                "embeddings: {nome} in cache illeggibile ({e}) — percorso: {}; verrà riscaricato",
                path.display()
            );
            false
        }
    }
}

/// Verifica gli artefatti presenti e decide che cosa scaricare. I file che
/// passano la verifica si saltano; quelli assenti o danneggiati si
/// riscaricano.
pub(crate) fn pianifica(src: &Sorgenti) -> Piano {
    let mut piano = Piano::default();
    for (i, art) in src.modello.iter().enumerate() {
        if !art.dest.is_file() {
            piano.modello_da_scaricare.push(i);
        } else if !file_integro(&art.dest, &art.nome, &art.sha256) {
            piano.modello_da_scaricare.push(i);
            piano.danneggiati.push(art.nome.clone());
        }
    }
    let rt = &src.runtime;
    if !rt.lib_path.is_file() {
        piano.runtime_da_scaricare = true;
    } else if !file_integro(&rt.lib_path, nome_libonnxruntime(), &rt.sha256_lib) {
        piano.runtime_da_scaricare = true;
        piano.danneggiati.push(nome_libonnxruntime().to_string());
    }
    piano
}

// ─────────── Spazio su disco ───────────

fn mb_per_eccesso(byte: u64) -> u64 {
    byte.div_ceil(MB)
}

/// Spazio necessario per scaricare quanto indicato dal piano.
pub(crate) fn spazio_necessario(src: &Sorgenti, piano: &Piano) -> u64 {
    let modello: u64 = piano
        .modello_da_scaricare
        .iter()
        .map(|&i| src.modello[i].dim_stimata)
        .sum();
    let runtime = if piano.runtime_da_scaricare {
        DIM_STIMATA_ARCHIVIO_ORT + DIM_STIMATA_LIBRERIA_ORT
    } else {
        0
    };
    modello + runtime + MARGINE_SPAZIO
}

/// Primo antenato (o il percorso stesso) che esiste: la cartella dei dati
/// può non essere ancora stata creata.
fn antenato_esistente(path: &Path) -> &Path {
    path.ancestors().find(|p| p.exists()).unwrap_or(path)
}

/// Fallisce PRIMA di scrivere se lo spazio libero non basta. Se la misura
/// non è possibile si prosegue (un controllo che non funziona non deve
/// impedire un download che invece riuscirebbe).
fn controlla_spazio(src: &Sorgenti, piano: &Piano, opz: &Opzioni<'_>) -> Result<(), PapErrore> {
    let necessario = spazio_necessario(src, piano);
    let cartella = antenato_esistente(&src.dir_dati);
    let libero = match (opz.spazio_libero)(cartella) {
        Ok(l) => l,
        Err(e) => {
            log::warn!(
                "embeddings: spazio libero non misurabile ({e}) — percorso: {}; proseguo",
                cartella.display()
            );
            return Ok(());
        }
    };
    if libero >= necessario {
        return Ok(());
    }
    Err(PapErrore::dominio(
        format!(
            "Spazio su disco insufficiente: servono circa {} MB liberi nella cartella dei dati dell'app.",
            mb_per_eccesso(necessario)
        ),
        format!(
            "liberi {libero} byte, necessari {necessario} byte — cartella dati: {}",
            src.dir_dati.display()
        ),
    ))
}

/// Spazio libero (disponibile all'utente) sul volume che contiene `path`.
#[cfg(unix)]
pub(crate) fn spazio_libero_reale(path: &Path) -> std::io::Result<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    // SAFETY: `statvfs` scrive solo nella struct locale; `c_path` è una
    // stringa C valida e terminata, viva per tutta la chiamata.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut st) };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }
    #[allow(clippy::unnecessary_cast)]
    Ok((st.f_bavail as u64).saturating_mul(st.f_frsize as u64))
}

#[cfg(windows)]
pub(crate) fn spazio_libero_reale(path: &Path) -> std::io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut liberi_per_utente: u64 = 0;
    // SAFETY: `wide` è terminata da NUL e viva per la chiamata; i due
    // parametri opzionali ammettono il puntatore nullo.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut liberi_per_utente,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(liberi_per_utente)
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn spazio_libero_reale(_path: &Path) -> std::io::Result<u64> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "misura dello spazio libero non supportata su questa piattaforma",
    ))
}

// ─────────── Download di un file (streaming + tentativi) ───────────

/// Errore di un singolo tentativo, con l'indicazione se vale la pena riprovare.
struct ErroreTentativo {
    errore: PapErrore,
    transitorio: bool,
}

impl ErroreTentativo {
    fn transitorio(errore: PapErrore) -> Self {
        Self { errore, transitorio: true }
    }
    fn definitivo(errore: PapErrore) -> Self {
        Self { errore, transitorio: false }
    }
}

/// Errori HTTP di stato per cui un secondo tentativo ha senso: 5xx e 429.
/// Gli altri 4xx sono deterministici (URL sbagliato, accesso negato).
fn stato_http_transitorio(codice: u16) -> bool {
    codice >= 500 || codice == 429
}

fn agente_http() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(TIMEOUT_CONNESSIONE_SEC))
        .timeout_read(Duration::from_secs(TIMEOUT_LETTURA_SEC))
        // I redirect si seguono a mano in `apri_risposta`, per poter imporre https.
        .redirects(0)
        .build()
}

/// Avvia la richiesta GET e classifica l'errore. Il testo mostrato all'utente
/// non contiene URL né codici: il dettaglio tecnico va solo nel log.
fn apri_risposta(url_iniziale: &str, http_ammesso: bool) -> Result<ureq::Response, ErroreTentativo> {
    let agente = agente_http();
    let mut url = url_iniziale.to_string();
    for _ in 0..=REDIRECT_MASSIMI {
        let risposta = apri_una_risposta(&agente, &url)?;
        if !(300..400).contains(&risposta.status()) {
            return Ok(risposta);
        }
        url = prossimo_url(&url, &risposta, http_ammesso)?;
    }
    Err(ErroreTentativo::definitivo(PapErrore::dominio(
        "Il server del modello di embedding ha reindirizzato troppe volte.",
        format!("più di {REDIRECT_MASSIMI} redirect — {url_iniziale}"),
    )))
}

/// Destinazione di un redirect, risolta rispetto all'URL corrente. Deve essere
/// https (salvo `http_ammesso`, solo test): un redirect verso http non si segue.
fn prossimo_url(
    corrente: &str,
    risposta: &ureq::Response,
    http_ammesso: bool,
) -> Result<String, ErroreTentativo> {
    let rifiuta = |motivo: &str| {
        ErroreTentativo::definitivo(PapErrore::dominio(
            "Il server del modello di embedding ha indicato un indirizzo non sicuro. Operazione interrotta.",
            format!("redirect rifiutato ({motivo}) — da {corrente}"),
        ))
    };
    let location = risposta.header("Location").ok_or_else(|| rifiuta("senza Location"))?;
    let base = url::Url::parse(corrente).map_err(|_| rifiuta("URL corrente non valido"))?;
    let destinazione = base.join(location).map_err(|_| rifiuta("Location non valida"))?;
    let schema_ok = destinazione.scheme() == "https" || (http_ammesso && destinazione.scheme() == "http");
    if !schema_ok {
        return Err(rifiuta(&format!("schema {}", destinazione.scheme())));
    }
    Ok(destinazione.to_string())
}

fn apri_una_risposta(agente: &ureq::Agent, url: &str) -> Result<ureq::Response, ErroreTentativo> {
    match agente.get(url).call() {
        Ok(r) => Ok(r),
        Err(ureq::Error::Status(codice, _)) => {
            let errore = PapErrore::dominio(
                if stato_http_transitorio(codice) {
                    "Il server del modello di embedding non risponde al momento. Riprova più tardi."
                } else {
                    "Il file del modello di embedding non è disponibile sul server."
                },
                format!("HTTP {codice} — {url}"),
            );
            Err(if stato_http_transitorio(codice) {
                ErroreTentativo::transitorio(errore)
            } else {
                ErroreTentativo::definitivo(errore)
            })
        }
        Err(e) => Err(ErroreTentativo::transitorio(PapErrore::dominio(
            "Download del modello di embedding non riuscito. Verifica la connessione.",
            format!("{e} — {url}"),
        ))),
    }
}

/// Dati costanti di un file da scaricare.
struct Richiesta<'a> {
    url: &'a str,
    nome: &'a str,
    sha256: &'a str,
    indice: usize,
    totale: usize,
    /// Byte massimi accettati per questo file.
    limite_byte: u64,
}

fn emetti(opz: &Opzioni<'_>, r: &Richiesta<'_>, bytes: u64, total: Option<u64>) {
    (opz.progresso)(ProgressDownload {
        file: r.nome.to_string(),
        bytes,
        total,
        indice_file: r.indice,
        totale_file: r.totale,
    });
}

/// Un solo tentativo: apre `dest_tmp` con `O_EXCL`, scarica in streaming
/// calcolando l'hash, verifica lunghezza e hash. Ritorna il file (riavvolto,
/// aperto in lettura) e i byte scaricati.
fn tentativo_di_download(
    r: &Richiesta<'_>,
    dest_tmp: &Path,
    opz: &Opzioni<'_>,
) -> Result<(File, u64), ErroreTentativo> {
    let mut out = apri_tmp_symlink_safe(dest_tmp).map_err(ErroreTentativo::definitivo)?;
    let inizio = Instant::now();
    let risposta = apri_risposta(r.url, opz.redirect_http_ammessi)?;
    let total: Option<u64> = risposta.header("Content-Length").and_then(|s| s.parse().ok());
    if total.is_some_and(|t| t > r.limite_byte) {
        return Err(troppo_grande(r, total.unwrap_or(0)));
    }
    let mut reader = risposta.into_reader();
    let mut buf = [0u8; 64 * 1024];
    let mut acc: u64 = 0;
    let mut ultimo_evento: u64 = 0;
    let mut hasher = Sha256::new();
    loop {
        let n = reader.read(&mut buf).map_err(|e| {
            // Connessione azzerata, timeout o fine anticipata del corpo.
            ErroreTentativo::transitorio(PapErrore::dominio(
                "Download del modello di embedding interrotto. Verifica la connessione.",
                format!("{e} — {} (dopo {acc} byte)", r.url),
            ))
        })?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| {
            ErroreTentativo::definitivo(PapErrore::dominio(
                "Scrittura del modello di embedding sul disco non riuscita.",
                format!("{e} — percorso: {}", dest_tmp.display()),
            ))
        })?;
        hasher.update(&buf[..n]);
        acc += n as u64;
        // Limiti complessivi: finali (non si ritenta), il temporaneo lo toglie il chiamante.
        if acc > r.limite_byte {
            return Err(troppo_grande(r, acc));
        }
        if inizio.elapsed() > opz.durata_massima {
            return Err(ErroreTentativo::definitivo(PapErrore::dominio(
                "Il download del modello di embedding è troppo lento e viene interrotto. Riprova più tardi.",
                format!(
                    "durata massima di {} s superata dopo {acc} byte — {}",
                    opz.durata_massima.as_secs(),
                    r.url
                ),
            )));
        }
        if acc - ultimo_evento >= EVENTO_PROGRESSO_OGNI_BYTE {
            emetti(opz, r, acc, total);
            ultimo_evento = acc;
        }
    }
    out.flush().map_err(|e| {
        ErroreTentativo::definitivo(PapErrore::dominio(
            "Scrittura del modello di embedding sul disco non riuscita.",
            format!("{e} — percorso: {}", dest_tmp.display()),
        ))
    })?;
    if let Some(attesi) = total {
        if attesi != acc {
            return Err(ErroreTentativo::transitorio(PapErrore::dominio(
                "Download del modello di embedding interrotto. Verifica la connessione.",
                format!("corpo troncato: {acc} byte su {attesi} — {}", r.url),
            )));
        }
    }
    emetti(opz, r, acc, total);

    // Fix #458: integrità verificata PRIMA che il file sia usato. Un mismatch
    // su un file appena scaricato può essere un corpo alterato in transito
    // (proxy, CDN): vale un secondo tentativo.
    let digest: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !digest.eq_ignore_ascii_case(r.sha256) {
        return Err(ErroreTentativo::transitorio(errore_integrita(
            r.nome,
            r.url,
            acc,
            r.sha256,
            &digest,
        )));
    }
    out.seek(SeekFrom::Start(0)).map_err(|e| {
        ErroreTentativo::definitivo(PapErrore::dominio(
            "Lettura del file scaricato non riuscita.",
            format!("{e} — percorso: {}", dest_tmp.display()),
        ))
    })?;
    Ok((out, acc))
}

fn troppo_grande(r: &Richiesta<'_>, byte: u64) -> ErroreTentativo {
    ErroreTentativo::definitivo(PapErrore::dominio(
        "Il file del modello di embedding è più grande del previsto: download interrotto.",
        format!("{} supera il limite di {} byte (visti {byte}) — {}", r.nome, r.limite_byte, r.url),
    ))
}

/// Guardia RAII: rimuove il file temporaneo su OGNI uscita (successo, errore,
/// panic). `remove_file` non segue i symlink.
struct FileTemporaneo(PathBuf);

impl Drop for FileTemporaneo {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Scarica e verifica in `dest_tmp`, con UN tentativo in più (dopo una breve
/// pausa) per gli errori transitori. Ritorna il file verificato, riavvolto.
fn scarica_verificato(
    r: &Richiesta<'_>,
    dest_tmp: &Path,
    opz: &Opzioni<'_>,
) -> Result<(File, u64), PapErrore> {
    let mut tentativo = 1;
    loop {
        // Fix #569: un residuo (anche un symlink pre-piazzato) si rimuove
        // PRIMA di `create_new`; se ricompare nel frattempo, `create_new`
        // fallisce chiuso.
        let _ = fs::remove_file(dest_tmp);
        match tentativo_di_download(r, dest_tmp, opz) {
            Ok(v) => return Ok(v),
            Err(e) => {
                let _ = fs::remove_file(dest_tmp);
                if !e.transitorio || tentativo >= TENTATIVI_PER_FILE {
                    return Err(e.errore);
                }
                log::warn!(
                    "embeddings: download di {} non riuscito (tentativo {tentativo}/{TENTATIVI_PER_FILE}): \
                     {} — riprovo tra {} s",
                    r.nome,
                    e.errore,
                    opz.attesa_riprova.as_secs()
                );
                std::thread::sleep(opz.attesa_riprova);
                tentativo += 1;
            }
        }
    }
}

/// Su Windows un file tenuto aperto da un altro processo (o da una Session
/// caricata) non si può sostituire: l'errore grezzo del sistema non aiuta,
/// quindi si indica cosa fare. Altrove resta il messaggio di base.
pub(crate) fn messaggio_sostituzione(errore: &std::io::Error, base: &str) -> String {
    if cfg!(windows) && errore.kind() == std::io::ErrorKind::PermissionDenied {
        format!("{base} Un file è in uso: chiudi e riapri l'app, poi premi Ripara.")
    } else {
        base.to_string()
    }
}

fn crea_cartella(path: &Path, messaggio: &str) -> Result<(), PapErrore> {
    fs::create_dir_all(path).map_err(|e| {
        PapErrore::dominio(messaggio, format!("{e} — percorso: {}", path.display()))
    })
}

/// File del modello: download verificato + `rename` atomico in `dest`.
fn scarica_modello(
    art: &ArtefattoModello,
    indice: usize,
    totale: usize,
    opz: &Opzioni<'_>,
) -> Result<(), PapErrore> {
    if let Some(parent) = art.dest.parent() {
        crea_cartella(parent, "Impossibile preparare la cartella del modello di embedding.")?;
    }
    let dest_tmp = art.dest.with_extension("download-partial");
    let _tmp = FileTemporaneo(dest_tmp.clone());
    let r = Richiesta {
        url: &art.url,
        nome: &art.nome,
        sha256: &art.sha256,
        indice,
        totale,
        limite_byte: art.dim_stimata * FATTORE_LIMITE_DIMENSIONE,
    };
    let (file, _) = scarica_verificato(&r, &dest_tmp, opz)?;
    drop(file);
    fs::rename(&dest_tmp, &art.dest).map_err(|e| {
        PapErrore::dominio(
            messaggio_sostituzione(&e, "Impossibile spostare il modello di embedding scaricato nella posizione finale."),
            format!("{e} — da: {} a: {}", dest_tmp.display(), art.dest.display()),
        )
    })
}

/// Archivio di ONNX Runtime: scaricato in streaming su un file temporaneo
/// (nessun buffer in memoria), verificato, poi la libreria è estratta dallo
/// STESSO descrittore già verificato e il file estratto è ri-verificato con
/// l'hash pinnato. Il temporaneo si rimuove su ogni percorso.
fn scarica_runtime(
    art: &ArtefattoRuntime,
    indice: usize,
    totale: usize,
    opz: &Opzioni<'_>,
) -> Result<(), PapErrore> {
    let cartella = art.lib_path.parent().ok_or_else(|| {
        PapErrore::dominio(
            "Percorso di estrazione del modello di embedding non valido.",
            format!("lib_path senza parent: {}", art.lib_path.display()),
        )
    })?;
    crea_cartella(cartella, "Impossibile preparare la cartella di estrazione di libonnxruntime.")?;
    let tmp_path = cartella.join(format!("{}.download-partial", art.nome_archivio));
    // Dichiarata PRIMA del file: è rilasciata dopo (su Windows non si può
    // cancellare un file ancora aperto).
    let _tmp = FileTemporaneo(tmp_path.clone());
    let r = Richiesta {
        url: &art.url,
        nome: &art.nome_archivio,
        sha256: &art.sha256_archivio,
        indice,
        totale,
        limite_byte: DIM_STIMATA_ARCHIVIO_ORT * FATTORE_LIMITE_DIMENSIONE,
    };
    let (archivio, _) = scarica_verificato(&r, &tmp_path, opz)?;
    estrai_libonnxruntime(&archivio, &art.path_in_archivio, &art.lib_path)?;
    drop(archivio);

    // Difesa in profondità: il file estratto ha un hash pinnato proprio.
    let estratta = hash_file(&art.lib_path).map_err(|e| {
        PapErrore::dominio(
            "Impossibile verificare libonnxruntime appena estratta.",
            format!("{e} — percorso: {}", art.lib_path.display()),
        )
    })?;
    if !estratta.eq_ignore_ascii_case(&art.sha256_lib) {
        let dimensione = fs::metadata(&art.lib_path).map(|m| m.len()).unwrap_or(0);
        let _ = fs::remove_file(&art.lib_path);
        return Err(errore_integrita(
            nome_libonnxruntime(),
            &art.lib_path.display().to_string(),
            dimensione,
            &art.sha256_lib,
            &estratta,
        ));
    }
    log::info!("libonnxruntime estratta in {}", art.lib_path.display());
    Ok(())
}

/// Verifica la cache e riscarica solo ciò che manca o è danneggiato.
///
/// Ordine: piano (hash dei file presenti) → spazio libero → rimozione dei
/// file danneggiati → download di ciascun file. Se tutto è integro non fa
/// nulla e non crea cartelle.
pub(crate) fn scarica_o_ripara(src: &Sorgenti, opz: &Opzioni<'_>) -> Result<Rapporto, PapErrore> {
    let piano = pianifica(src);
    if piano.numero_file() == 0 {
        log::info!("embeddings: cache completa e integra, niente da scaricare");
        return Ok(Rapporto::default());
    }
    controlla_spazio(src, &piano, opz)?;

    // I file danneggiati si tolgono PRIMA: se il download poi fallisce, lo
    // stato diventa «non scaricato» (onesto) invece di restare «pronto» con un
    // file che non supera la verifica.
    for &i in &piano.modello_da_scaricare {
        if src.modello[i].dest.is_file() {
            rimuovi_danneggiato(&src.modello[i].dest);
        }
    }
    if piano.runtime_da_scaricare && src.runtime.lib_path.is_file() {
        rimuovi_danneggiato(&src.runtime.lib_path);
    }

    let totale = piano.numero_file();
    let mut indice = 0;
    let mut scaricati = Vec::with_capacity(totale);
    for &i in &piano.modello_da_scaricare {
        indice += 1;
        let art = &src.modello[i];
        scarica_modello(art, indice, totale, opz)?;
        scaricati.push(art.nome.clone());
    }
    if piano.runtime_da_scaricare {
        indice += 1;
        scarica_runtime(&src.runtime, indice, totale, opz)?;
        scaricati.push(nome_libonnxruntime().to_string());
    }
    Ok(Rapporto { scaricati, danneggiati: piano.danneggiati })
}

fn rimuovi_danneggiato(path: &Path) {
    if let Err(e) = fs::remove_file(path) {
        log::warn!("embeddings: impossibile rimuovere {}: {e}", path.display());
    }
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
pub(crate) fn ort_release_filename() -> Result<(String, String, &'static str, &'static str), PapErrore> {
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


#[cfg(test)]
pub(crate) mod test {
    use super::*;

    // ─────────── #767: download, cache che si ripara, spazio su disco ───────────

    use crate::embeddings::sha256_hex;
    use crate::embeddings_archivio::test::tar_gz_sintetico_con_prefisso_e_symlink;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    /// Risposta scriptata del server di prova.
    pub(crate) enum Risposta {
        Corpo(Vec<u8>),
        Stato(u16),
        /// Dichiara `dichiarata` byte ma ne invia solo `inviati`, poi chiude.
        Troncata { dichiarata: usize, inviati: Vec<u8> },
        /// 302 con `Location` verso l'URL dato.
        Redirect(String),
        /// Dichiara `dichiarata` byte e ne invia uno ogni `pausa_ms`.
        Lenta { dichiarata: usize, pausa_ms: u64 },
    }

    /// Server HTTP minimale su localhost: serve le risposte in ordine, una per
    /// connessione, e conta le richieste ricevute. Esercita il VERO client
    /// `ureq` del download.
    pub(crate) struct ServerProva {
        pub(crate) url: String,
        pub(crate) richieste: Arc<AtomicUsize>,
    }

    pub(crate) fn avvia_server(risposte: Vec<Risposta>) -> ServerProva {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        let richieste = Arc::new(AtomicUsize::new(0));
        let conta = Arc::clone(&richieste);
        std::thread::spawn(move || {
            for risposta in risposte {
                let Ok((mut sock, _)) = listener.accept() else { return };
                conta.fetch_add(1, Ordering::SeqCst);
                let mut req = [0u8; 4096];
                let mut letti = 0;
                while letti < req.len() {
                    match sock.read(&mut req[letti..]) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            letti += n;
                            if req[..letti].windows(4).any(|w| w == b"\r\n\r\n") {
                                break;
                            }
                        }
                    }
                }
                let mut location = String::new();
                let mut lenta = None;
                let (codice, dichiarata, corpo): (u16, usize, Vec<u8>) = match risposta {
                    Risposta::Corpo(c) => (200, c.len(), c),
                    Risposta::Stato(s) => (s, 0, Vec::new()),
                    Risposta::Troncata { dichiarata, inviati } => (200, dichiarata, inviati),
                    Risposta::Redirect(dove) => {
                        location = format!("Location: {dove}\r\n");
                        (302, 0, Vec::new())
                    }
                    Risposta::Lenta { dichiarata, pausa_ms } => {
                        lenta = Some(pausa_ms);
                        (200, dichiarata, Vec::new())
                    }
                };
                let testa = format!(
                    "HTTP/1.1 {codice} X\r\n{location}Content-Length: {dichiarata}\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(testa.as_bytes());
                if let Some(pausa_ms) = lenta {
                    for _ in 0..400 {
                        std::thread::sleep(Duration::from_millis(pausa_ms));
                        if sock.write_all(b"x").is_err() || sock.flush().is_err() {
                            break;
                        }
                    }
                }
                let _ = sock.write_all(&corpo);
                let _ = sock.flush();
            }
        });
        ServerProva { url, richieste }
    }

    pub(crate) fn libero_sempre(_: &Path) -> std::io::Result<u64> {
        Ok(u64::MAX)
    }

    pub(crate) fn registra_progressi() -> (Arc<Mutex<Vec<ProgressDownload>>>, impl Fn(ProgressDownload)) {
        let eventi = Arc::new(Mutex::new(Vec::new()));
        let copia = Arc::clone(&eventi);
        (eventi, move |p| copia.lock().unwrap().push(p))
    }

    fn artefatto(url: &str, dest: PathBuf, contenuto: &[u8]) -> ArtefattoModello {
        ArtefattoModello {
            url: url.to_string(),
            nome: "model.onnx".into(),
            dest,
            sha256: sha256_hex(contenuto),
            dim_stimata: MB,
        }
    }

    // — scarica_modello: percorso felice e tentativi —

    #[test]
    fn scarica_modello_ok_scrive_il_file_e_non_lascia_temporanei() {
        let dir = tempfile::tempdir().unwrap();
        let contenuto = vec![7u8; 600 * 1024];
        let server = avvia_server(vec![Risposta::Corpo(contenuto.clone())]);
        let art = artefatto(&server.url, dir.path().join("m/model.onnx"), &contenuto);
        let (eventi, progresso) = registra_progressi();
        let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &libero_sempre, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

        scarica_modello(&art, 1, 2, &opz).unwrap();

        assert_eq!(fs::read(&art.dest).unwrap(), contenuto);
        assert!(!art.dest.with_extension("download-partial").exists());
        let eventi = eventi.lock().unwrap();
        let ultimo = eventi.last().expect("almeno un evento di avanzamento");
        assert_eq!(ultimo.bytes, contenuto.len() as u64);
        assert_eq!(ultimo.total, Some(contenuto.len() as u64));
        assert_eq!((ultimo.indice_file, ultimo.totale_file), (1, 2));
        assert!(eventi.len() >= 2, "avanzamento intermedio + finale");
    }

    #[test]
    fn scarica_modello_riprova_una_volta_dopo_errori_transitori() {
        for transitorio in [503u16, 429, 500] {
            let dir = tempfile::tempdir().unwrap();
            let contenuto = b"contenuto buono".to_vec();
            let server = avvia_server(vec![Risposta::Stato(transitorio), Risposta::Corpo(contenuto.clone())]);
            let art = artefatto(&server.url, dir.path().join("model.onnx"), &contenuto);
            let (_e, progresso) = registra_progressi();
            let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &libero_sempre, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

            scarica_modello(&art, 1, 1, &opz).unwrap_or_else(|e| panic!("HTTP {transitorio}: {e}"));

            assert_eq!(server.richieste.load(Ordering::SeqCst), 2, "HTTP {transitorio}");
            assert_eq!(fs::read(&art.dest).unwrap(), contenuto);
        }
    }

    #[test]
    fn scarica_modello_riprova_dopo_corpo_troncato_a_meta() {
        let dir = tempfile::tempdir().unwrap();
        let contenuto = vec![1u8; 4096];
        let server = avvia_server(vec![
            Risposta::Troncata { dichiarata: contenuto.len(), inviati: contenuto[..1000].to_vec() },
            Risposta::Corpo(contenuto.clone()),
        ]);
        let art = artefatto(&server.url, dir.path().join("model.onnx"), &contenuto);
        let (_e, progresso) = registra_progressi();
        let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &libero_sempre, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

        scarica_modello(&art, 1, 1, &opz).unwrap();

        assert_eq!(server.richieste.load(Ordering::SeqCst), 2);
        assert_eq!(fs::read(&art.dest).unwrap(), contenuto);
    }

    #[test]
    fn scarica_modello_riprova_dopo_hash_errato_di_un_file_appena_scaricato() {
        let dir = tempfile::tempdir().unwrap();
        let buono = b"contenuto atteso".to_vec();
        let server = avvia_server(vec![
            Risposta::Corpo(b"alterato in transito".to_vec()),
            Risposta::Corpo(buono.clone()),
        ]);
        let art = artefatto(&server.url, dir.path().join("model.onnx"), &buono);
        let (_e, progresso) = registra_progressi();
        let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &libero_sempre, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

        scarica_modello(&art, 1, 1, &opz).unwrap();

        assert_eq!(server.richieste.load(Ordering::SeqCst), 2);
        assert_eq!(fs::read(&art.dest).unwrap(), buono);
    }

    #[test]
    fn scarica_modello_hash_errato_due_volte_fallisce_chiuso_e_pulisce() {
        let dir = tempfile::tempdir().unwrap();
        let buono = b"contenuto atteso".to_vec();
        let server = avvia_server(vec![
            Risposta::Corpo(b"sbagliato 1".to_vec()),
            Risposta::Corpo(b"sbagliato 2".to_vec()),
        ]);
        let art = artefatto(&server.url, dir.path().join("model.onnx"), &buono);
        let (_e, progresso) = registra_progressi();
        let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &libero_sempre, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

        let err = scarica_modello(&art, 1, 1, &opz).unwrap_err().to_string();

        assert!(err.contains("Verifica integrità fallita"), "{err}");
        assert_eq!(server.richieste.load(Ordering::SeqCst), 2, "un solo tentativo in più");
        assert!(!art.dest.exists(), "un file non verificato non deve mai diventare visibile");
        assert!(!art.dest.with_extension("download-partial").exists());
    }

    #[test]
    fn scarica_modello_non_riprova_sui_4xx_diversi_da_429() {
        for codice in [404u16, 403, 401] {
            let dir = tempfile::tempdir().unwrap();
            let server = avvia_server(vec![Risposta::Stato(codice), Risposta::Corpo(b"x".to_vec())]);
            let art = artefatto(&server.url, dir.path().join("model.onnx"), b"x");
            let (_e, progresso) = registra_progressi();
            let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &libero_sempre, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

            let err = scarica_modello(&art, 1, 1, &opz).unwrap_err().to_string();

            assert_eq!(server.richieste.load(Ordering::SeqCst), 1, "HTTP {codice}: nessun riprovo");
            assert!(!err.contains(&codice.to_string()) && !err.contains("127.0.0.1"), "messaggio utente: {err}");
            assert!(!art.dest.exists());
            assert!(!art.dest.with_extension("download-partial").exists());
        }
    }

    #[test]
    fn scarica_modello_errore_transitorio_persistente_si_ferma_al_secondo_tentativo() {
        let dir = tempfile::tempdir().unwrap();
        let server = avvia_server(vec![
            Risposta::Stato(503),
            Risposta::Stato(503),
            Risposta::Corpo(b"x".to_vec()),
        ]);
        let art = artefatto(&server.url, dir.path().join("model.onnx"), b"x");
        let (_e, progresso) = registra_progressi();
        let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &libero_sempre, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

        let err = scarica_modello(&art, 1, 1, &opz).unwrap_err().to_string();

        assert_eq!(server.richieste.load(Ordering::SeqCst), 2);
        assert!(err.contains("Riprova più tardi"), "{err}");
        assert!(!err.contains("503") && !err.contains("127.0.0.1"), "{err}");
    }

    #[test]
    fn scarica_modello_server_irraggiungibile_e_errore_utente_senza_dettagli() {
        let dir = tempfile::tempdir().unwrap();
        // Porta appena liberata: la connessione viene rifiutata.
        let porta = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let url = format!("http://127.0.0.1:{porta}/file");
        let art = artefatto(&url, dir.path().join("model.onnx"), b"x");
        let (_e, progresso) = registra_progressi();
        let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &libero_sempre, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

        let err = scarica_modello(&art, 1, 1, &opz).unwrap_err().to_string();

        assert!(err.contains("Verifica la connessione"), "{err}");
        assert!(!err.contains("127.0.0.1"), "{err}");
    }

    #[test]
    fn scarica_verificato_rifiuta_un_temporaneo_symlink_pre_piazzato_senza_seguirlo() {
        #[cfg(unix)]
        {
            let dir = tempfile::tempdir().unwrap();
            let fuori = tempfile::tempdir().unwrap();
            let bersaglio = fuori.path().join("non-toccare");
            let contenuto = b"ok".to_vec();
            let server = avvia_server(vec![Risposta::Corpo(contenuto.clone())]);
            let art = artefatto(&server.url, dir.path().join("model.onnx"), &contenuto);
            // Residuo ostile: symlink sul percorso temporaneo.
            std::os::unix::fs::symlink(&bersaglio, art.dest.with_extension("download-partial")).unwrap();
            let (_e, progresso) = registra_progressi();
            let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &libero_sempre, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

            scarica_modello(&art, 1, 1, &opz).unwrap();

            assert!(!bersaglio.exists(), "il bersaglio del symlink non deve mai essere scritto");
            assert_eq!(fs::read(&art.dest).unwrap(), contenuto);
        }
    }

    // — limiti complessivi e redirect —

    fn opzioni_di_prova<'a>(
        progresso: &'a dyn Fn(ProgressDownload),
        durata_massima: Duration,
        redirect_http_ammessi: bool,
    ) -> Opzioni<'a> {
        Opzioni {
            progresso,
            attesa_riprova: Duration::ZERO,
            spazio_libero: &libero_sempre,
            durata_massima,
            redirect_http_ammessi,
        }
    }

    #[test]
    fn file_oltre_il_doppio_della_dimensione_attesa_si_interrompe_subito_senza_riprovare() {
        let dir = tempfile::tempdir().unwrap();
        // dim_stimata = 1 MB → limite 2 MB; il server ne manda 5, senza Content-Length onesto
        // non serve: il tetto scatta comunque a stream in corso.
        let grande = vec![9u8; 5 * 1024 * 1024];
        let server = avvia_server(vec![
            Risposta::Troncata { dichiarata: 64 * 1024 * 1024, inviati: grande },
            Risposta::Corpo(b"x".to_vec()),
        ]);
        let art = artefatto(&server.url, dir.path().join("model.onnx"), b"x");
        let (eventi, progresso) = registra_progressi();
        let opz = opzioni_di_prova(&progresso, DURATA_MASSIMA_TENTATIVO, true);

        let err = scarica_modello(&art, 1, 1, &opz).unwrap_err().to_string();

        assert!(err.contains("più grande del previsto"), "{err}");
        assert_eq!(server.richieste.load(Ordering::SeqCst), 1, "finale: nessun secondo tentativo");
        assert!(!art.dest.exists());
        assert!(!art.dest.with_extension("download-partial").exists());
        let massimo = eventi.lock().unwrap().iter().map(|e| e.bytes).max().unwrap_or(0);
        assert!(massimo <= 3 * 1024 * 1024, "interrotto presto, non a fine stream: {massimo}");
    }

    #[test]
    fn content_length_oltre_il_limite_e_rifiutato_prima_di_leggere_il_corpo() {
        let dir = tempfile::tempdir().unwrap();
        let server = avvia_server(vec![Risposta::Troncata { dichiarata: 100 * 1024 * 1024, inviati: vec![] }]);
        let art = artefatto(&server.url, dir.path().join("model.onnx"), b"x");
        let (eventi, progresso) = registra_progressi();
        let opz = opzioni_di_prova(&progresso, DURATA_MASSIMA_TENTATIVO, true);

        let err = scarica_modello(&art, 1, 1, &opz).unwrap_err().to_string();

        assert!(err.contains("più grande del previsto"), "{err}");
        assert_eq!(server.richieste.load(Ordering::SeqCst), 1);
        assert!(eventi.lock().unwrap().is_empty());
        assert!(!art.dest.with_extension("download-partial").exists());
    }

    #[test]
    fn server_che_gocciola_byte_supera_la_durata_massima_ed_e_finale() {
        let dir = tempfile::tempdir().unwrap();
        let server = avvia_server(vec![
            Risposta::Lenta { dichiarata: 1024 * 1024, pausa_ms: 40 },
            Risposta::Corpo(b"x".to_vec()),
        ]);
        let art = artefatto(&server.url, dir.path().join("model.onnx"), b"x");
        let (_e, progresso) = registra_progressi();
        let opz = opzioni_di_prova(&progresso, Duration::from_millis(300), true);
        let inizio = Instant::now();

        let err = scarica_modello(&art, 1, 1, &opz).unwrap_err().to_string();

        assert!(err.contains("troppo lento"), "{err}");
        assert!(inizio.elapsed() < Duration::from_secs(10));
        assert_eq!(server.richieste.load(Ordering::SeqCst), 1, "finale: nessun secondo tentativo");
        assert!(!art.dest.exists());
        assert!(!art.dest.with_extension("download-partial").exists());
    }

    #[test]
    fn redirect_verso_http_e_rifiutato_in_produzione_senza_seguirlo() {
        let dir = tempfile::tempdir().unwrap();
        let destinazione = avvia_server(vec![Risposta::Corpo(b"x".to_vec())]);
        let origine = avvia_server(vec![Risposta::Redirect(destinazione.url.clone())]);
        let art = artefatto(&origine.url, dir.path().join("model.onnx"), b"x");
        let (_e, progresso) = registra_progressi();
        // `redirect_http_ammessi: false` è il comportamento reale.
        let opz = opzioni_di_prova(&progresso, DURATA_MASSIMA_TENTATIVO, false);

        let err = scarica_modello(&art, 1, 1, &opz).unwrap_err().to_string();

        assert!(err.contains("indirizzo non sicuro"), "{err}");
        assert!(!err.contains("127.0.0.1"), "{err}");
        assert_eq!(destinazione.richieste.load(Ordering::SeqCst), 0, "il redirect http non si segue");
        assert_eq!(origine.richieste.load(Ordering::SeqCst), 1, "finale: nessun riprovo");
        assert!(!art.dest.exists());
    }

    #[test]
    fn redirect_ammesso_viene_seguito_e_il_file_arriva() {
        let dir = tempfile::tempdir().unwrap();
        let contenuto = b"dopo il redirect".to_vec();
        let destinazione = avvia_server(vec![Risposta::Corpo(contenuto.clone())]);
        let origine = avvia_server(vec![Risposta::Redirect(destinazione.url.clone())]);
        let art = artefatto(&origine.url, dir.path().join("model.onnx"), &contenuto);
        let (_e, progresso) = registra_progressi();
        let opz = opzioni_di_prova(&progresso, DURATA_MASSIMA_TENTATIVO, true);

        scarica_modello(&art, 1, 1, &opz).unwrap();

        assert_eq!(fs::read(&art.dest).unwrap(), contenuto);
        assert_eq!(destinazione.richieste.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn troppi_redirect_si_fermano_con_errore_finale() {
        let dir = tempfile::tempdir().unwrap();
        let server = avvia_server(
            (0..10).map(|_| Risposta::Redirect("/file".to_string())).collect(),
        );
        let art = artefatto(&server.url, dir.path().join("model.onnx"), b"x");
        let (_e, progresso) = registra_progressi();
        let opz = opzioni_di_prova(&progresso, DURATA_MASSIMA_TENTATIVO, true);

        let err = scarica_modello(&art, 1, 1, &opz).unwrap_err().to_string();

        assert!(err.contains("reindirizzato troppe volte"), "{err}");
        assert_eq!(server.richieste.load(Ordering::SeqCst) as u32, REDIRECT_MASSIMI + 1);
    }

    #[test]
    fn redirect_senza_location_o_verso_schema_diverso_e_rifiutato() {
        let (_e, progresso) = registra_progressi();
        let opz = opzioni_di_prova(&progresso, DURATA_MASSIMA_TENTATIVO, false);
        for location in ["ftp://host/file", "file:///etc/passwd"] {
            let dir = tempfile::tempdir().unwrap();
            let server = avvia_server(vec![Risposta::Redirect(location.to_string())]);
            let art = artefatto(&server.url, dir.path().join("model.onnx"), b"x");
            assert!(scarica_modello(&art, 1, 1, &opz).is_err(), "{location}");
            assert_eq!(server.richieste.load(Ordering::SeqCst), 1);
        }
    }

    #[test]
    fn errore_di_sostituzione_su_windows_suggerisce_di_riaprire_l_app() {
        let e = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let msg = messaggio_sostituzione(&e, "Impossibile spostare il file.");
        if cfg!(windows) {
            assert!(msg.contains("Chiudi e riapri l'app, poi premi Ripara"), "{msg}");
        } else {
            assert_eq!(msg, "Impossibile spostare il file.");
        }
        let altro = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert_eq!(messaggio_sostituzione(&altro, "base"), "base");
    }

    // — runtime: archivio in streaming su file, estrazione, verifica —

    pub(crate) fn artefatto_runtime(url: &str, dir: &Path, archivio: &[u8], lib: &[u8]) -> ArtefattoRuntime {
        ArtefattoRuntime {
            url: url.to_string(),
            nome_archivio: "onnxruntime-test.tgz".into(),
            sha256_archivio: sha256_hex(archivio),
            path_in_archivio: "onnxruntime-test/lib/libonnxruntime.so".into(),
            lib_path: dir.join("onnxruntime").join("libonnxruntime.so"),
            sha256_lib: sha256_hex(lib),
        }
    }

    #[test]
    fn scarica_runtime_ok_estrae_verifica_e_toglie_il_temporaneo() {
        let dir = tempfile::tempdir().unwrap();
        let lib = b"libreria-finta-onnxruntime";
        let archivio = tar_gz_sintetico_con_prefisso_e_symlink(lib);
        let server = avvia_server(vec![Risposta::Corpo(archivio.clone())]);
        let art = artefatto_runtime(&server.url, dir.path(), &archivio, lib);
        let (_e, progresso) = registra_progressi();
        let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &libero_sempre, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

        scarica_runtime(&art, 1, 1, &opz).unwrap();

        assert_eq!(fs::read(&art.lib_path).unwrap(), lib);
        let residui: Vec<_> = fs::read_dir(art.lib_path.parent().unwrap())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(residui, vec!["libonnxruntime.so".to_string()], "nessun temporaneo residuo");
    }

    #[test]
    fn scarica_runtime_archivio_con_hash_errato_non_estrae_e_pulisce() {
        let dir = tempfile::tempdir().unwrap();
        let lib = b"libreria";
        let archivio = tar_gz_sintetico_con_prefisso_e_symlink(lib);
        let server = avvia_server(vec![Risposta::Corpo(archivio.clone()), Risposta::Corpo(archivio.clone())]);
        let mut art = artefatto_runtime(&server.url, dir.path(), &archivio, lib);
        art.sha256_archivio = sha256_hex(b"altro");
        let (_e, progresso) = registra_progressi();
        let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &libero_sempre, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

        let err = scarica_runtime(&art, 1, 1, &opz).unwrap_err().to_string();

        assert!(err.contains("Verifica integrità fallita"), "{err}");
        assert!(!art.lib_path.exists());
        let cartella = art.lib_path.parent().unwrap();
        assert_eq!(fs::read_dir(cartella).unwrap().count(), 0, "nessun temporaneo residuo");
    }

    #[test]
    fn scarica_runtime_libreria_estratta_con_hash_diverso_viene_scartata() {
        let dir = tempfile::tempdir().unwrap();
        let archivio = tar_gz_sintetico_con_prefisso_e_symlink(b"contenuto reale");
        let server = avvia_server(vec![Risposta::Corpo(archivio.clone())]);
        // Hash dell'archivio corretto, hash del file estratto sbagliato.
        let art = artefatto_runtime(&server.url, dir.path(), &archivio, b"un altro contenuto");
        let (_e, progresso) = registra_progressi();
        let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &libero_sempre, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

        let err = scarica_runtime(&art, 1, 1, &opz).unwrap_err().to_string();

        assert!(err.contains("Verifica integrità fallita"), "{err}");
        assert!(!art.lib_path.exists(), "una libreria non verificata non deve restare su disco");
    }

    // — pianificazione: i file presenti si verificano —

    pub(crate) fn sorgenti_di_prova(dir: &Path, url: &str, contenuti: &[(&str, &[u8])], lib: &[u8], archivio: &[u8]) -> Sorgenti {
        Sorgenti {
            dir_dati: dir.to_path_buf(),
            modello: contenuti
                .iter()
                .map(|(nome, c)| ArtefattoModello {
                    url: format!("{url}?{nome}"),
                    nome: (*nome).to_string(),
                    dest: dir.join("models").join(nome),
                    sha256: sha256_hex(c),
                    dim_stimata: MB,
                })
                .collect(),
            runtime: artefatto_runtime(url, dir, archivio, lib),
        }
    }

    #[test]
    fn pianifica_salta_i_file_integri_e_segnala_i_danneggiati_e_i_mancanti() {
        let dir = tempfile::tempdir().unwrap();
        let archivio = tar_gz_sintetico_con_prefisso_e_symlink(b"lib");
        let src = sorgenti_di_prova(
            dir.path(),
            "http://x/y",
            &[("model.onnx", b"buono"), ("tokenizer.json", b"tok"), ("altro.bin", b"zzz")],
            b"lib",
            &archivio,
        );
        fs::create_dir_all(dir.path().join("models")).unwrap();
        fs::write(dir.path().join("models/model.onnx"), b"CORROTTO").unwrap();
        fs::write(dir.path().join("models/tokenizer.json"), b"tok").unwrap();
        // altro.bin manca. La libreria è presente e integra.
        fs::create_dir_all(src.runtime.lib_path.parent().unwrap()).unwrap();
        fs::write(&src.runtime.lib_path, b"lib").unwrap();

        let piano = pianifica(&src);

        assert_eq!(piano.modello_da_scaricare, vec![0, 2], "corrotto + mancante, non il file integro");
        assert_eq!(piano.danneggiati, vec!["model.onnx".to_string()]);
        assert!(!piano.runtime_da_scaricare);
    }

    #[test]
    fn pianifica_segnala_la_libreria_danneggiata_o_mancante() {
        let dir = tempfile::tempdir().unwrap();
        let src = sorgenti_di_prova(dir.path(), "http://x/y", &[], b"lib", b"arc");
        assert!(pianifica(&src).runtime_da_scaricare, "mancante");

        fs::create_dir_all(src.runtime.lib_path.parent().unwrap()).unwrap();
        fs::write(&src.runtime.lib_path, b"danneggiata").unwrap();
        let piano = pianifica(&src);
        assert!(piano.runtime_da_scaricare, "danneggiata");
        assert_eq!(piano.danneggiati.len(), 1);

        fs::write(&src.runtime.lib_path, b"lib").unwrap();
        assert_eq!(pianifica(&src), Piano::default(), "integra: niente da fare");
    }

    // — scarica_o_ripara end to end —

    #[test]
    fn scarica_o_ripara_riscarica_solo_i_file_guasti_e_ripristina_la_cache() {
        let dir = tempfile::tempdir().unwrap();
        let lib = b"libreria";
        let archivio = tar_gz_sintetico_con_prefisso_e_symlink(lib);
        // Il server serve, nell'ordine: il modello (guasto) e l'archivio (lib mancante).
        let server = avvia_server(vec![Risposta::Corpo(b"modello buono".to_vec()), Risposta::Corpo(archivio.clone())]);
        let src = sorgenti_di_prova(
            dir.path(),
            &server.url,
            &[("model.onnx", b"modello buono"), ("tokenizer.json", b"tok")],
            lib,
            &archivio,
        );
        fs::create_dir_all(dir.path().join("models")).unwrap();
        fs::write(dir.path().join("models/model.onnx"), b"CORROTTO").unwrap();
        fs::write(dir.path().join("models/tokenizer.json"), b"tok").unwrap();
        let (eventi, progresso) = registra_progressi();
        let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &libero_sempre, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

        let rapporto = scarica_o_ripara(&src, &opz).unwrap();

        assert_eq!(rapporto.danneggiati, vec!["model.onnx".to_string()]);
        assert_eq!(rapporto.scaricati, vec!["model.onnx".to_string(), nome_libonnxruntime().to_string()]);
        assert_eq!(server.richieste.load(Ordering::SeqCst), 2, "il tokenizer integro non si riscarica");
        assert_eq!(fs::read(dir.path().join("models/model.onnx")).unwrap(), b"modello buono");
        assert_eq!(fs::read(&src.runtime.lib_path).unwrap(), lib);
        assert_eq!(pianifica(&src), Piano::default(), "dopo la riparazione la cache è integra");
        let eventi = eventi.lock().unwrap();
        assert!(eventi.iter().all(|e| e.totale_file == 2), "totale = file da scaricare");
        assert!(eventi.iter().any(|e| e.indice_file == 1) && eventi.iter().any(|e| e.indice_file == 2));
    }

    #[test]
    fn scarica_o_ripara_con_cache_integra_non_fa_richieste_ne_crea_nulla() {
        let dir = tempfile::tempdir().unwrap();
        let src = sorgenti_di_prova(dir.path(), "http://127.0.0.1:1/mai", &[("model.onnx", b"m")], b"lib", b"arc");
        fs::create_dir_all(dir.path().join("models")).unwrap();
        fs::write(dir.path().join("models/model.onnx"), b"m").unwrap();
        fs::create_dir_all(src.runtime.lib_path.parent().unwrap()).unwrap();
        fs::write(&src.runtime.lib_path, b"lib").unwrap();
        let (eventi, progresso) = registra_progressi();
        let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &libero_sempre, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

        assert_eq!(scarica_o_ripara(&src, &opz).unwrap(), Rapporto::default());
        assert!(eventi.lock().unwrap().is_empty());
    }

    #[test]
    fn scarica_o_ripara_un_download_fallito_lascia_il_file_guasto_rimosso() {
        let dir = tempfile::tempdir().unwrap();
        let server = avvia_server(vec![Risposta::Stato(404)]);
        let src = sorgenti_di_prova(dir.path(), &server.url, &[("model.onnx", b"buono")], b"lib", b"arc");
        fs::create_dir_all(dir.path().join("models")).unwrap();
        fs::write(dir.path().join("models/model.onnx"), b"CORROTTO").unwrap();
        let (_e, progresso) = registra_progressi();
        let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &libero_sempre, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

        assert!(scarica_o_ripara(&src, &opz).is_err());
        assert!(
            !dir.path().join("models/model.onnx").exists(),
            "meglio «non scaricato» che «pronto» con un file che non supera la verifica"
        );
    }

    // — spazio su disco —

    #[test]
    fn spazio_insufficiente_fallisce_prima_di_scrivere_con_messaggio_senza_percorso() {
        let dir = tempfile::tempdir().unwrap();
        let radice = dir.path().join("dati-app");
        let server = avvia_server(vec![Risposta::Corpo(b"m".to_vec())]);
        let src = sorgenti_di_prova(&radice, &server.url, &[("model.onnx", b"m")], b"lib", b"arc");
        let (eventi, progresso) = registra_progressi();
        let poco = |_: &Path| -> std::io::Result<u64> { Ok(10 * MB) };
        let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &poco, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

        let err = scarica_o_ripara(&src, &opz).unwrap_err().to_string();

        assert!(err.starts_with("Spazio su disco insufficiente: servono circa "), "{err}");
        assert!(err.contains(" MB liberi"), "{err}");
        assert!(!err.contains(dir.path().to_str().unwrap()), "il percorso non va nel messaggio utente: {err}");
        assert_eq!(server.richieste.load(Ordering::SeqCst), 0, "nessuna richiesta di rete");
        assert!(!radice.exists(), "nessuna cartella creata prima del controllo");
        assert!(eventi.lock().unwrap().is_empty());
    }

    #[test]
    fn spazio_necessario_somma_solo_cio_che_resta_da_scaricare_piu_il_margine() {
        let dir = tempfile::tempdir().unwrap();
        let src = sorgenti_di_prova(dir.path(), "http://x/y", &[("a", b"a"), ("b", b"b")], b"l", b"r");
        let solo_b = Piano { modello_da_scaricare: vec![1], ..Piano::default() };
        let con_rt = Piano { modello_da_scaricare: vec![0, 1], runtime_da_scaricare: true, ..Piano::default() };

        assert_eq!(spazio_necessario(&src, &solo_b), MB + MARGINE_SPAZIO);
        assert_eq!(
            spazio_necessario(&src, &con_rt),
            2 * MB + DIM_STIMATA_ARCHIVIO_ORT + DIM_STIMATA_LIBRERIA_ORT + MARGINE_SPAZIO
        );
    }

    #[test]
    fn spazio_misurabile_su_un_percorso_reale_e_non_nullo() {
        let dir = tempfile::tempdir().unwrap();
        let libero = spazio_libero_reale(dir.path()).expect("misura reale su una cartella esistente");
        assert!(libero > 0);
    }

    #[test]
    fn spazio_non_misurabile_non_blocca_il_download() {
        let dir = tempfile::tempdir().unwrap();
        let contenuto = b"m".to_vec();
        let server = avvia_server(vec![Risposta::Corpo(contenuto.clone())]);
        let mut src = sorgenti_di_prova(dir.path(), &server.url, &[("model.onnx", b"m")], b"lib", b"arc");
        // Solo il modello: la libreria è già presente e integra.
        fs::create_dir_all(src.runtime.lib_path.parent().unwrap()).unwrap();
        fs::write(&src.runtime.lib_path, b"lib").unwrap();
        src.modello[0].url = server.url.clone();
        let (_e, progresso) = registra_progressi();
        let guasta = |_: &Path| -> std::io::Result<u64> { Err(std::io::Error::other("non misurabile")) };
        let opz = Opzioni { progresso: &progresso, attesa_riprova: Duration::ZERO, spazio_libero: &guasta, durata_massima: DURATA_MASSIMA_TENTATIVO, redirect_http_ammessi: true };

        scarica_o_ripara(&src, &opz).unwrap();
        assert_eq!(fs::read(dir.path().join("models/model.onnx")).unwrap(), contenuto);
    }

    // — sorgenti reali —

    #[test]
    fn url_hf_usa_una_revisione_immutabile_non_main() {
        let url = url_hf("onnx/model_quantized.onnx");
        assert!(url.contains(&format!("/resolve/{HF_REVISIONE}/")), "{url}");
        assert!(!url.contains("/main/"), "{url}");
        assert_eq!(HF_REVISIONE.len(), 40);
        assert!(HF_REVISIONE.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn sorgenti_reali_hanno_url_hash_e_percorsi_coerenti() {
        let dir = tempfile::tempdir().unwrap();
        let src = sorgenti_reali(dir.path()).unwrap();
        assert_eq!(src.modello.len(), FILES_HF.len());
        for (art, (remoto, locale, sha, _)) in src.modello.iter().zip(FILES_HF) {
            assert!(art.url.ends_with(&format!("/{remoto}")), "{}", art.url);
            assert_eq!(art.sha256, *sha);
            assert!(art.dest.ends_with(locale));
        }
        assert!(src.runtime.url.contains(&format!("v{ORT_VERSION}/")));
        assert_eq!(src.runtime.lib_path, percorso_libonnxruntime_in(dir.path()));
    }

    // model_quantized.onnx = 118 308 126 byte, tokenizer.json = 17 082 913
    // byte (misurati alla revisione pinnata): la stima deve essere per eccesso.
    const _: () = assert!(DIM_STIMATA_MODELLO >= 118_308_126);
    const _: () = assert!(DIM_STIMATA_TOKENIZER >= 17_082_913);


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
    fn ort_release_filename_versione_consistente() {
        // Sentinel: il filename ritorna la stessa ORT_VERSION (no drift).
        let r = ort_release_filename().unwrap();
        let (filename, _sub, _sha256_archivio, _sha256_lib_estratta) = r;
        // Filename contiene sempre la versione configurata.
        assert!(filename.contains(ORT_VERSION));
    }
}
