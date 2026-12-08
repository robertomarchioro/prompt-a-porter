// Modulo embeddings_backfill — calcolo degli embedding mancanti.
//
// Calcola l'embedding di ogni prompt (e di ogni tag) che non ce l'ha
// ancora. Idempotente: salta chi ce l'ha già, quindi si può lanciare quante
// volte si vuole.
//
// Parte da solo in background ogni volta che il modello risulta caricato
// (caricamento in background, «Inizializza», «Riprova», «Ripara», sblocco
// del vault) e a mano con il pulsante «Calcola embedding» delle
// Impostazioni. L'avanzamento è un conteggio ASSOLUTO («prompt presenti N,
// analizzati M»), lo stesso che il comando `embeddings_conteggio` restituisce
// a richiesta, così la UI non deve sommare delta.
//
// Strategia:
// - Batch di BATCH_SIZE elementi; il lock del vault è preso solo per leggere
//   i candidati e per scrivere gli embedding, non durante il calcolo.
// - Un elemento il cui calcolo o salvataggio fallisce va in `falliti` e non
//   viene più riletto in questa esecuzione: niente cicli infiniti, e gli
//   altri vanno avanti. Si ritenta al backfill successivo.
// - Se la Session non è caricata il loop esce senza errore e lo segnala in
//   `saltati_no_session`.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::{params, Connection};
use serde::Serialize;
use tauri::{Emitter, Manager};

use crate::embeddings::{compute_embedding_opt, EmbeddingsState};
use crate::embeddings_store;
use crate::errore::PapErrore;
use crate::vault::VaultState;

/// Quanti elementi per ciclo: il lock del vault è rilasciato fra un ciclo e
/// l'altro, così le altre operazioni (lista, salvataggio) non aspettano.
const BATCH_SIZE: usize = 10;

/// Evento di avanzamento, con un [`ConteggioEmbeddings`] assoluto.
pub const EVENTO_BACKFILL_PROGRESSO: &str = "embeddings:backfill:progress";

/// Evento di fine backfill, con l'[`EsitoBackfill`].
pub const EVENTO_BACKFILL_TERMINATO: &str = "embeddings:backfill:terminato";

/// Stato del calcolo: quanti prompt ci sono e quanti hanno l'embedding.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct ConteggioEmbeddings {
    /// Prompt presenti (non nel cestino).
    pub totale: usize,
    /// Di questi, quanti hanno già l'embedding.
    pub analizzati: usize,
    /// Un backfill è in corso in questo momento.
    pub in_corso: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct EsitoBackfill {
    pub prompt_processati: usize,
    pub tag_processati: usize,
    pub saltati_no_session: usize,
    pub errori: usize,
    /// Conteggio a fine esecuzione.
    pub conteggio: ConteggioEmbeddings,
}

/// Un solo backfill alla volta: un secondo avvio mentre il primo gira è
/// inutile (idempotente) e si contenderebbe il lock del vault.
static BACKFILL_IN_CORSO: AtomicBool = AtomicBool::new(false);

/// Libera [`BACKFILL_IN_CORSO`] anche se il thread va in panic.
struct ResetInCorso;

impl Drop for ResetInCorso {
    fn drop(&mut self) {
        BACKFILL_IN_CORSO.store(false, Ordering::SeqCst);
    }
}

pub fn in_corso() -> bool {
    BACKFILL_IN_CORSO.load(Ordering::SeqCst)
}

/// Prompt presenti e prompt con embedding, letti dal vault.
pub(crate) fn conta(conn: &Connection) -> Result<(usize, usize), PapErrore> {
    let totale: i64 =
        conn.query_row("SELECT COUNT(*) FROM Prompts WHERE DeletedAt IS NULL", [], |r| r.get(0))?;
    let analizzati: i64 = conn.query_row(
        "SELECT COUNT(*) FROM Prompts p
         WHERE p.DeletedAt IS NULL
           AND EXISTS (SELECT 1 FROM PromptsEmbeddings e WHERE e.PromptId = p.Id)",
        [],
        |r| r.get(0),
    )?;
    Ok((totale as usize, analizzati as usize))
}

fn conteggio(vault: &VaultState) -> Result<ConteggioEmbeddings, PapErrore> {
    let (totale, analizzati) = vault.with_conn(conta)?;
    Ok(ConteggioEmbeddings {
        totale,
        analizzati,
        in_corso: in_corso(),
    })
}

#[derive(Clone, Copy)]
enum Tipo {
    Prompt,
    Tag,
}

impl Tipo {
    fn etichetta(self) -> &'static str {
        match self {
            Tipo::Prompt => "prompt",
            Tipo::Tag => "tag",
        }
    }
}

/// Fino a `limite` elementi senza embedding, con il testo da cui calcolarlo.
/// Per i prompt è lo stesso testo del salvataggio
/// ([`crate::editor::testo_per_embedding`]).
fn candidati(conn: &Connection, tipo: Tipo, limite: usize) -> Result<Vec<(String, String)>, PapErrore> {
    let sql = match tipo {
        Tipo::Prompt => {
            "SELECT p.Id, p.Title, p.Description, p.Body FROM Prompts p
             WHERE p.DeletedAt IS NULL
               AND NOT EXISTS (SELECT 1 FROM PromptsEmbeddings e WHERE e.PromptId = p.Id)
             ORDER BY p.Id
             LIMIT ?1"
        }
        Tipo::Tag => {
            "SELECT t.Id, t.Name, NULL, '' FROM Tags t
             WHERE t.DeletedAt IS NULL
               AND NOT EXISTS (SELECT 1 FROM TagsEmbeddings e WHERE e.TagId = t.Id)
             ORDER BY t.Id
             LIMIT ?1"
        }
    };
    let mut stmt = conn.prepare(sql)?;
    let righe = stmt
        .query_map(params![limite as i64], |row| {
            let testo = crate::editor::testo_per_embedding(
                &row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?.as_deref(),
                &row.get::<_, String>(3)?,
            );
            Ok((row.get::<_, String>(0)?, testo))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(righe)
}

/// Esito del loop su un tipo.
#[derive(Default)]
struct EsitoLoop {
    processati: usize,
    errori: usize,
    senza_session: bool,
}

fn esegui_loop(
    vault: &VaultState,
    rt_state: &EmbeddingsState,
    tipo: Tipo,
    dopo_ogni_batch: &dyn Fn(),
) -> Result<EsitoLoop, PapErrore> {
    let mut esito = EsitoLoop::default();
    let mut falliti: HashSet<String> = HashSet::new();

    loop {
        // Si chiedono anche i falliti, che restano senza embedding e
        // tornerebbero in testa: si scartano qui.
        let da_fare: Vec<(String, String)> = vault
            .with_conn(|conn| candidati(conn, tipo, BATCH_SIZE + falliti.len()))?
            .into_iter()
            .filter(|(id, _)| !falliti.contains(id))
            .take(BATCH_SIZE)
            .collect();
        if da_fare.is_empty() {
            break;
        }

        let mut calcolati: Vec<(String, Vec<f32>)> = Vec::with_capacity(da_fare.len());
        for (id, testo) in &da_fare {
            match compute_embedding_opt(rt_state, testo) {
                Ok(Some(emb)) => calcolati.push((id.clone(), emb)),
                Ok(None) => {
                    log::info!(
                        "embeddings_backfill: modello non caricato, {} interrotti",
                        tipo.etichetta()
                    );
                    esito.senza_session = true;
                    return Ok(esito);
                }
                Err(e) => {
                    log::error!("embeddings_backfill: calcolo fallito per {id}: {e}");
                    falliti.insert(id.clone());
                    esito.errori += 1;
                }
            }
        }

        vault.with_conn(|conn| {
            for (id, emb) in &calcolati {
                let salvato = match tipo {
                    Tipo::Prompt => embeddings_store::upsert_embedding(conn, id, emb),
                    Tipo::Tag => embeddings_store::upsert_tag_embedding(conn, id, emb),
                };
                match salvato {
                    Ok(()) => esito.processati += 1,
                    Err(e) => {
                        log::error!("embeddings_backfill: salvataggio fallito per {id}: {e}");
                        falliti.insert(id.clone());
                        esito.errori += 1;
                    }
                }
            }
            Ok(())
        })?;
        dopo_ogni_batch();
    }
    Ok(esito)
}

/// Il backfill vero e proprio: prima i prompt, poi i tag. `progresso` riceve
/// il conteggio assoluto dopo ogni batch di prompt.
pub(crate) fn esegui(
    vault: &VaultState,
    rt_state: &EmbeddingsState,
    progresso: &dyn Fn(ConteggioEmbeddings),
) -> Result<EsitoBackfill, PapErrore> {
    let (totale, gia_fatti) = vault.with_conn(conta)?;
    log::info!("embeddings_backfill: {gia_fatti}/{totale} prompt hanno già l'embedding");

    let notifica = || match conteggio(vault) {
        Ok(c) => progresso(c),
        Err(e) => log::warn!("embeddings_backfill: conteggio non letto: {e}"),
    };
    let prompt = esegui_loop(vault, rt_state, Tipo::Prompt, &notifica)?;
    let tag = if prompt.senza_session {
        EsitoLoop { senza_session: true, ..EsitoLoop::default() }
    } else {
        esegui_loop(vault, rt_state, Tipo::Tag, &|| {})?
    };

    let conteggio_finale = conteggio(vault)?;
    let saltati_no_session = if prompt.senza_session || tag.senza_session {
        conteggio_finale.totale - conteggio_finale.analizzati
    } else {
        0
    };
    log::info!(
        "embeddings_backfill: completato. prompt={}, tag={}, analizzati {}/{}, saltati_no_session={saltati_no_session}, errori={}",
        prompt.processati,
        tag.processati,
        conteggio_finale.analizzati,
        conteggio_finale.totale,
        prompt.errori + tag.errori
    );
    Ok(EsitoBackfill {
        prompt_processati: prompt.processati,
        tag_processati: tag.processati,
        saltati_no_session,
        errori: prompt.errori + tag.errori,
        conteggio: conteggio_finale,
    })
}

/// Calcola in background gli embedding mancanti. Non blocca: ritorna subito
/// e non fa nulla se un backfill è già in corso. Se il vault è chiuso
/// fallisce con un warning e riparte allo sblocco.
pub fn avvia_in_background(app: &tauri::AppHandle) {
    if BACKFILL_IN_CORSO.swap(true, Ordering::SeqCst) {
        log::debug!("embeddings_backfill: già in corso, avvio saltato");
        return;
    }
    let app = app.clone();
    let avviato = std::thread::Builder::new()
        .name("embeddings-backfill".into())
        .spawn(move || {
            let _reset = ResetInCorso;
            let vault = app.state::<VaultState>();
            let rt_state = app.state::<EmbeddingsState>();
            let emetti = |c: ConteggioEmbeddings| {
                let _ = app.emit(EVENTO_BACKFILL_PROGRESSO, c);
            };
            let esito = esegui(vault.inner(), rt_state.inner(), &emetti);
            // Il flag va liberato PRIMA dell'evento finale: chi lo riceve e
            // rilegge il conteggio deve vedere `in_corso: false`.
            drop(_reset);
            match esito {
                Ok(mut esito) => {
                    esito.conteggio.in_corso = false;
                    if let Err(e) = app.emit(EVENTO_BACKFILL_TERMINATO, esito) {
                        log::warn!("embeddings_backfill: evento di fine non inviato: {e}");
                    }
                }
                Err(e) => log::warn!("embeddings_backfill: non riuscito: {e}"),
            }
        });
    if let Err(e) = avviato {
        BACKFILL_IN_CORSO.store(false, Ordering::SeqCst);
        log::warn!("embeddings_backfill: thread non avviato: {e}");
    }
}

/// Conteggio per le Impostazioni: «prompt presenti N, analizzati M».
#[tauri::command]
pub fn embeddings_conteggio(state: tauri::State<'_, VaultState>) -> Result<ConteggioEmbeddings, PapErrore> {
    conteggio(state.inner())
}

/// Pulsante «Calcola embedding»: avvia il backfill in background e ritorna
/// subito il conteggio attuale; l'avanzamento arriva con gli eventi. Se il
/// modello è attivo ma non in memoria (a riposo dopo l'inattività, o ancora
/// in caricamento) lo carica: il backfill parte da solo a fine caricamento.
/// Errore se il modello non è scaricato o il caricamento è fallito.
#[tauri::command]
pub fn embeddings_calcola(
    app: tauri::AppHandle,
    state: tauri::State<'_, VaultState>,
    rt_state: tauri::State<'_, EmbeddingsState>,
) -> Result<ConteggioEmbeddings, PapErrore> {
    match crate::embeddings_stato::assicura_senza_bloccare(rt_state.inner(), state.data_dir()) {
        Ok(_) => avvia_in_background(&app),
        Err(e) if e.to_string() == crate::embeddings_stato::MOTIVO_IN_PREPARAZIONE => {
            log::info!("embeddings_calcola: modello in caricamento, il calcolo parte dopo");
        }
        Err(e) => return Err(e),
    }
    let mut c = conteggio(state.inner())?;
    c.in_corso = true;
    Ok(c)
}

#[cfg(test)]
mod test {
    use super::*;

    fn vault_di_test() -> (tempfile::TempDir, VaultState) {
        crate::embeddings_store::registra_auto_extension();
        let conn = Connection::open_in_memory().unwrap();
        crate::migrazione::esegui_migrazioni(&conn).unwrap();
        crate::libreria::assicura_dati_base(&conn).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let vault = VaultState::aperto_di_test(dir.path().to_path_buf(), conn);
        (dir, vault)
    }

    fn crea_prompt(vault: &VaultState, titolo: &str) -> String {
        let rt = EmbeddingsState::new();
        vault
            .with_conn(|conn| {
                crate::editor::prompt_crea_in_db(
                    conn,
                    &rt,
                    &crate::editor::NuovoPrompt {
                        titolo: titolo.into(),
                        descrizione: String::new(),
                        body: format!("corpo di {titolo}"),
                        visibilita: "private".into(),
                        tag_nomi: vec![],
                        target_model: None,
                        folder_id: None,
                    },
                )
            })
            .unwrap()
    }

    #[test]
    fn conta_esclude_il_cestino_e_conta_gli_embedding() {
        let (_dir, vault) = vault_di_test();
        let a = crea_prompt(&vault, "uno");
        let b = crea_prompt(&vault, "due");
        crea_prompt(&vault, "tre");
        vault
            .with_conn(|conn| {
                embeddings_store::upsert_embedding(conn, &a, &[0.1; 384])?;
                conn.execute("UPDATE Prompts SET DeletedAt = datetime('now') WHERE Id = ?1", [&b])?;
                Ok(())
            })
            .unwrap();

        assert_eq!(vault.with_conn(conta).unwrap(), (2, 1));
    }

    #[test]
    fn senza_modello_il_backfill_si_ferma_e_lo_dice() {
        let (_dir, vault) = vault_di_test();
        crea_prompt(&vault, "uno");
        crea_prompt(&vault, "due");
        let rt = EmbeddingsState::new();

        let esito = esegui(&vault, &rt, &|_| {}).unwrap();

        assert_eq!(esito.prompt_processati, 0);
        assert_eq!(esito.saltati_no_session, 2);
        assert_eq!((esito.conteggio.totale, esito.conteggio.analizzati), (2, 0));
    }

    #[test]
    fn candidati_usa_titolo_descrizione_e_corpo() {
        let (_dir, vault) = vault_di_test();
        crea_prompt(&vault, "Email formale");

        let righe = vault.with_conn(|conn| candidati(conn, Tipo::Prompt, 10)).unwrap();

        assert_eq!(righe.len(), 1);
        assert_eq!(righe[0].1, "Email formale\ncorpo di Email formale");
    }
}
