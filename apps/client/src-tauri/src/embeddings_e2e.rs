//! Prova end-to-end della ricerca semantica con il modello VERO.
//!
//! Scarica (una volta, in una cartella che resta) il modello di embedding e
//! ONNX Runtime, li carica, crea un vault con prompt realistici SENZA
//! modello (come i prompt che esistevano prima di attivare la funzione),
//! esegue il backfill e controlla che le ricerche per significato trovino
//! il prompt giusto anche senza parole in comune.
//!
//! È `#[ignore]`: scarica ~150 MB e la CI non deve farlo. Si lancia a mano:
//!
//! ```text
//! PAP_E2E_DIR=~/.cache/pap-e2e cargo test --lib embeddings_e2e -- --ignored --nocapture
//! ```

use std::path::PathBuf;

use rusqlite::Connection;

use crate::editor::{prompt_crea_in_db, NuovoPrompt};
use crate::embeddings::EmbeddingsState;
use crate::ricerca_ibrida::SOGLIA_DISTANZA_SEMANTICA;
use crate::vault::VaultState;

/// (titolo, descrizione, corpo): argomenti distinti, scritti come prompt veri.
const CORPUS: &[(&str, &str, &str)] = &[
    ("Email formale a un cliente", "Risposta cortese e professionale a un reclamo", "Sei un assistente. Scrivi una risposta a {{cliente}} che ha segnalato {{problema}}. Tono cortese, scuse sincere, proposta di soluzione concreta."),
    ("Riassunto di una riunione", "Verbale sintetico con decisioni e azioni", "Dalla trascrizione seguente estrai le decisioni prese, i responsabili e le scadenze. Elenco puntato."),
    ("Revisione del codice Rust", "Controllo di ownership, errori e idiomi", "Analizza il codice Rust che segue e segnala problemi di borrow checker, gestione degli errori con Result e pattern non idiomatici."),
    ("Traduzione italiano-inglese", "Traduzione fedele per documentazione tecnica", "Traduci in inglese il testo seguente mantenendo i termini tecnici e il formato Markdown."),
    ("Post LinkedIn di lancio prodotto", "Annuncio di una nuova funzionalità", "Scrivi un post per annunciare {{prodotto}}. Massimo 1200 caratteri, tre hashtag, invito all'azione finale."),
    ("Piano di allenamento in palestra", "Scheda settimanale per principianti", "Crea una scheda di tre giorni a settimana con esercizi a corpo libero e pesi, serie e ripetizioni."),
    ("Ricetta vegetariana veloce", "Cena pronta in venti minuti", "Proponi una ricetta senza carne né pesce con gli ingredienti {{ingredienti}}, dosi per due persone e passaggi numerati."),
    ("Domande per un colloquio di lavoro", "Selezione di uno sviluppatore backend", "Prepara dieci domande tecniche e tre comportamentali per valutare un candidato backend con esperienza in database."),
    ("Spiegare un concetto a un bambino", "Divulgazione semplice con esempi", "Spiega {{concetto}} come se parlassi a un bambino di otto anni, con un esempio della vita quotidiana."),
    ("Query SQL per report vendite", "Aggregazioni mensili per regione", "Scrivi una query SQL che calcoli il fatturato mensile per regione dalla tabella ordini, ordinato per mese."),
    ("Correzione di bozze", "Grammatica, punteggiatura e stile", "Correggi gli errori di grammatica e punteggiatura del testo seguente senza cambiarne il significato."),
    ("Descrizione prodotto per e-commerce", "Scheda prodotto persuasiva", "Scrivi una descrizione di {{prodotto}} per un negozio online: vantaggi, materiali, misure, in 150 parole."),
    ("Analisi SWOT di un'azienda", "Punti di forza, debolezze, opportunità, minacce", "Fai un'analisi SWOT di {{azienda}} nel mercato italiano, con due punti per quadrante."),
    ("Messaggio di auguri di compleanno", "Biglietto affettuoso per un'amica", "Scrivi un messaggio di buon compleanno per {{nome}}, tono affettuoso e un ricordo condiviso."),
    ("Debug di un errore JavaScript", "Individuare la causa di un'eccezione", "Ecco lo stack trace e il codice: individua la causa dell'eccezione TypeError e proponi la correzione."),
    ("Itinerario di viaggio a Roma", "Tre giorni tra monumenti e cucina", "Organizza un itinerario di tre giorni a Roma con musei, monumenti e trattorie tipiche, con orari."),
    ("Lettera di dimissioni", "Comunicazione formale al datore di lavoro", "Redigi una lettera di dimissioni volontarie con preavviso di {{giorni}} giorni e ringraziamenti."),
    ("Test unitari in Python", "Copertura dei casi limite con pytest", "Scrivi test pytest per la funzione seguente, coprendo input vuoti, valori negativi ed eccezioni."),
    ("Sintesi di un articolo scientifico", "Abstract divulgativo", "Riassumi l'articolo in cinque frasi comprensibili a un pubblico non specialista, citando il risultato principale."),
    ("Slogan pubblicitario", "Frasi brevi e memorabili per un marchio", "Inventa cinque slogan per {{marchio}}, massimo otto parole ciascuno, tono ironico."),
];

/// (query senza parole del titolo, titolo atteso al primo posto).
const RICERCHE: &[(&str, &str)] = &[
    ("rispondere a un cliente arrabbiato", "Email formale a un cliente"),
    ("verbale dell'incontro di ieri", "Riassunto di una riunione"),
    ("esercizi fisici settimanali", "Piano di allenamento in palestra"),
    ("cosa cucino stasera senza carne", "Ricetta vegetariana veloce"),
    ("selezionare un candidato programmatore", "Domande per un colloquio di lavoro"),
    ("lasciare il mio impiego", "Lettera di dimissioni"),
    ("vacanza nella capitale", "Itinerario di viaggio a Roma"),
    ("trovare il bug nello script del browser", "Debug di un errore JavaScript"),
    ("verificare la grammatica di un testo", "Correzione di bozze"),
    ("render in english", "Traduzione italiano-inglese"),
];

fn cartella_e2e() -> PathBuf {
    std::env::var_os("PAP_E2E_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("pap-e2e"))
}

fn vault_con_corpus(dir: PathBuf) -> (VaultState, Vec<(String, &'static str)>) {
    crate::embeddings_store::registra_auto_extension();
    let conn = Connection::open_in_memory().unwrap();
    crate::migrazione::esegui_migrazioni(&conn).unwrap();
    crate::libreria::assicura_dati_base(&conn).unwrap();
    // Modello NON caricato: i prompt nascono senza embedding.
    let senza_modello = EmbeddingsState::new();
    let ids = CORPUS
        .iter()
        .map(|(titolo, descrizione, corpo)| {
            let id = prompt_crea_in_db(
                &conn,
                &senza_modello,
                &NuovoPrompt {
                    titolo: (*titolo).into(),
                    descrizione: (*descrizione).into(),
                    body: (*corpo).into(),
                    visibilita: "private".into(),
                    tag_nomi: vec![],
                    target_model: None,
                    folder_id: None,
                },
            )
            .unwrap();
            (id, *titolo)
        })
        .collect();
    (VaultState::aperto_di_test(dir, conn), ids)
}

#[test]
#[ignore = "scarica il modello vero (~150 MB): lanciare a mano con --ignored"]
fn ricerca_semantica_con_il_modello_vero() {
    let dir = cartella_e2e();
    std::fs::create_dir_all(&dir).unwrap();

    // 1. Download (salta i file già presenti e integri).
    let sorgenti = crate::embeddings_download::sorgenti_reali(&dir).unwrap();
    let nessun_progresso = |_| {};
    crate::embeddings_download::scarica_o_ripara(
        &sorgenti,
        &crate::embeddings_download::Opzioni::reali(&nessun_progresso),
    )
    .unwrap();

    // 2. Vault con prompt «vecchi», senza embedding.
    let (vault, ids) = vault_con_corpus(dir.clone());
    let titolo_di = |id: &str| ids.iter().find(|(i, _)| i == id).map(|(_, t)| *t).unwrap_or("?");

    // 3. Caricamento in-process (la sonda in un processo figlio non gira
    //    nei test: rilancerebbe il binario dei test).
    let rt = EmbeddingsState::new();
    let modello = crate::embeddings::carica_modello_da_disco(&dir).unwrap();
    crate::embeddings::installa_modello(&rt, modello);
    assert!(crate::embeddings::session_caricata(&rt));

    // 4. Backfill: tutti i prompt devono avere l'embedding.
    let esito = crate::embeddings_backfill::esegui(&vault, &rt, &|c| {
        eprintln!("  backfill: {}/{}", c.analizzati, c.totale);
    })
    .unwrap();
    assert_eq!(esito.errori, 0);
    assert_eq!(esito.conteggio.analizzati, CORPUS.len());
    assert_eq!(esito.conteggio.totale, CORPUS.len());

    // 5. Ricerche per significato.
    let mut mancati = Vec::new();
    for (query, atteso) in RICERCHE {
        let risultati = vault
            .with_conn(|conn| crate::ricerca_ibrida::cerca_semantica_con_distanze(conn, &rt, query, 5))
            .unwrap();
        eprintln!("\n«{query}» → atteso «{atteso}»");
        for (id, dist) in &risultati {
            eprintln!("  {dist:.3}  {}", titolo_di(id));
        }
        // Il prompt atteso deve essere il primo e passare la soglia.
        let primo = risultati.first().map(|(id, d)| (titolo_di(id), *d));
        if !matches!(primo, Some((t, d)) if t == *atteso && d <= SOGLIA_DISTANZA_SEMANTICA) {
            mancati.push(*query);
        }
    }
    // Una query senza nulla in comune con il corpus: la distanza del primo
    // risultato dice dove mettere la soglia di pertinenza.
    for query in ["previsioni del tempo per domani", "come si ripara una bicicletta"] {
        let risultati = vault
            .with_conn(|conn| crate::ricerca_ibrida::cerca_semantica_con_distanze(conn, &rt, query, 3))
            .unwrap();
        eprintln!("\n«{query}» (fuori tema)");
        for (id, dist) in &risultati {
            eprintln!("  {dist:.3}  {}", titolo_di(id));
        }
        assert!(
            risultati.iter().all(|(_, d)| *d > SOGLIA_DISTANZA_SEMANTICA),
            "«{query}» non c'entra con nessun prompt ma passa la soglia: {risultati:?}"
        );
    }
    assert!(mancati.is_empty(), "ricerche senza il prompt atteso al primo posto sotto soglia: {mancati:?}");

    // 6. Lista principale, cioè il campo «Cerca prompt...»: stesso percorso
    //    del comando `libreria_lista` con la ricerca semantica attiva.
    let filtro_per = |q: &str| crate::libreria::FiltroLista {
        vista: "tutti".into(),
        tag_id: None,
        cerca: Some(q.into()),
        ordine: "recente".into(),
        target_model: None,
        folder_id: None,
    };
    let lista = |q: &str| {
        vault
            .with_conn(|conn| {
                let r = crate::ricerca_ibrida::ricerca_per_lista(conn, &vault, &rt, q, 0.5)?;
                crate::libreria::lista_con_ricerca(conn, &filtro_per(q), Some(&r))
            })
            .unwrap()
    };
    for (query, atteso) in RICERCHE {
        let cards = lista(query);
        let titoli: Vec<&str> = cards.iter().map(|c| c.titolo.as_str()).collect();
        eprintln!("\nlista «{query}» → {titoli:?}");
        assert_eq!(titoli.first(), Some(atteso), "lista per «{query}»");
        assert!(cards[0].match_semantico, "«{atteso}» va segnato «sem»");
        assert!(cards.len() <= 3, "lista per «{query}» troppo larga: {titoli:?}");
    }
    let fuori_tema = lista("previsioni del tempo per domani");
    assert!(fuori_tema.is_empty(), "query fuori tema: {:?}", fuori_tema.iter().map(|c| &c.titolo).collect::<Vec<_>>());

    // 6. Ricarica nello stesso processo, come dopo lo scarico per
    //    inattività o «Ripara» (#704): con `ort` ≥ rc.14 un secondo ambiente
    //    ONNX Runtime nello stesso processo è vietato, quindi il secondo
    //    caricamento deve riusare il primo invece di fallire.
    drop(rt);
    let rt = EmbeddingsState::new();
    let ricaricato = crate::embeddings::carica_modello_da_disco(&dir).expect("secondo caricamento nello stesso processo");
    crate::embeddings::installa_modello(&rt, ricaricato);
    let (query, atteso) = RICERCHE[0];
    let r = vault
        .with_conn(|conn| crate::ricerca_ibrida::ricerca_per_lista(conn, &vault, &rt, query, 0.5))
        .unwrap();
    let primo = r.ordine.first().map(|id| titolo_di(id));
    eprintln!("\ndopo la ricarica «{query}» → {primo:?}");
    assert_eq!(primo, Some(atteso), "ricerca dopo la ricarica");
}
