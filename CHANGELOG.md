# Changelog — Prompt a Porter

## v0.8.65 — Fodera di sicurezza (2026-12-13)

> Release di sicurezza: chiude cinque vulnerabilità nelle librerie usate dall'app e dal server di sincronizzazione, e aggiorna il motore della ricerca semantica alla versione che corregge diversi difetti di memoria. Nessun cambiamento visibile.

### Sicurezza

- **Lettura dei dati JSON più robusta** (#783): la libreria che legge i dati JSON nell'app aveva due vulnerabilità: un JSON costruito apposta poteva saltare un controllo di validità o esaurire la memoria dello stack e far chiudere l'app. Aggiornata alla versione corretta.
- **Server di sincronizzazione protetto da richieste costruite apposta** (#785): il server `papsync` usava una versione di Go con due vulnerabilità nella gestione delle richieste HTTP, che permettevano a un client di fargli consumare troppa memoria o CPU. Passa a Go 1.26.12, e la libreria di rete aggiuntiva alla versione che chiude una terza vulnerabilità.
- **Motore della ricerca semantica aggiornato** (#786): la libreria che esegue il modello di ricerca semantica passa alla versione che corregge oltre 30 difetti di memoria, tra cui perdite di memoria. Il runtime scaricato resta lo stesso, quindi non devi riscaricare nulla, e la ricerca continua a funzionare anche quando il modello viene scaricato dalla memoria e ricaricato.

## v0.8.64 — La prova sul manichino (2026-12-08)

> La ricerca semantica funziona anche nella lista principale, trova solo i prompt pertinenti e resta attiva fra un avvio e l'altro. La configurazione nelle Impostazioni è divisa in tre passi chiari. Questa volta è stata provata con il modello vero prima del rilascio.

### Novità

- **Impostazioni della ricerca semantica in tre passi** (#782): in **Impostazioni → Ricerca & Embeddings** ci sono tre passi numerati, ognuno con il suo pulsante: **Scarica il modello**, **Inizializza**, **Calcola gli embedding dei prompt**. Ogni passo si sblocca solo quando il precedente è riuscito. Il terzo mostra un contatore («Prompt presenti: 40 · analizzati: 32») con una barra di avanzamento. Puoi anche scegliere dopo quanto tempo di inattività il modello esce dalla memoria, o se deve restarci sempre.

### Fix

- **La ricerca per significato funziona nella lista principale** (#782): il campo **Cerca prompt...** cercava solo le parole esatte di titolo e descrizione. Ora, con la ricerca semantica attiva, cerca anche nel corpo, nei tag e per significato. I risultati sono ordinati per pertinenza e quelli trovati per significato hanno il badge **sem**. La lista si aggiorna da sola quando il modello è pronto.
- **Solo risultati pertinenti** (#782): la ricerca per significato restituiva sempre tutti i prompt, anche quando non c'entravano nulla, quindi con pochi prompt sembrava casuale. Ora mostra solo quelli abbastanza vicini per significato: se cerchi qualcosa che non c'entra con nessun prompt, la lista resta vuota.
- **Il modello resta inizializzato** (#782): dopo **Inizializza** la ricerca semantica resta attiva anche dopo aver chiuso l'app, e a ogni avvio il modello si ricarica da solo in background. **Disattiva** la spegne. Salvare altre impostazioni non la spegne più per sbaglio.

## v0.8.63 — Ogni capo ha il cartellino (2026-12-08)

> La ricerca semantica ora conosce davvero tutti i tuoi prompt. Prima indicizzava solo quelli salvati con il modello già caricato, e per questo trovava pochissimo.

### Fix

- **La ricerca semantica indicizza tutti i prompt** (#780): l'app non calcolava mai l'«impronta di significato» (embedding) dei prompt già esistenti, quindi la ricerca per significato ne trovava pochissimi. Ora il calcolo parte da solo in background appena il modello è caricato: alla prima ricerca, con **Inizializza**, **Riprova** o **Ripara**, e quando sblocchi il vault. Su qualche centinaio di prompt bastano pochi secondi.
- **Conta anche il titolo** (#780): il modello legge titolo, descrizione e corpo del prompt; prima leggeva solo l'inizio del corpo. Dopo l'aggiornamento gli embedding vecchi vengono ricalcolati in automatico.

## v0.8.62 — Il corredo in valigia (2026-12-08)

> Su Windows la ricerca semantica non richiede più di installare nulla a parte: l'app porta con sé il runtime Visual C++ che serve al modello.

### Fix

- **Ricerca semantica su Windows senza runtime Visual C++** (#767, #779): su un Windows senza il *Microsoft Visual C++ Redistributable* l'app partiva, ma **Inizializza** falliva con «Impossibile caricare la libreria nativa onnxruntime» (errore 126). Il motore del modello ha bisogno di quel runtime, l'app no. Ora l'installer e la versione portable mettono le 4 librerie del runtime (firmate Microsoft) accanto all'eseguibile, e il modello si carica senza installare altro. Se l'errore compare lo stesso, per esempio perché un antivirus ha rimosso quei file, in **Dettagli** la riga «runtime Visual C++» indica quale libreria manca.

### Manutenzione

- Aggiornate le action della pipeline di build (setup-node 7.2, install-action 2.90.12; #774).

## v0.8.61 — Il telaio nuovo (2026-12-08)

> Release di manutenzione senza novità visibili. L'app passa a Tauri 2.13, che chiude l'ultimo avviso di sicurezza aperto sulle sue dipendenze, e le dipendenze di app, server di sync e CLI vengono aggiornate.

### Sicurezza

- **App su Tauri 2.13** (#627, #771): il framework dell'app passa a Tauri 2.13 e porta la libreria di sistema glib alla 0.22.11, che chiude RUSTSEC-2024-0429 (un difetto di sicurezza della memoria nell'iterazione delle stringhe di glib). Con questo aggiornamento gli avvisi di sicurezza aperti sul repository scendono a zero.

### Manutenzione

- **Pacchetto .deb per Linux** (#771): il pacchetto contiene un piccolo plugin GStreamer che il nuovo bundler di Tauri aggiunge sempre e che l'app non usa. Tra le dipendenze del pacchetto resta solo `libayatana-appindicator3-1` per l'icona nella barra di sistema.
- Aggiornamenti di routine delle dipendenze (Dependabot, #772, #773, #775–#777): svelte 5.60, vite 8.4.1, marked 18.4, dompurify 3.5.1, diff2html 3.5 per il confronto delle versioni, CodeMirror markdown 6.5.3; zip 9.9, sha2 0.11.3 e windows-sys 0.101 (usato su Windows per controllare lo spazio su disco prima del download del modello); golang-jwt 5.4 per il server di sync e modernc.org/sqlite 1.64 per la CLI.

## v0.8.60 — Il manichino resta in piedi (2026-12-06)

> Release dedicata all'affidabilità della ricerca semantica (#767). Se il modello non si carica, l'app resta aperta, la ricerca passa al testo e ti dice perché. I file del modello danneggiati si riparano dalle Impostazioni.

### Novità

- **Stato del modello con Riprova e Ripara** (#768, #769): in **Impostazioni** lo stato del modello può essere «Fallito», con il motivo e i dettagli tecnici. **Riprova** ritenta il caricamento. **Ripara** compare quando un file del modello è danneggiato e riscarica solo quello.
- **La palette si aggiorna da sola** (#770): il modello si prepara in background e nel frattempo la palette cerca solo nel testo e dice «si sta preparando». Appena il modello è pronto rifà da sola la ricerca, senza che tu debba digitare altro. Le Impostazioni si aggiornano anche se la finestra è già aperta.

### Fix

- **Il crash del modello non chiude più l'app** (#768): prima di caricare il modello di ricerca semantica, l'app lo prova in un processo separato. Se la prova va in crash (per esempio su una CPU non compatibile) l'app resta in piedi, la palette cerca solo nel testo e mostra il motivo. L'esito resta ricordato, così la ricerca non riprova a ogni parola e non rallenta. Riprende i casi di #582 e #586.
- **Cache del modello che si ripara e download più robusto** (#769):
  - i file del modello già presenti vengono controllati, e uno danneggiato non blocca più la ricerca semantica per sempre;
  - il download riprova una volta se fallisce e controlla prima che ci sia spazio su disco;
  - accetta solo redirect verso indirizzi https;
  - i messaggi del motore ONNX Runtime finiscono in `pap.log` per la diagnosi.

## v0.8.59 — Punti di rinforzo (2026-12-05)

> Release di manutenzione senza novità visibili. Chiude un advisory critico nel server MCP, 9 advisory negli strumenti che costruiscono il sito e 3 tra app e server di sync. Il registro dei modelli sale a 63 voci e le dipendenze vengono aggiornate.

### Sicurezza

- **Server MCP** (#765): cross-spawn 7.1.2 chiude GHSA-ghv9-86vm-4v8m, un advisory critico di command injection su Windows quando si lanciano file batch. Il pacchetto arriva dall'SDK MCP; aggiornarlo non ha richiesto override né cambi alle dipendenze dichiarate.
- **Sito** (#766): il sito di documentazione passa a vite 6.4.6 ed esbuild 0.25.12 e chiude 9 advisory del server di sviluppo, tra cui uno «high» su launch-editor. Per chi legge il sito non cambia nulla: è statico e le pagine pubblicate sono identiche.
- **Server di sync** (#756): gorilla/websocket torna a generare la maschera dei frame WebSocket con un generatore crittografico (`crypto/rand`) invece di `math/rand` (GO-2026-6278).
- **App** (#758): url 2.5.9 e cookie 0.18.3 chiudono RUSTSEC-2026-0592 e RUSTSEC-2026-0594.

### Manutenzione

- **Nuovi modelli AI selezionabili** (#755, #764): il registro sale a 63 modelli, tra cui Gemini 4 Neon, GPT-6.2 Astra e Sol e le varianti «healthcare» di GPT-6, 6.1 e 6.2. GPT-4.1 nano è uscito dal listino: resta disponibile, marcato come obsoleto.
- Aggiornamenti di routine delle dipendenze (Dependabot, #750–#753, #759–#763): Tauri 2.12.7, svelte 5.59, vite 8.4, editor CodeMirror (view 6.44), dompurify 3.5, marked 18.3, driver.js 1.14 per la guida interattiva, rusqlite 0.43 (SQLCipher invariato), zip 9.8.2; per la CLI modernc.org/sqlite 1.63.

## v0.8.58 — Il colletto si ripiega (2026-11-22)

> L'intestazione sopra l'editor si può comprimere, così chi scrive prompt lunghi ha più spazio. Il server MCP chiude 7 advisory sulle sue dipendenze HTTP, il registro dei modelli sale a 56 voci e le dipendenze dell'app, del server di sync e della CLI vengono aggiornate.

### Novità

- **Più spazio per scrivere** (#747): una freccia accanto al titolo comprime la descrizione e la riga dei metadati sopra l'editor. La scelta resta valida per tutti i prompt, anche dopo il riavvio.

### Sicurezza

- **Server MCP** (#740): hono 4.13.18 e @hono/node-server 2.1.8 chiudono 7 advisory sulle dipendenze indirette. L'esposizione era bassa, perché il server comunica con il client AI via stdio e non apre porte HTTP.

### Manutenzione

- **Nuovi modelli AI selezionabili** (#746): il registro sale a 56 modelli, con Claude Fable 5.2, Gemini 4 Carbon e Gemini 4 Hydrogen. I modelli usciti dal listino restano disponibili, marcati come obsoleti.
- Aggiornamenti di routine delle dipendenze (Dependabot, #741–#745): plugin Tauri log (2.10.2) e opener (2.7.3), zip 9.5.1, marked 18.2, driver.js 1.12 per la guida interattiva, vite 8.3.8; per il server di sync golang.org/x/crypto 0.59, per la CLI modernc.org/sqlite 1.62.

## v0.8.57 — Il vault cambia fodera (2026-11-15)

> Sostituisce la v0.8.56, taggata ma mai pubblicata: la sua build di release non ha prodotto la versione macOS perché GitHub ha ritirato il runner macos-14, e i tag di release sono immutabili per regola del repository. Release di manutenzione e sicurezza: il motore di cifratura del vault passa a SQLCipher 4.20 e i vault creati con le versioni precedenti si aprono senza migrazione. L'import delle cartelle diventa più rigoroso e si chiudono gli advisory di sicurezza aperti da metà ottobre su TLS, archivi zip, crittografia e server MCP.

### Sicurezza

- **Motore del vault aggiornato** (#735, #736): SQLCipher passa da 4.14 a 4.20 (SQLite 3.54.1) e chiude una vulnerabilità del database (CVE-2026-119375, RUSTSEC-2026-0459 e RUSTSEC-2026-0502). I vault cifrati esistenti si aprono senza alcuna migrazione.
- **Connessioni TLS più sicure** (#698, #703): rustls 0.23.46 chiude 4 advisory, tra cui segreti TLS esposti nei log di debug e un possibile declassamento dello scambio di chiavi. Aggiornati anche i certificati radice e la loro verifica (rustls-webpki, webpki-roots).
- **Aggiornamento automatico senza la libreria zip vulnerabile** (#703): l'updater ora usa zip 9 e scompare l'ultima copia di zip 4.6.1, segnalata come critica.
- **Confronti crittografici a tempo costante** (#716): ctutils 0.4.5 nella catena argon2/sha2 che protegge la password del vault (RUSTSEC-2026-0385).
- **Server di sync e CLI su Go 1.26.11** (#703, #736): corretti un difetto nella verifica dei certificati (`crypto/x509`) e un possibile crash del server HTTP (GO-2026-6859).
- **Server MCP** (#722): aggiornate 4 dipendenze indirette con alert noti (body-parser, qs, ip-address, fast-uri).

### Fix

- **Cartelle più robuste all'import** (#691): i nomi di cartella importati seguono le stesse regole dell'app; un nome non valido annulla l'import invece di entrare nel vault. Rinominare, spostare o eliminare una cartella non tocca più per errore cartelle dal nome simile (ad esempio con `_` o `%`). Sono introdotti limiti a profondità (32 livelli) e lunghezza del percorso, applicati anche quando si sposta o rinomina un intero ramo.

### Manutenzione

- **Nuovi modelli AI selezionabili** (#696, #712, #721, #727): il registro sale a 53 modelli, con Claude Haiku 5.5, Gemini 4 Argon, Gemini Pro latest e GPT-6.1 Terra. I modelli usciti dal listino restano disponibili, marcati come obsoleti.
- **zip 9.0.4** (#697): tutta la linea 8.x è stata ritirata da crates.io.
- **Build macOS su macos-15** (#739): la versione per Mac, universale per Apple Silicon e Intel, si compila sul nuovo runner di GitHub.
- Aggiornati i plugin Tauri dialog (2.8.4, finestra di dialogo nativa rfd 0.17) e updater (2.14.1), più gli aggiornamenti di routine delle dipendenze (Dependabot).

## v0.8.55 — Il cartamodello torna in squadra (2026-10-10)

> Rifinisce l'import in modalità «sovrascrivi»: l'albero delle cartelle resta in squadra anche quando il file da importare dice cose che non tornano. Intorno, Go 1.26.9 per un advisory di sicurezza della libreria HTTP.

### Sicurezza

- **Go 1.26.9** (#688): il server di sync e la CLI sono compilati con Go 1.26.9, che corregge l'advisory GO-2026-6617 nella libreria `net/http`.

### Fix

- **Import senza cartelle in loop** (#687): importando in modalità «sovrascrivi», un file non può più rendere una cartella figlia di sé stessa o di una sua sottocartella. In quel caso la cartella resta dov'è e l'import lo conta tra i conflitti.
- **Percorsi delle cartelle coerenti dopo l'import** (#687): il percorso di una cartella importata segue la cartella in cui finisce davvero, anche per le sue sottocartelle, e non viene più preso dal file. Una cartella il cui genitore è nel cestino finisce nella radice invece di sparire.
- **Tag nel cestino ripristinati dall'import** (#687): importando un backup che usa un tag che avevi cestinato, il tag torna visibile invece di restare collegato ai prompt ma nascosto.
- **Cartelle e tag con lo stesso nome** (#687): quando ce ne sono più di uno, l'import aggancia davvero il più vecchio, anche se le date sono scritte in formati diversi.

## v0.8.54 — L'imbastitura si scuce tutta (2026-10-09)

> Una release di sostanza su un punto solo: **l'import non lascia più lavori a metà**. Se una scrittura non va a buon fine, l'imbastitura si scuce tutta e il vault resta com'era prima. Intorno, Tauri 2.12, i modelli AI di ottobre e una dipendenza di build sistemata.

### Sicurezza

- **`source-map-js` 1.2.2** (#685): l'advisory GHSA-68fv-2mgg-jv7q (severità alta, blocco del processo tramite una source map costruita ad arte) riguardava una libreria usata solo dagli strumenti di build e di test, non dall'app installata, e che legge solo source map prodotte dal progetto. Cambia solo il lockfile.

### Fix

- **L'import è tutto o niente** (#670): importando un backup del vault o una collezione, se anche una sola scrittura fallisce l'app annulla l'intera operazione; da Impostazioni → Dati e dalle Collezioni lo dice chiaramente: «Importazione annullata: nessuna modifica è stata salvata.» Prima l'import si fermava a metà — una parte dei prompt salvata, il resto no — e diceva comunque «Import completato». Puoi correggere il file e riprovare senza dover ripulire nulla.
- **Un tag nel Cestino non blocca più l'import** (#670): se il file da importare contiene un tag con lo stesso nome di uno che hai cestinato, quel tag viene ripristinato dal Cestino e riusato, e lo ritrovi nell'elenco dei tag. Prima l'import falliva su quel tag ogni volta, e con la regola del tutto-o-niente avrebbe annullato l'operazione intera.
- **Tag e cartelle omonimi si agganciano in modo prevedibile** (#670): se nel vault ci sono due tag o due cartelle con lo stesso nome a parte le maiuscole («Ruoli» e «ruoli»), l'import sceglie prima quello scritto esattamente come nel file, poi il più vecchio. Prima la scelta poteva cambiare da un import all'altro.
- **Le sottocartelle restano al loro posto anche in un export ritoccato a mano** (#670): se in un file JSON una sottocartella compare prima della cartella che la contiene, l'import la mette comunque dentro la cartella giusta invece di lasciarla nella radice.

### Manutenzione

- **Tauri 2.12** (#676, #677, #682, #683): framework e plugin aggiornati insieme, lato Rust e lato interfaccia, alle stesse versioni. L'avvio automatico usa una libreria nuova che scrive nelle stesse posizioni di prima, quindi l'impostazione già attiva resta valida; su Linux l'aggiornamento automatico non impone più i percorsi dei certificati di Debian e usa quelli del sistema.
- **Registro dei modelli AI aggiornato** (#678, #684): sette modelli nuovi — Claude Opus 5.5, Claude Sonnet 5.5, GPT-6 Sol, GPT-6.1 Sol, GPT-6 Luna, Daybreak Blue e Daybreak Red.
- **Rotta della landing** (#665): in `docs/roadmap/` il contratto dell'endpoint del sito e lo stato dei lavori.
- **Aggiornamento dipendenze** (#672, #673, #674, #679, #680, #681): lato Go `modernc.org/sqlite` 1.60.1 per la CLI; lato npm `vitest` 5.0.3 e le patch di CodeMirror, Svelte, `dompurify`, `marked`, `zod` e dell'SDK MCP; action pinnata `taiki-e/install-action` 2.87.22.

## v0.8.53 — Un ago in più nel cestino da cucito (2026-09-20)

> Una novità e un fix nati dal collaudo delle collezioni: si può cucire con i modelli di **OpenRouter** e importare una collezione non lascia più cartelle doppie nell'albero.

### Novità

- **OpenRouter tra i provider AI** (#668): in Impostazioni → Provider AI c'è la voce **OpenRouter** accanto a Ollama, Anthropic, OpenAI, Gemini e OpenAI-compatibile. Serve una chiave da openrouter.ai/keys e l'id del modello nel formato `vendor/modello` (es. `openai/gpt-4o`, `anthropic/claude-sonnet-4`): da lì Ritocco, Cartamodello e i test Golden lo usano come qualsiasi altro provider. La chiave resta nel vault cifrato e non finisce mai nei log; il vault viene aggiornato da solo alla prima apertura (migrazione V018).

### Fix

- **Importare una collezione non duplica più le cartelle** (#666): se nel vault esiste già una cartella con lo stesso nome nello stesso punto dell'albero (ad esempio «ruoli»), l'import la riconosce e ci mette dentro i prompt invece di crearne una seconda. Vale per le collezioni e per l'import di un vault, anche con cartelle annidate e senza distinguere maiuscole; una cartella nel Cestino non viene mai riesumata.

## v0.8.52 — Il sarto taglia i moduli (2026-09-20)

> Due novità che rispondono alla stessa domanda — «e adesso cosa ci faccio?» — da due lati. Le **collezioni** portano nel vault prompt pronti, curati dal progetto e scritti per mostrare segnaposti, import e varianti; il **Cartamodello** prende i prompt che hai già, scritti in un blocco unico, e li taglia nei loro pezzi riusabili. In mezzo, un import più robusto e una cartella `Moduli` che nasce da sola.

### Novità

- **Collezioni di prompt** (#660, #661): pulsante **Collezioni** in fondo alla sidebar (o Impostazioni → Dati). L'elenco arriva da GitHub solo quando lo chiedi tu; ogni collezione è una raccolta per tipo di lavoro — per ora **Sviluppatore** (13 prompt) e **Scrittura** (12) — importata nella cartella `Collezioni` senza mai toccare i prompt che hai già. L'app ricorda cosa hai importato: quando una collezione cambia nel repository compare **aggiornamento disponibile** e **Aggiorna** riallinea solo i prompt che non hai mai modificato; quelli che hai salvato restano tuoi e vengono contati come *conservati*. Guida in `collezioni.md`; per proporne una nuova basta una PR (`docs/collezioni/README.md`).
- **Cartamodello: scomporre un prompt in moduli** (#663, #664): dal dettaglio (icona forbici) o selezionando fino a dieci prompt insieme, un modello AI che conosce la sintassi di Prompt à Porter propone i pezzi riusabili — ruolo, vincoli, formato, contesto, esempi — come moduli separati e riscrive ogni prompt come composizione di `{{import}}` più la sua parte specifica, con i valori variabili trasformati in segnaposti. Prima di mostrarti la proposta l'app la verifica: sintassi, import che risolvono, moduli doppi fusi, e per ogni modulo cerca nel vault un prompt equivalente da **riusare** invece di crearne un doppione. In revisione decidi modulo per modulo (crea, usa esistente, scarta), rinomini, e il **Diff con l'originale** ti dice se la scomposizione è fedele. **Applica** crea i moduli nella sottocartella `Moduli` accanto agli originali e salva ogni prompt come **nuova versione**: l'originale resta in Cronologia. Non riscrive e non migliora — per quello c'è Ritocco. Guida in `cartamodello.md`.

### Fix

- **L'import non perde più i tag omonimi** (#660): importando un JSON o una collezione con un tag dello stesso nome di uno tuo ma con un identificativo diverso, l'import falliva su quel tag e i prompt restavano senza. Ora il tag esistente viene riusato.

### Manutenzione

- **Documento di rotta sulle collezioni** (#659) e **blueprint del Cartamodello** (#662) in `docs/roadmap/`: le alternative valutate (collezioni curate contro import da siti di condivisione), le decisioni chiuse e ciò che resta da fare.
- **Ritocco e Cartamodello condividono la risoluzione del provider AI** (#663): stessa logica, stessa validazione dell'indirizzo di Ollama.
- **Schema del vault alla migrazione 17** (#661): tabella che traccia le collezioni importate.

## v0.8.51 — L'export scrive davvero (2026-09-18)

> Release di correzioni, nessuna novità di prodotto. Quattro percorsi di esportazione che non scrivevano mai un file, una guardia di salvataggio troppo severa, una vulnerabilità TLS chiusa in una libreria indiretta, e la ricerca semantica che quando non parte finalmente dice perché.

### Sicurezza

- **rustls 0.23.45** (#655): il controllo giornaliero delle vulnerabilità segnalava RUSTSEC-2026-0285 — messaggi di handshake TLS 1.3 accettati oltre il confine del livello di cifratura (severità media). La libreria è usata in modo indiretto dall'aggiornamento automatico e dalle chiamate ai provider AI; cambia solo il lockfile, nessun effetto sull'uso quotidiano.

### Fix

- **L'export scrive davvero un file** (#644, #649): l'export Markdown del singolo prompt, l'export di più prompt dalla selezione e l'export dell'intero vault in JSON o in ZIP passavano per un «download» dal browser che la finestra di Tauri scarta in silenzio: l'app rispondeva, il file non compariva mai e nessun errore lo diceva. Ora si apre la finestra «Salva con nome» del sistema, l'app scrive il file dove indichi e ti mostra il percorso; annullare non è un errore.
- **Un prompt nuovo si salva anche con il solo titolo** (#642): la guardia del salvataggio pretendeva anche il corpo, così un prompt appena creato per fissare un'idea non si poteva salvare. Basta il titolo.
- **La ricerca semantica dice perché non parte** (#582, #586): quando il caricamento della libreria nativa ONNX Runtime fallisce, il log di debug riporta ora il codice di errore del sistema operativo, finora perso — è l'informazione che distingue una libreria di sistema mancante da un file danneggiato o da un blocco dell'antivirus. Su Windows, se manca il **Microsoft Visual C++ Redistributable** (richiesto dai binari ufficiali di ONNX Runtime, assente per esempio in Windows Sandbox), il messaggio lo dice e la guida spiega cosa installare. Le due segnalazioni restano aperte in attesa di un nuovo log da un dispositivo reale.
- **Nessun fallback `favicon.ico` nel log di debug** (#641): l'icona ora c'è anche per la webview, spariscono le tre righe di rumore all'avvio.

### Manutenzione

- **Installazione della CLI dai binari allegati alla release** (#648): la guida spiega come scaricare `pap` per la propria piattaforma e come aggiornarla (i binari non sono firmati, l'aggiornamento è manuale).
- **Aggiornamento dipendenze** (#652, #653, #654): lato Go `x/crypto` 0.57; lato npm `vite` 8.3, `zod` 4.6.1, `dompurify`, `marked`, `@codemirror/state`, `@types/node`; action pinnate `pnpm/action-setup` 6.1.0 e `taiki-e/install-action` 2.87.10.

## v0.8.50 — Commenti nel prompt (2026-09-12)

> Una sola novità, chiesta nella #643: annotare un prompt senza che l'annotazione parta col prompt. Utile per ricordarsi perché una frase c'è, cosa provare, cosa non ha funzionato — e per «spegnere» un pezzo di testo o un import senza cancellarlo.

### Novità

- **Commenti nel prompt** (#643): il testo racchiuso fra `{{!--` e `--}}` è una nota per te. Resta nell'editor, nelle versioni, nell'export e nella ricerca, ma **non viene mai copiato**: né negli appunti alla compilazione, né nell'Anteprima, né nei golden, né da `pap render` o dal server MCP. Un commento che occupa una riga intera sparisce con la riga (niente righe vuote nel testo copiato); può andare a capo e contenere `}}`, un segnaposto d'esempio o un `{{import}}` — dentro un commento nulla viene interpretato, quindi commentare un import è il modo per disattivarlo temporaneamente. Nell'editor i commenti sono resi in grigio corsivo; il nuovo pulsante **Commenta / scommenta** della barra di formattazione, la scorciatoia `Ctrl+/` (`⌘/` su Mac) e il menu contestuale avvolgono la selezione in un commento o lo tolgono. Il linter segnala con `CMT001` un commento lasciato aperto e indirizza chi scrive `{{! nota }}` (che non è un commento) alla forma giusta. Il Ritocco invece i commenti li vede: puoi usarli per dare indicazioni al revisore. Sintassi e regole in `glossario-sintassi.md`, sezione «Commenti».

### Fix

- **`Ctrl+/` non produce più un commento HTML** (#643): la scorciatoia era legata al commento Markdown `<!-- -->`, che arrivava tale e quale al modello. Ora produce il commento `{{!-- --}}`, che viene tolto.

### Manutenzione

- **Tabella di conformità per la sintassi del body** (#645): la grammatica `{{ }}` è interpretata da cinque componenti in tre linguaggi (app, server MCP, CLI, golden, risoluzione degli import); i loro test leggono ora una stessa tabella di casi condivisa, così una modifica alla sintassi non può più divergere in silenzio fra app e CLI.

## v0.8.49 — Cuciture di sicurezza (2026-09-11)

> Sostituisce la v0.8.48, taggata ma mai pubblicata: la sua build di release falliva su Windows (#640) e i tag di release sono immutabili per regola del repository. Release di sola sicurezza e manutenzione: chiude i due punti rimasti aperti dall'audit (la redazione del file di crash e il controllo giornaliero delle vulnerabilità, che si era fermato), porta la toolchain Go a una versione ancora supportata e assorbe la coda di aggiornamenti delle dipendenze di agosto e settembre. Nessuna novità visibile nell'uso quotidiano.

### Sicurezza

- **Il file di crash maschera le chiavi API anche quando non stanno in un header a inizio riga** (#591): `pap-crash.log` — il file che l'app invita ad allegare a una segnalazione — finora mascherava una chiave solo se compariva come header riconosciuto all'inizio di una riga. Ora una seconda linea di difesa la riconosce dalla sua forma (`sk-…`, `AIza…`, `Bearer …`, anche in minuscolo) ovunque compaia: a metà riga, dentro una mappa di header stampata da una libreria, in un indirizzo web. Il file inoltre non cresce più all'infinito: superati 5 MB viene azzerato, come già `pap.log`, e lo fa sull'handle già aperto in sicurezza — un collegamento simbolico piazzato al suo posto non viene mai seguito. I limiti che restano sono documentati nel codice: nessuna regola generica su stringhe «casuali», perché un falso positivo che cancella un percorso o un hash renderebbe inutile proprio il file che serve a diagnosticare.
- **Toolchain Go 1.26.8** (#638): Go 1.25 è uscito dal periodo di supporto con l'arrivo di Go 1.27 e non riceve più correzioni di sicurezza; le librerie usate dal server sync (`x/crypto`) e dallo strumento di audit (`govulncheck`) avevano già alzato il minimo richiesto. Server e CLI compilano ora con Go 1.26.8, verificati sui sei target di cross-compilazione.
- **Il controllo giornaliero delle vulnerabilità torna a girare** (#635): il job si fermava da giorni non per una vulnerabilità ma perché `govulncheck@latest` aveva iniziato a richiedere Go 1.26; ora è pinnato a una versione esatta, da aggiornare insieme al pin di Go. Il database delle advisory è comunque scaricato a ogni esecuzione: la copertura non cambia.
- **Tre advisory della libreria standard Go chiuse** (#607): pin di Go portato alla 1.25.14 (poi superato dalla 1.26.8 qui sopra).
- **Cinque segnalazioni Dependabot su dipendenze indirette chiuse** (#624, #625): rinfresco del lockfile npm e rimozione dell'override `fast-uri`, che era lui stesso a creare l'esposizione. Restano due segnalazioni bloccate a monte, entrambe senza effetto sull'app distribuita (#626, #627).

### Manutenzione

- **Registro dei modelli AI aggiornato** (#615, #616, #634): tre modelli nuovi (Claude Fable 5.1, Gemini 3.8 Flash, GPT-6 Astra); il job settimanale di refresh riesce di nuovo ad aprire la propria PR.
- **Build di release Windows sbloccata** (#640): `better-sqlite3` 13 spedisce già i binari precompilati per tutte le piattaforme, ma pnpm lo ricompilava comunque a ogni installazione — e sul runner Windows la compilazione falliva, fermando la release. Ora è dichiarato come dipendenza da non compilare mai: si usano i binari inclusi nel pacchetto.
- **Aggiornamento dipendenze**: lato Rust `argon2` 0.6.0 (vault esistenti verificati bit-identici), `rusqlite`, `log`, plugin Tauri (updater 2.11.0, dialog, log, opener, single-instance); lato Go `modernc.org/sqlite` 1.58, `go-sqlite3` 1.14.52, `x/crypto` 0.56; lato npm `better-sqlite3` 13, `vitest` 5, `vite` 8.2, `jsdom` 30, `@types/better-sqlite3` 9 e patch/minor varie; action pinnate (`rust-cache`, `install-action`, `deploy-pages`); `engines.node` ≥ 22.22.2 (#601).

## v0.8.47 — L'aggiornamento torna a funzionare (2026-08-02)

> ⚠️ **Se stai usando la v0.8.44, la v0.8.45 o la v0.8.46, questa versione va installata a mano, una volta sola.** Il pulsante «Installa e riavvia» in quelle versioni è proprio ciò che non funziona, quindi non può portarti qui da solo: scarica l'installatore da questa pagina ed eseguilo normalmente, i tuoi dati restano intatti. Dalla v0.8.47 in avanti l'aggiornamento automatico torna a funzionare da solo.

### Fix

- **Le richieste di conferma tornano a comparire, e con esse l'aggiornamento automatico** (#585, #572, #584): su Windows e Linux, premendo «Installa e riavvia» su un aggiornamento disponibile compariva l'errore `Command plugin:dialog|confirm not allowed by ACL` e non succedeva nulla. Lo stesso accadeva, in silenzio, a **tutte** le operazioni che chiedono conferma: cestinare un prompt, promuovere una variante a principale, pulire i log. Un unico difetto li spiegava tutti.

  La causa era una libreria di sistema aggiunta in v0.8.44 per il dialogo «salva con nome» dell'esportazione: quella libreria sostituisce le finestre di conferma della pagina con una richiesta a un comando che però **non esiste**, quindi ogni conferma falliva prima ancora di essere mostrata. Su Mac non si notava, perché lì le conferme erano già state spostate su una finestra interna all'app per un motivo diverso.

  Ora le conferme usano quella stessa finestra interna **su tutti i sistemi**, senza dipendere dalle finestre di dialogo della pagina. Sono state aggiunte verifiche automatiche che falliscono se qualcuno reintroducesse quella dipendenza.

## v0.8.46 — Il crash lascia traccia (2026-08-02)

> Le prove su Windows dopo la v0.8.45 hanno fatto emergere alcuni difetti che il codice, da solo, non permetteva di spiegare: l'app che si chiudeva senza scrivere una riga, schermate che non scorrevano, un pulsante di pulizia che lasciava indietro proprio i file da ripulire. Questa release non chiude tutte quelle segnalazioni — alcune restano aperte apposta — ma fa in modo che il prossimo tentativo lasci finalmente delle tracce leggibili invece del silenzio.

### Sicurezza

- **«Pulisci log» elimina anche i log vecchi** (#584): finora svuotava soltanto il file di log corrente e lasciava intatti quelli archiviati automaticamente quando il log cresce troppo. È un problema, non un dettaglio: quei file archiviati possono contenere **chiavi API scritte in chiaro** dalle versioni precedenti alla v0.8.44, e l'app dichiarava «file di log svuotato» senza averli toccati. Ora vengono eliminati anche loro, con l'elenco di quelli eventualmente non rimossi, e la richiesta di conferma avverte che l'operazione **non è reversibile**. Il file di diagnostica dei crash viene invece conservato di proposito, ed è scritto nella conferma.
- **Il registro attività dice cosa registra davvero** (#583): la sezione, prima chiamata «Audit log AI», stava fra le impostazioni dell'AI ma non registra affatto le richieste ai modelli — traccia le azioni su prompt, cartelle e vault. Ora si chiama **Registro attività**, sta sotto Sicurezza, e spiega quattro cose: cosa registra, dove finisce (un database locale, sul tuo computer), come si consulta (per ora solo esportando il CSV) e a cosa serve. Dichiara inoltre che **titoli, etichette e percorsi di cartella finiscono nei metadati e quindi nel CSV esportato**, mentre il testo dei prompt e le conversazioni no: se un percorso contiene un nome cliente, è bene saperlo prima di condividere quel file.
- **Il file di diagnostica dei crash è protetto e ripulito**: viene creato in modo esclusivo e leggibile solo da te, e i valori degli header vengono oscurati prima di scriverli — così una segnalazione a cui lo alleghi non porta con sé credenziali.

### Fix

- **Editor e Cronologia tornano a scorrere** (#590): nell'editor dei prompt e nella vista Cronologia il testo che usciva dalla finestra era irraggiungibile, **nemmeno con la rotella del mouse**. Non era un problema della barra di scorrimento: mancava proprio un contenitore con un'altezza definita entro cui scorrere, perché il componente che divide i pannelli non lo predisponeva. Corretto anche il caso, che non era stato segnalato, dell'anteprima con contenuti molto lunghi.
- **Un crash del modello semantico lascia una traccia** (#586): su Linux e macOS l'inizializzazione del modello poteva chiudere l'app di colpo **senza scrivere nulla nel log**, rendendo impossibile capire perché. Il motivo del silenzio era doppio: il messaggio finiva su un canale che un'applicazione con interfaccia grafica non ha, e il registro dell'app non intercettava quel tipo di errore. Ora il fallimento viene scritto con motivo, percorso e posizione, e il caricamento della libreria viene controllato prima, in modo che l'errore sia leggibile invece che fatale. **La causa del crash resta da individuare**: questa release non lo risolve, lo rende diagnosticabile.
- **La ricerca semantica non fallisce più in silenzio** (#582): quando il modello non era caricato, la ricerca smetteva semplicemente di usarlo e restituiva i soli risultati testuali, senza dirlo. Il risultato era indistinguibile da «nessuna corrispondenza», e non c'era modo di accorgersi che metà della funzione non stava lavorando. Ora la mancanza del modello viene segnalata, distinta da una ricerca senza risultati.
- **Errori di integrità del modello ora visibili nel log** (#575): diversi casi di fallimento — lettura della cache, cartella privata, estrazione dell'archivio, scaricamento — non lasciavano alcuna riga, nemmeno con il log di debug attivo. Ora ci finiscono tutti.

### Manutenzione

- **Punti di controllo per il prossimo collaudo** (#585, #572, #584, #558): quattro segnalazioni — cancellazione di un prompt, promozione di una variante, pulizia dei log e visualizzatore del log live — descrivono comportamenti che non è stato possibile spiegare leggendo il codice. Invece di lasciarle in attesa di una descrizione a parole, i percorsi coinvolti ora annotano nel log ciò che serve a distinguere le cause: quanto dura la richiesta di conferma (una finestra di conferma vera impiega molto più di pochi millesimi di secondo, quindi il tempo dice se sia mai comparsa), quale valore restituisce, se l'operazione è partita e come si è conclusa, e quante righe di log arrivano rispetto a quante ne vengono mostrate. Nessun testo dei tuoi prompt finisce in quelle annotazioni. **Per raccoglierle serve attivare «Debug log»** in Impostazioni → Sviluppo prima della prova.

## v0.8.45 — Il modello torna a caricarsi (2026-08-02)

> Il secondo giro di prove su Mac ha scoperto che la ricerca semantica non poteva funzionare per nessuno: il controllo di integrità del motore, aggiunto in v0.8.43, confrontava due cose diverse e falliva sempre. Nella stessa release arrivano i collegamenti che portano finalmente al sito della documentazione, e le conferme prima di ogni operazione distruttiva su macOS.

### Sicurezza

- **Conferme prima delle operazioni distruttive su macOS** (#576): su Mac le richieste di conferma non comparivano affatto e **l'operazione veniva eseguita comunque**, come se avessi risposto di sì. Riguardava tutti i punti sensibili: cestinare un prompt, svuotare il cestino, pulire il log. Il componente di sistema usato dalla finestra dell'app non implementa quei dialoghi su macOS. Ora le conferme e gli avvisi usano una finestra interna all'app — su Windows e Linux nulla cambia, perché lì funzionavano già.
- **File temporanei dei download non più dirottabili** (#569): i file temporanei creati durante lo scaricamento del motore di ricerca semantica avevano un nome prevedibile e venivano aperti in modo da seguire un eventuale collegamento piazzato lì da altri. Non era sfruttabile nella configurazione predefinita — serve che qualcuno possa già scrivere nella cartella dati dell'app — ma ora l'apertura fallisce invece di seguire il collegamento, e il tentativo viene annotato nel log.

### Fix

- **La ricerca semantica torna a inizializzarsi** (#575): all'avvio il modello veniva rifiutato con «verifica di integrità fallita, l'hash non corrisponde», sempre, su ogni sistema e a ogni riavvio successivo a uno scaricamento riuscito. Il controllo introdotto in v0.8.43 confrontava l'impronta dell'**archivio** scaricato con quella del **singolo file estratto** da quell'archivio: due valori diversi per costruzione, quindi il confronto non poteva riuscire mai. Il difetto era rimasto nascosto perché fino a v0.8.44 su Mac lo scaricamento falliva prima di arrivarci. In più, quel fallimento **non veniva scritto da nessuna parte**: ora il log di debug riporta impronta attesa, impronta calcolata, percorso e dimensione del file.
- **I collegamenti portano al sito della documentazione** (#554, #555, #557): da v0.8.44 i link si aprivano, ma finivano sui file grezzi del codice sorgente su GitHub invece che sulle pagine pubblicate. L'indirizzo di base era rimasto un segnaposto verso un dominio mai registrato. Ora i badge «?» dell'Editor, la schermata **Guida e aiuto** e i link di **Impostazioni → Informazioni** aprono le pagine su `www.promptaporter.it`, e la voce «sito del progetto» porta alla pagina giusta.
- **Log live più leggibile** (#558): le righe più recenti compaiono ora **in cima** invece che in fondo, il numero di righe caricate passa da 200 a 1000 ed è scegliibile fino a 5000, e il pannello si ricarica quando lo apri. *Resta da verificare* la segnalazione secondo cui, col filtro su «Tutti», l'elenco appare vuoto finché non si tocca un altro filtro: non è stato possibile riprodurla.
- **Promuovere una variante a principale si vede** (#572): l'operazione andava a buon fine ma la schermata non cambiava e nessun messaggio la confermava, così sembrava non essere successo nulla. Ora il pannello di dettaglio si aggiorna e un avviso conferma l'avvenuta promozione.
- **Ordinamento A-Z corretto dopo una promozione** (#573): promuovendo la variante di una variante, l'elenco mostrava le versioni secondarie prima della principale. L'ordinamento si affidava alla forma del titolo anziché al legame fra prompt; ora raggruppa esplicitamente ogni variante sotto il proprio principale.
- **Diff del Ritocco: i numeri di riga restano nel riquadro** (#574): i numeri di riga uscivano dal blocco che scorre e si sovrapponevano alla finestra. È la quarta correzione su questo difetto: le tre precedenti agivano sull'altezza dei contenitori, mentre la causa era il punto di ancoraggio dei numeri, che finiva fuori dall'area scorrevole.
- **Installazione degli aggiornamenti tracciata nel log** (#576): l'avanzamento dello scaricamento e dell'installazione di un aggiornamento non lasciava traccia, rendendo impossibile capire dove si fosse fermato.

## v0.8.44 — Segreti fuori dai log e correzioni dal collaudo su macOS (2026-08-02)

> Il primo uso reale su Mac ha fatto emergere due funzioni che non avevano **mai** funzionato: i link esterni e il download del modello per la ricerca semantica. A queste si aggiunge una correzione di sicurezza che riguarda anche chi usa già l'app — le chiavi API dei provider finivano in chiaro nel log di debug.

### Novità

- **Elenco dei modelli AI sempre aggiornato** (#560): i selettori di modello in Ritocco e Test Golden pescano ora da un registro unico, aggiornato ogni settimana e consegnato con le nuove versioni. I modelli mostrano un nome leggibile («Claude Opus 5») invece dell'identificativo grezzo, le anteprime sono segnalate, e un modello ritirato dal listino resta selezionabile ma marcato come obsoleto — così una configurazione esistente non si rompe. Ollama ed endpoint compatibili restano a testo libero: il loro elenco dipende dalla tua installazione.
- **Note di rilascio: il changelog al posto del testo standard** (#552): in **Impostazioni → Aggiornamenti** il box mostrava un testo generico che rimandava a un changelog non raggiungibile da lì. Ora mostra la sezione di changelog della versione proposta, formattata e con i link funzionanti.

### Sicurezza

- **Chiavi API dei provider non più in chiaro nel log** (#571): con il log di debug attivo, le chiavi di **Anthropic** e **Google Gemini** venivano scritte per intero in `pap.log`, perché la libreria HTTP registra l'intera richiesta e maschera da sé solo alcune intestazioni. Finivano così anche nell'archivio che la schermata Sviluppo invita ad allegare a una segnalazione. Ora sono sostituite da `***` sia nei log nuovi sia in quelli già scritti, quando vengono letti nel visualizzatore o esportati. La chiave OpenAI non era interessata, perché viaggia in un'intestazione già mascherata.
  **Se hai usato il log di debug con una chiave Anthropic o Gemini configurata**, i file già sul disco contengono ancora la chiave in chiaro: usa **Impostazioni → Sviluppo → Pulisci log**, e valuta di rigenerare quella chiave.

### Fix

- **I link esterni ora si aprono davvero** (#554, #555, #557): nessun collegamento dell'app apriva alcunché. Non è una regressione — non hanno mai funzionato, perché mancava del tutto il componente che passa gli indirizzi al browser di sistema. Riparati i badge «?» delle schede dell'Editor (Anteprima, Diagnosi, Test Golden, Import e Var.), i link di **Guida e aiuto** e di **Impostazioni → Informazioni**, e altri due punti con lo stesso difetto ma non segnalati: la sezione Dati con la guida agli aggiornamenti, e «Leggi la guida ai primi passi» nella Libreria. Vengono aperti solo indirizzi `http` e `https`.
- **Ricerca semantica utilizzabile su macOS** (#556): il download del motore falliva sempre su Mac con un errore sull'archivio, e le Impostazioni dichiaravano il modello «pronto» mentre l'avvio rispondeva che mancava. Corretti entrambi: l'estrazione gestisce ora il formato reale dell'archivio su macOS e su Linux, e lo stato non dichiara più pronto ciò che non lo è. L'estrazione è inoltre atomica, così un download interrotto non lascia file parziali scambiati per validi.
- **Diff del Ritocco: righe contenute nel riquadro** (#553): nella schermata «Modifiche proposte» le righe uscivano dal riquadro sovrapponendosi. I due tentativi precedenti (v0.8.40 e v0.8.41) agivano sulla schermata anziché sul componente del confronto; la correzione è ora dentro il componente stesso, che riceve esplicitamente la modalità di dimensionamento. La Cronologia, che usa lo stesso componente, resta invariata.
- **Stima dei costi allineata ai listini reali** (#561): la colonna «costo stimato» dei Test Golden usava una tabella prezzi ferma a inizio anno — Opus sovrastimato di 3 volte, Gemini Flash sottostimato di 8 sull'output. I prezzi vengono ora dallo stesso registro dei modelli e si aggiornano insieme a quello; un modello nuovo arriva già col suo prezzo.
- **La nuova variante compare subito in elenco** (#559): creando una variante con la Libreria ordinata per «recenti», la lista non si riordinava finché non la si ricaricava a mano.
- **Log live e export dei log** (#558): nella maschera Sviluppo il visualizzatore del log live non mostrava righe — il filtro per livello leggeva i campi in ordine invertito rispetto a come vengono scritti. L'esportazione «Esporta ZIP per issue» chiede ora dove salvare il file, invece di scriverlo in una cartella interna.

### Manutenzione

- **Esempio e benchmark di nuovo compilabili** (#562): erano fermi a un'API di `rand` superata da mesi, il che faceva fallire `cargo test` in locale a chiunque mentre la CI restava verde. Azzerati anche 19 rilievi di analisi statica.
- **La CI compila tutto il progetto** (#563): il controllo automatico compilava solo la libreria, ed è la ragione per cui esempio e benchmark hanno potuto marcire senza che nulla lo segnalasse.
- **Build di verifica più veloci** (#564): introdotta la cache delle dipendenze Rust — il job passa da circa 5 minuti a poco meno di 2.

## v0.8.43 — Audit di sicurezza chiuso (2026-08-01)

> Chiude per intero l'audit di sicurezza su client e server: dieci rilevazioni verificate, tutte corrette. Non ci sono novità né cambi visibili nell'uso quotidiano — è una release di sola sicurezza e manutenzione.

### Sicurezza

- **Indirizzo del server Ollama validato ovunque** (#539): il Ritocco del prompt e i Test Golden costruivano la connessione al modello locale usando l'indirizzo ricevuto dall'interfaccia **senza** passare dal controllo già applicato altrove (#457). Un indirizzo manipolato poteva far raggiungere all'app host interni alla rete o servizi di metadata, e nel caso del Ritocco la risposta tornava indietro a chi l'aveva richiesta. Ora la validazione è la stessa in tutti i punti; gli indirizzi legittimi (`localhost`, `https`) restano invariati.
- **Accesso al sync revocabile davvero** (#539): le rotte di sincronizzazione si fidavano dei soli dati contenuti nel token di sessione, valido 24 ore. Un utente disattivato o rimosso dallo spazio di lavoro continuava quindi a sincronizzare fino alla scadenza naturale del token. Ogni richiesta di pull, push e connessione in tempo reale ora rivalida l'utente sul database: la revoca ha effetto immediato.
- **Export CSV: formule neutralizzate** (#540): nell'export del log di audit e dei report di regressione, una cella che iniziava per `=`, `+`, `-` o `@` veniva scritta tale e quale. Un titolo di prompt costruito ad arte e arrivato da un pacchetto di terze parti diventava così una formula eseguita all'apertura del file in Excel, LibreOffice o Sheets — con possibile esfiltrazione delle celle vicine. Le celle a rischio sono ora neutralizzate prima della scrittura.
- **Runtime di ricerca semantica verificato sulla copia caricata** (#541): la libreria ONNX veniva controllata con la sua impronta SHA-256 su disco, ma il caricamento riapriva lo stesso file — con una finestra, per chi avesse accesso in scrittura alla cartella dati, per sostituirla tra il controllo e l'uso ed eseguire codice nativo. Ora la libreria viene copiata in una cartella riservata al singolo processo, l'impronta è verificata **sulla copia** ed è la copia a essere caricata. Modello e tokenizer restano verificati in loco: sono dati, non codice eseguibile.
- **Log del server non più falsificabili** (#541): l'indirizzo richiesto e l'email inviata al login finivano nel log così com'erano ricevuti. Caratteri di controllo inseriti apposta permettevano di fabbricare righe di log inesistenti — e per l'indirizzo bastava una richiesta non autenticata. Entrambi passano ora da un sanificatore prima di essere scritti.
- **Export markdown: niente crash né percorsi fuori cartella** (#541): il suffisso dei nomi file derivava dall'identificativo del prompt tagliando i primi 8 **byte** — un carattere accentato o un'emoji a cavallo del taglio faceva terminare l'app — e non veniva ripulito, così un identificativo importato contenente `../` poteva far scrivere file fuori dalla cartella scelta. Ora il taglio è per caratteri e il nome passa dalla stessa ripulitura usata per titoli e cartelle.

### Manutenzione

- **Documentazione riallineata al codice** (#533, #535, #536, #537): riordino generale in vista della 1.0 — link al sito ufficiale, template svecchiati, la guida ai workflow di CI allineata ai 10 reali, `api-server.md` riportato a ciò che il codice fa davvero (con correzione dell'immagine base Docker, Go 1.23 → 1.25) e la nota, verificata dal vivo, che con certificato EV SmartScreen non mostra più alcun avviso. Il materiale di lavorazione della roadmap è stato spostato in archivio privato (#534).
- **Aggiornamento dipendenze** (#529, #542, #548, #550): rinfresco del lockfile npm che chiude **27 segnalazioni di sicurezza su dipendenze indirette** senza forzare alcuna versione (`pnpm audit` da 31 a 4); patch/minor su svelte 5.56.8, driver.js 1.8.0 e i font; lato Rust `serde` 1.0.229 e **`ort` 2.0.0-rc.12 → rc.13**, il runtime della ricerca semantica; `actions/checkout` 7.0.1.
- **Pulizia della CI** (#538, #544, #545): ripinnato `taiki-e/install-action` a uno SHA raggiungibile dopo un retag upstream che teneva rossa la scheda Dependabot pur con la CI verde; rimosso il job `pnpm audit`, ridondante e con l'esito comunque scartato; rimosso `bootstrap.yml`, workflow one-shot ormai esaurito e già rotto.
- **Strumenti di sviluppo** (#532, #546, #547, #549): nuove procedure interne per la verifica post-pubblicazione delle release firmate e per lo svuotamento degli alert su dipendenze indirette, entrambe corrette dopo il primo giro reale.

## v0.8.42 — Rifiniture updater e vault (2026-07-22)

> Due rifiniture dal triage delle segnalazioni: le note di rilascio nell'updater ora si leggono come testo formattato, e il minimo della password del vault torna a 8 caratteri.

### Fix

- **Note di rilascio leggibili nell'updater** (#524): in **Impostazioni → Aggiornamenti** le note della nuova versione erano mostrate come markdown grezzo (`#`, `-`, `**`); ora vengono renderizzate — titoli, elenchi, grassetti, link. Il contenuto arriva dalla release GitHub ed è sanificato prima della visualizzazione; i link si aprono fuori dall'app, senza far navigare via la finestra.
- **Minimo password vault a 8 caratteri** (#525): il minimo di 12 caratteri introdotto in v0.8.40 (#462) si è rivelato troppo rigido all'uso; torna a 8. I vault già cifrati non sono toccati; il criterio è allineato ovunque (creazione, cambio password, cifratura di un vault esistente, procedura guidata).

## v0.8.41 — Hotfix: scroll del diff nel Ritocco (2026-07-18)

> Hotfix per v0.8.40: su Windows, nella schermata "Modifiche proposte" del Ritocco il diff veniva tagliato senza possibilità di scorrere.

### Fix

- **Scroll del diff nel Ritocco** (#514): su Windows (WebView2) il confronto tra versione attuale e proposta veniva clippato — le righe oltre l'altezza visibile non erano raggiungibili e mancava la barra di scorrimento. L'area del diff è ora un contenitore di scroll indipendente che tiene il confronto entro i propri bordi. Il fix #506 uscito in v0.8.40 era corretto su Chromium/Linux ma non efficace su WebView2.

## v0.8.40 — Cifra un vault esistente + hardening di sicurezza (2026-07-17)

> Ora puoi cifrare un vault nato in chiaro senza ricrearlo da zero: utile per proteggere una libreria esistente e per configurare i provider AI. La release porta anche un giro di hardening di sicurezza (server di sync, messaggi d'errore) e le rifiniture di Ritocco emerse dai primi usi dal vivo.

### Novità

- **Cifra un vault esistente** (#510): se hai creato il vault "in chiaro" (senza password), ora puoi cifrarlo in un secondo momento da **Impostazioni → Sicurezza → "Cifra vault…"**, scegliendo una master password. I dati esistenti (prompt, cronologia, tag, valutazioni) vengono conservati. Questo sblocca anche il salvataggio delle **API key dei provider AI**, che richiede un vault cifrato: prima l'unica via era ricreare il vault da zero.

### Sicurezza

- **Server di sync: timeout HTTP + revoca sessione al refresh** (#511): il server imposta ora timeout espliciti sulle connessioni — chiudendo un possibile denial-of-service da connessioni lente o inattive (gosec G112) — e al rinnovo del token (`/auth/refresh`) rilegge l'utente dal database: un account disattivato non può più estendere l'accesso a oltranza (CWE-613) e i cambi di ruolo/workspace si propagano subito.
- **Messaggi d'errore opachi** (#512): l'app non mostra più il testo tecnico grezzo degli errori di sistema/servizio (database, rete verso i provider AI, file, browser); ora vedi un messaggio chiaro in italiano, mentre il dettaglio tecnico resta nel log per la diagnosi (CWE-209). Riguarda client, server MCP e interfaccia.

### Fix

- **Ripristino della versione pre-Ritocco** (#508): accettando i suggerimenti, la versione precedente del prompt non era più recuperabile dalla cronologia. Ora, se ci sono modifiche non ancora salvate come versione, il testo attuale viene salvato come versione prima di applicare la riscrittura, così resta ripristinabile.
- **Indicatore di attesa** (#507): durante la chiamata al modello AI è ora mostrato uno spinner ben visibile con l'indicazione che la richiesta è in corso.
- **Diff scrollabile e stile coerente** (#506): il confronto tra versione attuale e proposta ora scorre dentro i bordi della modale invece di sbordare, e i pulsanti usano lo stile standard delle altre finestre.

## v0.8.39 — Hotfix: avvio Windows dopo l'aggiornamento (2026-07-16)

> Hotfix per v0.8.38: su Windows, dopo l'aggiornamento in-app l'applicazione non si avviava più (veniva interpretata come applicazione "da terminale"), per una collisione di nomi tra il binario dell'app e la CLI `pap` bundlata nell'installer.

### Fix

- **Avvio Windows ripristinato dopo l'update**: la CLI `pap` inclusa nell'installer è ora installata in una sottocartella dedicata (`bin\`) e l'eseguibile dell'app è forzato a `Prompt a Porter.exe` (`mainBinaryName`), eliminando la collisione con l'omonimo `pap.exe` che impediva l'avvio della GUI. L'opzione "aggiungi `pap` al PATH" aggiunge ora solo la cartella della CLI. Il binario CLI Windows standalone viene firmato Authenticode in fase di signing.

## v0.8.38 — Ritocco: suggerimenti AI per migliorare un prompt (2026-07-16)

> Nuova funzione **Ritocco**: dal pannello di editing, un provider AI configurato dall'utente suggerisce migliorie al prompt — tarate sul modello per cui è scritto — e la versione riscritta può essere accettata come nuova versione. Design in `docs/roadmap/ritocco.md`. La release porta anche un fix di sicurezza sullo script di setup Linux e gli aggiornamenti di dipendenze del giro di triage confluiti nel frattempo.

### Novità

- **Ritocco — suggerimenti AI sul prompt**: se hai configurato almeno un provider AI (**Impostazioni → Provider AI**), il pulsante ✦ nel pannello di editing apre una modale che invia il prompt e le linee guida ufficiali di prompting del suo **modello target** al provider scelto, e propone dei **suggerimenti** insieme a una **versione riscritta** (mostrata a diff). *Accetta suggerimenti* salva la riscrittura come **nuova versione** del prompt, preservando lo storico. Le linee guida per famiglia (Anthropic/OpenAI/Google/generico) sono incluse nell'app: nessuna connessione extra oltre al provider che hai configurato.

### Sicurezza

- **Passphrase updater transiente nel setup Ubuntu** (#479): `scripts/setup-ubuntu.sh` inseriva nel blocco `.bashrc` un `export` della passphrase della chiave Tauri Updater, lasciandola nell'ambiente di *ogni* processo dell'utente per l'intera sessione (leggibile via `/proc/<pid>/environ`). Ora una funzione `pap-sign` la legge dal keyring e la inietta solo nell'ambiente del singolo comando di firma — stesso pattern per-processo già usato su Windows in `sign-release.ps1` (#466/#477) — e fallisce in modo esplicito se il keyring non la restituisce (niente firma con passphrase vuota).

### Manutenzione

- **Provider Gemini configurabile** (fix): il vincolo del database non elencava `gemini` tra i provider ammessi, pur essendo supportato da codice e interfaccia; ora è possibile salvarlo e usarlo (migrazione `V016`).
- **Vitest + coverage-v8 a 4.x** (#492): `packages/shared-schema` e `apps/mcp-server` erano rimasti su Vitest 3.x mentre `apps/client` era già sulla 4.x; le PR Dependabot separate fallivano perché `@vitest/coverage-v8` 4.x richiede `vitest` 4.x e viceversa. Allineati alla 4.1.10 in un bump atomico, con un nuovo gruppo `vitest` in `dependabot.yml` (major inclusi) così i prossimi salti arrivano già accoppiati.
- **Aggiornamento dipendenze** (#485, #486, #487, #489): `golang.org/x/crypto` 0.54.0 (fix di sicurezza upstream: verifica del tipo di chiave in `authorized_keys`, limiti sui parametri delle chiavi DSA, data race in `acme/autocert`), `go-chi/chi` 5.3.1, `regex` 1.13.0 (client Tauri) e `actions/upload-artifact` v7.

## v0.8.36 — App macOS universale (supporto Mac Intel) (2026-07-11)

> Patch mirato: la v0.8.35, prima release con app macOS, girava solo su Apple Silicon e su Mac **Intel** veniva rifiutata con "non è supportato su questo Mac".

### Fix

- **App macOS come binario universale** (arm64 + Intel x86_64): un solo `.dmg` che gira nativo su tutti i Mac, non più solo Apple Silicon. L'auto-update copre entrambe le architetture. (La versione minima di macOS non era in causa: resta 10.13.)

## v0.8.35 — Hardening di sicurezza: backlog sync-server + batch LOW (2026-07-11)

> Chiusura del backlog di sicurezza aperto dalla review 2026-07-05: 8 issue in 4 gruppi (`/gh-triage`), risolte in 4 PR con review adversariale obbligatoria su ogni gruppo. Le review hanno intercettato **4 difetti gravi in cui il fix stesso non proteggeva davvero** — corretti prima del merge — e fatto emergere **2 vulnerabilità pre-esistenti** non nel piano iniziale (un write bypass cross-tenant e un bug che rompeva silenziosamente il WebSocket in produzione).

### Sicurezza

- **Server di sync: hardening completo** (#450, #451, #452, #453, #454): la paternità dei prompt (`AuthorUserId`) è ora forzata lato server e non più accettata dal client (impediva di falsificare l'autore altrui); rate-limiting sul login con equalizzazione dei tempi (anti user-enumeration) e tetto sulla dimensione dei body; CORS ristretto a una allow-list esplicita (con deny-all reale di default, non solo dichiarato); WebSocket blindato (limite di lettura, ping/pong, token via header invece che in URL, algoritmo JWT fissato a HS256); avvio TLS-only salvo dichiarazione esplicita di reverse-proxy.
- **Server di sync: write bypass cross-tenant** (#482): un utente di un workspace poteva sovrascrivere prompt e tag di *un altro* workspace indovinandone l'Id, perché l'aggiornamento filtrava solo per Id e non per workspace (CWE-639). Ora un Id appartenente a un altro tenant viene rifiutato come conflitto, senza toccare la riga. Vulnerabilità pre-esistente emersa durante la review.
- **Client di sync: token nel vault cifrato** (#455): il token di sincronizzazione non è più scritto in chiaro in `preferenze.json` ma custodito nel vault SQLCipher; il client accetta ora solo endpoint `https://`/`wss://` e trasmette il token via `Sec-WebSocket-Protocol` invece che nella query string (dove finiva nei log dei proxy).
- **Server MCP: difesa da prompt-injection indiretta** (#462): i contenuti del vault restituiti al modello sono ora incorniciati in `<untrusted_vault_content>` con neutralizzazione del delimitatore, così un prompt malevolo non può chiudere la cornice in anticipo e iniettare istruzioni.
- **Passphrase di firma fuori dalla process list** (#466): la passphrase della chiave updater non è più passata come argomento della riga di comando (visibile ad altri processi via `/proc/*/cmdline` o `Win32_Process`), ma tramite variabile d'ambiente del solo processo di firma.
- **Batch di irrigidimenti minori** (#462): password del vault minima a 12 caratteri per i nuovi vault; export dei log di debug fuori da `/tmp` e creato già con permessi `0600`; CSP con `object-src 'none'` e `base-uri 'self'`; DSN SQLite della CLI costruito in modo sicuro; `apps/cli/go.sum` versionato (lock supply-chain); `SECURITY.md` allineato alla policy "ultima release".

### Manutenzione

- **Aggiornamento dipendenze** (#470, #471, #483): patch/minor su tauri (2.11.5), rand (0.10.2), sha2 (0.11.0) e il gruppo npm (vite 8.1.4, CodeMirror, svelte-check, zod, tsx, tra gli altri).



> Security review dell'intero progetto, risolta in 3 gruppi (client, server MCP, CI/script). La review adversariale sulle PR ha intercettato due difetti critici in cui il fix stesso non proteggeva davvero — corretti prima del merge.

### Fix

- **Aggiornamento su Linux/macOS: l'app si riavvia da sola** (#443): dopo aver installato un aggiornamento, su Linux (AppImage/.deb) e macOS l'app non ripartiva automaticamente (funzionava solo su Windows). Ora esegue il riavvio esplicito; se non è possibile (es. installazioni `.deb`) mostra un messaggio che invita a riaprirla manualmente.

### Sicurezza

- **Chiavi API rifiutate su vault non cifrato** (#456): salvando una chiave API di un provider su un vault *non* cifrato, l'app ora rifiuta l'operazione con un errore chiaro, invece di scriverla in chiaro nel database.
- **Validazione dell'endpoint dei provider AI** (#457): il `base_url` dei provider viene ora validato con un vero parser di URL — solo `https://` (o `http://` verso `localhost`), niente `file://` né trucchi tipo `http://localhost@host-esterno`. Impedisce che una chiave API finisca, in chiaro, verso un endpoint non fidato. La verifica scatta anche all'uso, non solo al salvataggio, così valgono anche le configurazioni già esistenti.
- **Verifica di integrità dei file scaricati** (#458): il modello di embeddings e la libreria `onnxruntime` vengono verificati con SHA-256 (fail-closed) prima di essere estratti o caricati, e ri-verificati a ogni avvio — non solo al primo download — per impedire la sostituzione della libreria nativa a posteriori.
- **Azzeramento in memoria delle chiavi del vault** (#459): le chiavi di cifratura e le password del vault vengono ora azzerate dalla memoria appena non servono più (incluse le copie esadecimali passate a SQLCipher), riducendo l'esposizione a memory dump.
- **Server MCP: validazione degli input** (#460): gli argomenti dei tool MCP sono ora validati a runtime con schemi condivisi (nuovo pacchetto `shared-schema`), con limiti di dimensione e un tetto aggregato sul payload, così un client MCP malevolo non può più far crashare il server né saturarne CPU/memoria.
- **Pipeline di rilascio e script** (#445, #446, #447, #461): chiusa una injection via nome del tag in `release.yml`; passphrase della chiave di firma non più in chiaro (DPAPI su Windows, keyring su Linux); **corretto il gate anti-segreti di pubblicazione, che passava sempre** (ora fail-closed, con test di regressione); permessi minimi (`contents: read`) sui workflow di build e verifica dei checksum sui download di setup.

## v0.8.33 — Triage: fix Test Golden, export audit e pacchetto .deb Linux (2026-07-04)

> Ciclo di triage: 4 issue segnalate durante i primi test dal vivo su Linux, risolte in 3 gruppi, più le rifiniture per la tray su XFCE.

### Fix

- **Test Golden: controllo embeddings immediato per "cosine"** (#435): eseguendo un golden con similarità `cosine`, l'app verifica **subito** che il modello embeddings sia inizializzato e — se non lo è — segnala l'errore prima di chiamare (e pagare) il provider AI, invece di scoprirlo alla fine.
- **Test Golden: campi obbligatori evidenziati** (#436): nel modale di creazione/modifica, se salvi con **Etichetta** o **Output atteso** vuoti il campo mancante viene ora evidenziato con bordo rosso, così è chiaro cosa manca.
- **Audit Log AI: esportazione CSV** (#438): risolto l'errore *"invalid type: null"* che compariva cliccando **Esporta CSV**.
- **Pacchetto `.deb` Linux: errori lintian** (#437): corretti il contatto Maintainer (con email), la dipendenza da `libc6`, il file di copyright (dalla LICENSE) e la categoria della voce nel menu applicazioni. Restano fuori scope changelog/man page/Section (limiti del bundler Tauri).
- **Linux/XFCE: guida per l'icona nel tray** (#439): documentato in troubleshooting che su XFCE/Xubuntu serve il plugin *Status Notifier* del pannello perché l'icona compaia; il `.deb` dichiara ora la dipendenza `libayatana-appindicator3-1`.

## v0.8.32 — Build Linux riabilitata + fix CLI e linter (2026-07-04)

> Torna la build Linux nella release, e arrivano correzioni a linter e CLI.

### Feature

- **Build Linux nella release** (#432): la pipeline di rilascio produce di nuovo i pacchetti **`.deb`** e **`.AppImage`** (x86_64) per Linux, con auto-update via AppImage. Restava solo Windows; ora Windows + Linux (macOS ancora escluso, richiede la notarization Apple).
- **CLI: `render` più completo e versione corretta** (#430): il comando `pap render` ora **espande i segnaposti globali** `{{global nome}}` leggendo il vault, e **avvisa** quando lascia intatti segnaposti non compilati, globali non trovati o import `{{import "..."}}` (che la CLI non espande) — l'output non è più silenziosamente incompleto. Inoltre `pap version` non mostra più un numero fisso: riflette la versione dell'app.

### Fix

- **Linter: `{{global}}` e `{{import}}` non più segnalati a torto** (#428): la regola PH003 ("nome segnaposto con caratteri non consentiti") segnalava erroneamente le sintassi valide `{{global nome}}` e `{{import "..."}}`. Ora le riconosce come corrette; un nome globale davvero malformato continua a essere segnalato.

## v0.8.31 — Rifiniture Test Golden + fix editor dopo ripristino (2026-07-04)

> Tre correzioni nate dai test dal vivo su Test Golden e Cronologia.

### Fix

- **Inserimento guidato delle variabili golden** (#422): nel modale di creazione/modifica di un test golden, il campo "Variabili di input" non è più un JSON grezzo con placeholder `{}` poco chiaro: ora l'app legge il prompt, estrae i suoi segnaposti `{{nome}}` (esclusi i globali) e mostra **un campo per ciascuno**. Se il prompt non ha segnaposti lo indica; se il contenuto non è leggibile ricade sulla vecchia casella JSON. Aggiunta anche una breve **descrizione** sotto il selettore della funzione di similarità.
- **Selettore del modello a tendina** (#423): eseguendo un golden, per i provider pubblici (Anthropic, OpenAI, Google/Gemini) il campo "Modello" è ora un **menu a tendina** coi modelli noti; per gli altri provider (Ollama, endpoint compatibili) resta un campo di testo libero. Il modello predefinito configurato nelle impostazioni pre-seleziona la voce.
- **Editor aggiornato dopo un ripristino** (#425): ripristinando una versione precedente dalla Cronologia, tornando al tab Editor si vedeva ancora il testo vecchio. Ora l'editor mostra subito il contenuto della versione ripristinata.

## v0.8.30 — Test Golden completo + connettore varianti solo in A-Z (2026-07-04)

> La funzione Test Golden diventa pienamente usabile dall'interfaccia (esecuzione singola con dettaglio, modifica, giudice per llm-judge, costo stimato), e il connettore delle varianti compare solo con l'ordinamento alfabetico.

### Feature

- **Test Golden — esecuzione singola con dettaglio** (#418): il tasto "Esegui" su un singolo golden ora apre un pannello che sceglie provider/modello, lancia il test e mostra il **dettaglio del risultato**: esito Passato/Fallito, **punteggio di similarità** con barra e soglia, provider · modello · latenza · token, **output ricevuto** a confronto con quello atteso, ed eventuali errori del provider. Un badge di ultimo esito compare accanto a ogni golden.
- **Test Golden — modifica** (#419): ora è possibile **modificare** un golden esistente (prima si poteva solo creare o eliminare).
- **Test Golden — giudice per llm-judge** (#420): i golden che usano la valutazione `llm-judge` mostrano i selettori del **provider giudice** (sia in esecuzione singola sia in batch), così vengono eseguiti correttamente invece di dare errore.
- **Test Golden — costo stimato** (#421): ogni esecuzione mostra una **stima del costo** (`~$…`) basata sui token; prezzi indicativi per Anthropic/OpenAI/Gemini, gratis per i modelli locali Ollama.

### Fix

- **Connettore varianti solo con ordinamento "A-Z"** (#417): il rientro e il connettore **↳** delle varianti ora compaiono solo con l'ordinamento alfabetico, dove padre e variante tendono a stare vicini; con gli altri criteri (Recenti/Popolari/Migliori) la lista resta piatta.

## v0.8.29 — Lista: voto medio in "Migliori" + connettore varianti riparato (2026-06-30)

> Due interventi sulla colonna elenco prompt: l'ordinamento "Migliori" ora mostra il voto, e il connettore delle varianti torna a comparire.

### Feature

- **Voto medio nell'ordinamento "Migliori"** (#415): nella lista, ordinando per **Migliori**, la card mostra ora il **voto medio a due decimali** (media degli ultimi 90 giorni, la stessa finestra usata dall'ordinamento) al posto del conteggio usi. Negli altri ordinamenti resta il numero di usi; in densità "compatta" resta il tempo relativo. Formato coerente con la tab Valutazioni (segno `+` sui positivi, `—` se nessun voto nella finestra).

### Fix

- **Connettore varianti di nuovo visibile in lista** (#416 — chiude una regressione di #412): il rientro e il connettore **↳** ("Variante di «…»") non comparivano più perché la query della lista non restituiva il campo `parent_prompt_id` (era esposto solo nel dettaglio). Ora la lista lo include di nuovo, senza modifiche al frontend.

## v0.8.28 — Impostazioni: scroll indipendente tra sidebar e dettaglio (2026-06-30)

> Rifinitura del riordino di v0.8.27: nel menu Impostazioni la barra delle sezioni a sinistra e l'area dei dati a destra ora scorrono separatamente.

### Fix

- **Scroll indipendente nel menu Impostazioni** (#414): la modale aveva un unico contenitore di scroll, così scorrendo il dettaglio scorreva via anche la sidebar. Ora la **lista delle sezioni** (sinistra) e l'**area di dettaglio** (destra) hanno ciascuna il proprio scroll, e la casella di ricerca resta **pinnata** in cima alla sidebar. Introdotto un prop opt-in `corpoFisso` sulla primitiva `Modale` (master-detail a tutta altezza), senza impatto sugli altri modali.

## v0.8.27 — Impostazioni riordinate (sidebar a 6 gruppi) + rifiniture header e ordinamento (2026-06-30)

> Il menu Impostazioni, cresciuto a 10 voci più un accordion eterogeneo, viene riorganizzato in una sidebar a gruppi con un solo modo di navigare. In più, due rifiniture nate dall'uso e un ordinamento "Migliori" più equo.

### Feature

- **Impostazioni riorganizzate** (#413): la sidebar passa da 10 voci flat + l'accordion "Avanzate" (7 sotto-voci eterogenee) a **17 voci di primo livello raggruppate in 6 sezioni di dominio** — *Personalizzazione*, *Contenuti*, *AI*, *Sicurezza & Sync*, *Sistema*, *Aiuto*. Un solo pattern di navigazione (un clic = una pagina, niente più accordion). **Hotkey**, **Linter** e **Segnaposti globali**, prima sepolti dentro "Avanzate", diventano voci di primo livello; **Aggiornamenti** esce da "Sviluppo" in sezione propria; debutta la pagina **Informazioni** (versione runtime, codename, link al progetto).
- **Ordinamento "Migliori" più equo** (#413): a parità di rating medio negli ultimi 90 giorni, l'ordinamento per qualità mette davanti il prompt con **più voti** (un 1.0 su 10 voti batte un 1.0 su 1 voto): più consenso = stima più affidabile.

### Fix

- **Header più pulito** (#413): rimosso il glifo "P" ridondante accanto al codename (restano codename del ciclo + versione reale).
- **Nome vault subito visibile** (#413): a fine onboarding lo store del vault viene ricaricato, così lo switcher mostra immediatamente il nome scelto invece del default "Personale" letto al boot.

## v0.8.26 — Angolo in alto a sinistra, bottoni editor, varianti e grande manutenzione (Go 1.25, vitest 4) (2026-06-29)

> Tre interventi UI nati dai test dal vivo (#402, #403, #404) più un ampio giro di manutenzione delle dipendenze — incluso lo **sblocco della catena Go 1.25**, rimasta ferma due settimane.

### Feature

- **Angolo in alto a sinistra ridisegnato** (#404):
  - **Header in-app**: rimossa la ripetizione di "Prompt a Porter" (era sia nel titolo finestra OS sia nell'header) — ora resta il solo glifo come logo. Il numero di versione non è più la stringa hardcoded errata "v0.8 redesign shell" ma viene letto a runtime (`getVersion()`), quindi è sempre quello reale.
  - **Nome del vault personalizzabile**: lo slot prima fisso a "Personale" ora mostra il **nome del vault** scelto dall'utente in onboarding (persistito in `Preferenze.nome_vault`, retro-compatibile con i vault esistenti che continuano a mostrare "Personale").
  - **Codename "Ago e Filo"**: l'header riserva uno spazio dedicato al codename editoriale del rilascio. L'intero ciclo pre-1.0 porta il codename di laboratorio **"Ago e Filo"**; alla 1.0 subentrerà il primo nome del pool in ordine alfabetico ("Arioso Atelier"). Convenzione in `docs/roadmap/stagioni-e-nomi-rilascio.md`.
- **Varianti evidenziate nella lista** (#403): le card delle varianti di un prompt ora hanno un **rientro** e un connettore **↳** con tooltip "Variante di «titolo padre»", così si vede il legame con il prompt principale. Scelta di design senza riordino della lista: ordinamento, drag-and-drop e multi-selezione restano invariati.

### Fix

- **Bottoni dell'editor finalmente funzionanti** (#402): nella toolbar dell'editor i tre bottoni in alto a destra — **preferito**, **fork**, **export Markdown** — erano stub rimasti dal redesign (facevano solo `console.log`) e i tooltip finivano con un fuorviante "(F8)". Ora sono cablati ai comandi backend già usati dal menu contestuale (`libreria_toggle_preferito`, `prompt_fork`, `prompt_export_markdown`) e i tooltip sono corretti.

### Dipendenze e infrastruttura

- **Catena Go 1.25 sbloccata** (#405 — chiude #334, #339, #396): il CLI passa a Go 1.25 (`modernc.org/sqlite` 1.53). Il blocco di due settimane non era golangci-lint ma l'**action `golangci-lint-action@v6`** che scaricava un binario non-go1.25; bumpata a **v9** il lint gira correttamente sul modulo go1.25. Sistemati anche i rilievi `errcheck` latenti emersi col lint ora funzionante.
- **Migrazione a vitest 4** (#401): bump di `vitest` e `@vitest/coverage-v8` a 4.x con adeguamento delle tipizzazioni dei mock (in vitest 4 `vi.fn()` non è più assegnabile a una firma specifica senza generico).
- **Major Rust**: `rand` 0.9 → 0.10 (#406, API rinominata `OsRng`→`SysRng`, `TryRngCore`→`TryRng`), `zip` 4 → 8 (#344), `ndarray` 0.16 → 0.17 (#346).
- **Gruppi patch-minor e bump minori**: aggiornamenti cargo e npm raggruppati (#398, #399, #407) e singoli — `go-sqlite3` (#395), `actions/checkout` v7 (#397), `@types/node` 26 (#400), `actions/upload-pages-artifact` v5 (#337).

## v0.8.25 — Triage: identifier `com.pap.client`, tab Valutazioni, golden e pulizia CI (2026-06-19)

> Ciclo di triage: 5 issue risolte in 4 gruppi (3 isole indipendenti + 1 cluster coordinato per il file `release.yml` condiviso). #334 (Go 1.25) resta rinviata per il deadlock golangci-lint/go1.25.

### Feature

- **Tab "Valutazioni" + selettore formato in anteprima** (#390): la nuova tab **Valutazioni** mostra l'aggregato dei rating finora orfano (media, conteggio positivi/neutri/negativi, stato vuoto) leggendolo dal comando già esistente `rating_aggregato`. Il selettore del **formato output** nella maschera Compila è stato spostato dalla colonna del form all'header dell'anteprima, come chip compatti (con `role=group` + `aria-pressed` per gli screen reader).

### Fix

- **Creazione golden funzionante** (#382): il bottone **"+ Golden"** nella tab Test golden era uno stub (`console.log`) e non apriva nulla. Ora apre una modale di creazione collegata al comando backend `golden_crea` (etichetta, variabili di input, output atteso, funzione di similarità, soglia di tolleranza), con ricarica della lista e gestione errori inline.
- **Bundle identifier rinominato in `com.pap.client`** (#389): l'identifier Tauri non termina più con `.app` (sconsigliato, bloccava i build macOS). Allineato in modo coerente nei tre client (desktop, MCP server, CLI) così che risolvano lo stesso vault, con **migrazione one-shot non distruttiva** dei dati dalla vecchia cartella `com.pap.app` alla nuova all'avvio (idempotente, non-fatale, e che non segue i symlink).
- **CI: bump `actions/checkout@v5`** (#388): allineate tutte e 9 le workflow per eliminare il warning di deprecazione di Node 20 (`actions/checkout@v4` veniva forzato su Node 24). DEP0040/DEP0190 annotati come deprecazioni transitive non azionabili.
- **Pulizia 5 warning Rust nei test** (#387): rimossi import e variabili inutilizzati, un nome di test non in snake_case e un `assert` sempre vero, tutto in codice di test (nessun impatto di produzione).

## v0.8.24 — Linter personalizzabile (2026-06-19)

> Il linter dei prompt diventa personalizzabile da **Impostazioni → Linter**: silenzia le regole che non ti servono, cambiane la severità e regola le soglie numeriche. Più un fix all'icona della tab Diagnosi.

### Feature

- **Linter personalizzabile** (#381, #383, #384, #385): nuovo pannello in **Impostazioni → Linter** con il catalogo completo delle regole (titolo, codice, severità, descrizione) come unica fonte di verità dal backend.
  - **Attiva/disattiva** per singola regola o per intera famiglia (Lunghezza, Segnaposti, Privacy, Stile, Import).
  - **Severità regolabile**: declassa o promuovi ogni avviso fra Errore / Avviso / Info (es. portare le email da Avviso a Info).
  - **Soglie numeriche editabili**: caratteri massimi (LEN001), caratteri minimi (LEN002) e ripetizioni minime (STY001).
  - **Ripristina** per singola regola o globale; valori fuori scala riportati entro limiti sensati. Le modifiche si applicano subito alla tab Diagnosi e sono salvate localmente sul dispositivo.

### Fix

- **Icona severità nella tab Diagnosi** (#386): le icone mostravano sempre il simbolo "Info" perché il confronto usava valori capitalizzati mentre il backend li invia in minuscolo. Ora Errore mostra il cerchio, Avviso il triangolo, Info la "i". (Il colore del bordo era già corretto.)

## v0.8.23 — Menu contestuale, checklist "Primi passi" e sintassi `{{global}}` (2026-06-19)

> Tre filoni: un **menu contestuale (tasto destro)** context-aware su tutta l'app, il completamento della **guida** con la checklist "Primi passi", e l'allineamento della **sintassi dei segnaposti globali** all'inglese.

### Feature

- **Menu contestuale (tasto destro)** (#374-#380): un menu che cambia in base a dove clicchi, costruito su un primitivo riusabile (posizionamento al cursore con flip ai bordi, submenu, navigazione da tastiera ↑/↓/←/→/Esc, `role=menu`). Superfici coperte:
  - **Card prompt**: Apri · Apri in Compila · Duplica (fork) · Preferito · Sposta in cartella ▸ · **Gestisci tag ▸** (con spunta sui tag già presenti) · Esporta come Markdown · Elimina.
  - **Cartelle** (sidebar): Nuovo prompt qui · Nuova sottocartella · Rinomina (modifica **inline**) · Elimina (i prompt tornano alla libreria).
  - **Editor**: Taglia/Copia/Incolla/Seleziona tutto + Inserisci segnaposto / segnaposto globale / import.
  - **Chip tag**: Filtra per questo tag · Rimuovi dal prompt. **Pillole varianti**: Passa · Promuovi a principale · Elimina.
  - **Selezione multipla** (≥2 prompt): Confronta · Sposta N in cartella · **Aggiungi tag a N** · Esporta N come Markdown · Elimina N (conferma unica).
  - Le azioni "crea tag su prompt" usano due comandi backend dedicati (`prompt_tag_aggiungi`/`prompt_tag_rimuovi`) che non rigenerano una versione del prompt.
- **Guida — checklist "Primi passi"** (#372): widget dismissibile in basso a destra che traccia 5 prime azioni (crea un prompt, aggiungi un tag, usa un segnaposto, compila, usa un import). Rilevamento basato sulle azioni reali, così il vault demo importato non pre-spunta nulla.

### Modifiche

- **Sintassi segnaposto globale: `{{globale nome}}` → `{{global nome}}`** (#371): per coerenza con la keyword inglese `import`. Aggiornati parser (editor/anteprima/compila), inserimento da toolbar, tutta la documentazione utente e il vault demo. (Cambio netto: i prompt esistenti che usano `{{globale ...}}` vanno aggiornati alla nuova forma.)

### Fix

- **Ancora della guida ai segnaposti globali** (#373): l'heading del glossario conteneva la sintassi, generando uno slug che non combaciava col deep-link `#segnaposti-globali` (atterrava a inizio pagina, sia su GitHub sia sul sito). Heading puliti.

## v0.8.22 — Fix: il tour di benvenuto non partiva (2026-06-18)

> Hotfix della guida: il pulsante "Avvia il tour" non faceva nulla (regressione runtime non coperta dalla CI, che valida solo build/type). Il tour di benvenuto ora parte regolarmente.

### Fix

- **Il tour di benvenuto non partiva dal pulsante** (#370): premendo "Avvia il tour" (dall'hub **Guida e aiuto** o dall'invito post-onboarding) non succedeva nulla. L'`$effect` di `Shell` che avvia il tour annullava i `requestAnimationFrame` nel proprio *cleanup*: `consumaRichiesta()` rimette il flag della richiesta a `false` dentro `untrack`, ma `untrack` sopprime solo la raccolta delle dipendenze in lettura, **non** la notifica di scrittura — quindi l'effect si ri-eseguiva e Svelte lanciava il cleanup del run precedente, annullando i rAF *prima* che il tour partisse. Spostata la cancellazione dei rAF in `onDestroy` (solo smontaggio reale di `Shell`), con dedup dei click ravvicinati. Il micro-tour per-feature (#369) non era affetto (schedula i rAF fuori da un `$effect`).

## v0.8.21 — Tour guidato: offerta automatica e micro-tour (2026-06-18)

> Completa la guida interattiva (Fase 1): il tour di benvenuto ora viene **offerto** automaticamente al primo utilizzo e nascono i primi **micro-tour** contestuali per-feature.

### Feature

- **Invito automatico al tour di benvenuto** (#368): la prima volta che si raggiunge la libreria senza aver mai visto il tour (tipicamente subito dopo l'onboarding) compare un **invito non invadente** in basso a destra — *offerto, mai forzato*. "Avvia il tour" lancia il tour spotlight di benvenuto; "Non ora" lo nasconde e non si ripropone più (il tour resta sempre rilanciabile da **Impostazioni → Guida e aiuto**). Realizzato come toast cortese (`role=status`/`aria-live=polite`) che **non cattura il focus**, per non risultare invadente subito dopo la configurazione.
- **Micro-tour contestuali per-feature** (#369): tour brevi (2 passi) offerti alla **prima apertura** di un'area avanzata, per imparare "appena prima del bisogno" invece di tutto all'inizio. Il primo micro-tour è sulla tab **Import componibili / Varianti A/B/C**: alla prima apertura evidenzia le due sezioni e cosa farci. L'infrastruttura è generalizzata (registro dei tour + flag "già visto" versionato per ciascuno), pronta per aggiungerne altri quando le rispettive aree maturano.

## v0.8.20 — Cestino, warning import e guida interattiva (2026-06-17)

> 3 feature (#302 cestino, #303 warning import, guida/tutorial interattivo) + 2 fix di syntax highlighting (#353, #304) + manutenzione dipendenze/CI. #334 (CLI Go 1.25) resta rinviata (golangci-lint non ancora pronto per go1.25).

### Feature

- **Cestino prompt** (#302): i prompt cancellati non spariscono più definitivamente ma finiscono in un **Cestino** (nuova vista nella sidebar, gruppo VISTE) da cui si possono **ripristinare** o **eliminare in modo definitivo**, oltre a uno **svuota** complessivo. Backend `cestino.rs` (`cestino_lista`/`prompt_ripristina`/`prompt_elimina_definitivo`/`cestino_svuota`); la cancellazione era già soft-delete (`DeletedAt`), quindi i dati erano già conservati. Fix correlato: la cancellazione non distrugge più i tag associati, così il ripristino li riporta intatti. L'eliminazione definitiva è una purge fisica in transazione (versioni, import, rating, golden; varianti/fork promossi a indipendenti).
- **Warning cancellazione prompt importati** (#303): cancellando un prompt **referenziato da altri** via `{{import}}`, ora compare un avviso con la **lista dei prompt impattati** e l'opzione di **rimuovere in massa** quegli import prima di cancellare (invece di lasciare riferimenti rotti). Backend `prompt_dipendenti` + `import_rimuovi_da_dipendenti` (rimozione dei token import dal body dei dipendenti, in transazione, con snapshot di versione). Primo taglio: *annulla* oppure *rimuovi gli import e cancella*; la sostituzione con un altro prompt da dropdown è rinviata.
- **Guida interattiva in-app** (#364-#367): nuovo sistema di aiuto a strati. Un pulsante **"?"** sempre visibile nel titlebar apre l'hub **"Guida e aiuto"** (in Impostazioni) con i link alla documentazione raggruppati per tema; badge **"?"** contestuali accanto ai pannelli più ostici (segnaposti, globali, golden/test, import componibili, varianti, ricerca, linter) aprono la pagina giusta nel browser; e un **tour guidato di benvenuto** (driver.js) evidenzia passo-passo le aree chiave dell'interfaccia (lanciabile dall'hub). I link puntano per ora alla documentazione su GitHub, switchabili al sito dedicato in un solo punto (`docs-links.ts`).

### Fix

- **Colorazione dei segnaposti globali** (#353): in editor i segnaposti globali `{{globale nome}}` non venivano evidenziati perché la regex riconosceva solo la forma a parola singola `{{nome}}`. Estesa la regex (`placeholder-highlight.ts`) per riconoscere anche `{{globale <nome>}}` con un capture group come unica sorgente di verità, e aggiunta una decoration distinta (`cm-segnaposto-globale`, accento viola) per distinguerli visivamente dai segnaposti normali. Un `{{globale}}` senza nome resta trattato come segnaposto normale (comportamento documentato e testato).
- **Colorazione degli import parametrizzati** (#304): gli import con modificatori M4 `{{import "X" with k=v}}` / `{{import "X" version=N}}` non venivano colorati per intero perché la regex frontend (`import-tokens.ts`) si fermava al path tra virgolette, non allineata al backend. Allargata la regex per includere i modificatori nello span evidenziato e nel target hover/click; corretta la stessa regex nella utility `estrai-imports.ts` (gli import parametrizzati erano invisibili anche ai pannelli laterali). Test di adiacenza inclusi (due token su una riga non vengono fusi).

### Manutenzione

- **Aggiornamenti dipendenze e CI**: bump `@types/node` 22→25 e `better-sqlite3` 11→12 (dev), e delle GitHub Actions `pnpm/action-setup` 4→6 e `actions/setup-node` 4→6. Aggiunto un `ignore` per `dtolnay/rust-toolchain` in Dependabot (il toolchain Rust è gestito a mano in lockstep tra workflow e `rust-toolchain.toml`).
- **Pulizia canary**: rimosso il job obsoleto `rust-pinfree` dal `dep-canary` (i pin brotli erano già stati rimossi), che faceva fallire il canary a ogni run schedulato.

> 1 issue (#333) dal triage delle migrazioni dipendenze + pulizia dei pin brotli temporanei segnalata dal canary; #334 (CLI Go 1.25) rinviata (ecosistema golangci-lint non ancora pronto per go1.25).

### Fix

- **Migrazione a `rand` 0.9** (#333): in rand 0.9 `OsRng` diventa fallibile (`TryRngCore`), quindi `OsRng.fill_bytes()` non compilava più. Introdotto un helper centralizzato `riempi_random` (`util_random.rs`) e una nuova variante d'errore opaca `PapErrore::RngNonDisponibile`; tutti i 9 call site crittografici (salt del vault, generatori di ID) ora propagano l'errore con semantica **fail-closed** (un OS RNG non disponibile aborta in modo sicuro, mai un buffer non inizializzato). Il bulk import markdown isola il fallimento per-file nel report invece di abortire l'intero batch. Security review superata (nessun leak, salt invariato 16B piena entropia). Sblocca il Dependabot #331.

### Manutenzione

- **Rimossi i pin brotli temporanei** (#352): i pin di #306 (`brotli`/`brotli-decompressor`/`alloc-stdlib`) non servono più — l'upstream si è allineato (`brotli 8.0.4` risolve di nuovo su una sola `alloc-no-stdlib 2.0.4`). Il canary `dep-canary` li ha rilevati come rimovibili (e ormai dannosi, bloccavano la risoluzione delle altre dipendenze); `[build-dependencies]` ora pulito. Chiude le issue auto-generate dal canary #350/#351.

## v0.8.18 — Creazione cartelle + hardening build/CI + dipendenze (2026-06-14)

> 2 fix UI (#301, #307) + un grosso lavoro infrastrutturale di build/CI emerso durante il triage, più 19 aggiornamenti di dipendenze (2 di sicurezza).

### Fix

- **Impossibile creare nuove cartelle** (#301): il pulsante "+" accanto a CARTELLE nella sidebar era inerte — `Sidebar.svelte` passava `bottonAggiungi` a `NavGroup` ma non il callback `onAggiungi`, quindi il click chiamava `undefined()` (no-op in Svelte 5). Aggiunto un nuovo `NuovaCartellaModal` (invoca il comando backend esistente `folder_crea`), con `onAggiungiCartella` cablato in `Sidebar`/`Shell`, validazione nome allineata al backend (non vuoto, no "/", max 100) e logica estratta in `nuova-cartella-logic.ts` con test.
- **"+" inerte nella sezione TAG rimosso** (#307): i tag non si creano stand-alone (nascono assegnandoli durante la creazione/modifica di un prompt), quindi il "+" accanto a TAG era un'affordance morta → rimosso.

### Manutenzione / Sicurezza

- **Architettura CI stabilità+sicurezza** (#309): `Cargo.lock` ora **committato** + `cargo llvm-cov --locked` + toolchain pinnato (`rust-toolchain.toml`, 1.96.0) → build riproducibili, immuni alle pubblicazioni upstream (l'incidente brotli non può più rendere rosse le PR). Aggiunti **Dependabot** (5 ecosistemi, PR validate dalla corsia `--locked`) e un **canary** non-bloccante (`dep-canary.yml`) che testa le dipendenze più recenti e avvisa via issue sia quando qualcosa si rompe sia quando i pin brotli temporanei (#306) si possono rimuovere (#332). `cargo audit` ora audita il lock committato reale.
- **Aggiornamenti dipendenze** (19): tra cui **sicurezza** `golang.org/x/crypto` 0.51→0.53 e `golang-jwt/jwt` 5.2→5.3; major validati dalla corsia `--locked`: `rusqlite` 0.32→0.40, `zip` 2→4, `vite` 6→8 + `@sveltejs/vite-plugin-svelte` 5→7, `typescript` 5→6, `lucide-svelte` 0.460→1.0, `criterion` 0.5→0.8. Migrazioni `rand` 0.9 e `modernc.org/sqlite` 1.52 rinviate a issue dedicate (#333, #334) perché richiedono lavoro di codice.
- **Pin ecosistema brotli** (#306): `alloc-no-stdlib 3.0.0` rendeva incompatibile `brotli 8.0.x` (E0277 nel macro `implement_allocator!`). Pinnato il set ai pre-bump (`brotli=8.0.2`, `brotli-decompressor=5.0.1`, `alloc-stdlib=0.2.2`); ora retto dal lock committato, da rimuovere quando l'upstream si allinea.

## v0.8.17 — Espansione import nella command palette (2026-06-13)

> 1 issue (#299): completa su superficie palette il fix #293/#297 atterrato in v0.8.16.

### Fix

- **`{{import}}` non espanso dalla command palette** (#299): copiando un prompt con `{{import}}` dalla palette (Ctrl+Shift+P), i token restavano grezzi — `compilaECopia` usava la sola sostituzione regex `compila()` senza passare per il backend. Ora la palette invoca `prompt_compila_inline` per espandere gli import prima di copiare (stesso pattern di `CompilaModal`), con anteprima coerente. Logica estratta in un helper puro (`palette-espansione.ts`) con guard di sequenza monotòna che scarta risposte fuori-ordine al cambio rapido di prompt, attesa dell'espansione in corso prima della copia (Ctrl+Enter non copia mai il body grezzo), guard import preciso (`{{import "`) e gestione errore della clipboard senza swallow.

## v0.8.16 — Triage compila/import + demo globali + errori vault + updater (2026-06-13)

> Triage di 4 issue aperte su v0.8.15 (Windows 11): 4 fix, tutti su file disgiunti → quattro isole indipendenti risolte in parallelo (PR #294/#295/#296/#297). Nessuna feature.

### Fix

- **`{{import}}` non espanso nell'output del modale Compila** (#293): compilando un prompt con `{{import}}` il risultato finale non eseguiva l'import, anche se l'anteprima in hover mostrava correttamente il frammento. Il modale derivava segnaposti e output dal `body` **grezzo**; ora invoca il backend `prompt_compila_inline` (stesso percorso di `AnteprimaTab`) per espandere gli import prima di estrarre i segnaposti, ri-espande allo switch di variante con reset eager dello stato (niente frame con segnaposti stantii) e mostra un errore leggibile se l'espansione fallisce.
- **Segnaposti globali assenti dal vault demo** (#292): gli esempi importati con "importa prompt di esempio" non mostravano alcun caso di segnaposto globale valorizzato. Aggiunto un campo `global_placeholders` (retro-compatibile via `#[serde(default)]`) a `ExportV1`: l'import lo semina con UPSERT-on-skip (`ON CONFLICT DO NOTHING`) e il vault demo ora popola `autore/ruolo/azienda/email`, così l'utente li trova già valorizzati in Impostazioni → Segnaposti globali senza setup manuale. Completato anche il lato **export** (`export_pure_filter` interroga `GlobalPlaceholders` nel full-export; gli export per-cartella restano vuoti perché i globali sono workspace-wide), chiudendo il round-trip.
- **Messaggi di errore poco chiari nel cambio password vault** (#290): completa il fix #280. L'arm `Argon2` di `PapErrore` mostrava ancora "derivazione chiave fallita", opaco e non azionabile. Spezzato in due varianti semantiche — `MetadatiDanneggiati` (salt corrotto nei metadati → "ripristina da un backup") e `DerivazioneFallita` (parametri Argon2 invalidi → "errore interno, non dipende dalla password") — con i call site di `vault.rs` (`hex_a_bytes` vs `deriva_chiave`) ricablati alla variante corretta. Display opaco preservato (nessuna fuga di salt/chiavi).
- **`latest.json`: campo `notes` "signing pending" dopo la firma** (#291): dopo `sign-release.ps1` il campo `notes` di `latest.json` — mostrato dal dialog del Tauri Updater — manteneva il testo CI pre-firma ("release draft / binari NON firmati"), fuorviante su una release in realtà firmata e pubblicata. Lo script rigenerava `latest.json` patchando solo `signature`/`url`/`pub_date`; ora sovrascrive anche `notes` con il testo "published" già usato per il body della release, preservando l'output UTF-8 senza BOM e senza toccare la firma updater.

## v0.8.15 — Triage onboarding + tray + errori vault (2026-06-06)

> Triage di 6 issue aperte dal gate test (Windows 11, v0.8.14): 5 fix + 1 feature P0. Raggruppate per file condiviso — un cluster coordinato sull'onboarding (#283/#284/#281, stesso `OnboardingWizard.svelte`) e due isole indipendenti (#285 tray, #280 errori vault) in parallelo (PR #286/#287/#288); la feature P0 #282 in coda al cluster (PR #289).

### Fix

- **Menu contestuale del tray inerte a finestra chiusa** (#285): chiudendo la finestra principale, le voci del menu del tray (es. "nuovo prompt", "impostazioni") non facevano nulla — la finestra `libreria` veniva **distrutta** dalla chiusura, quindi `get_webview_window` restituiva `None` e `mostra_libreria()` era un no-op. Ora `WindowEvent::CloseRequested` sulla finestra `libreria` viene intercettato con `prevent_close()` + `hide()`, mantenendo la webview viva in background: tutte le azioni del tray restano operative dopo la chiusura.
- **Step "personale/team" rimosso dall'onboarding** (#283): la scelta del profilo nel primo step era UI morta (v1.0 è solo personale, `profilo` era comunque forzato a `personale`). Rimossa la card Team, il componente `ProfileCard` inutilizzato e le chiavi i18n morte; primo step collassato in una welcome-card.
- **Prompt di esempio dal vault demo educativo** (#284): "crea prompt esempio" nello step 3 ora importa il vault demo completo (`docs/demo/demo-vault.json`) via il comando esistente `vault_import_json` (modalità `skip`), invece del singolo prompt hardcoded; import non bloccante con log degli errori parziali.
- **"Salta tour" spiega le decisioni applicate** (#281): saltare il tour applicava silenziosamente dei default (profilo personale, hotkey `Ctrl+Shift+P`, nessun prompt di esempio). Ora un modale di conferma elenca questi default prima di procedere.
- **Messaggi di errore leggibili nel cambio password vault** (#280): gli arm `Argon2`/`Db`/`Io`/`Json` di `PapErrore` esponevano testo grezzo della libreria (offset, dettagli SQLite/OS) all'utente. Resi opachi con messaggi italiani comprensibili senza fuga di informazioni; allineati i catch UI (`erroreElimina`, `embErrore`, `globaliErrore`) con lo strip `^Error: ` già usato altrove.

### Feature

- **Avvio automatico con Windows nel tour di onboarding** (#282): aggiunto un toggle "Avvia con Windows" nel terzo step del wizard (OFF di default, nascosto in versione portable), in stile coerente con il box dei prompt di esempio ma con accento cromatico distinto. Riusa il plugin esistente `@tauri-apps/plugin-autostart`; non si attiva se si salta il tour; non bloccante in caso di errore.

## v0.8.14 — Fix gate test round 1 (2026-06-05)

> Correzioni dal primo giro di gate test su v0.8.13 (Windows 11): 8 issue, risolte in parallelo su file disgiunti (PR #276/#277/#278).

### Fix

- **UI congelata dopo creazione prompt** (#275): loop reattivo infinito in `EditorTab` — `prefsSnapshot` era una `$state` letta **e** riscritta nello stesso `$effect`, quindi dipendeva dalla propria scrittura → flush reattivo senza fine, interfaccia bloccata appena si selezionava un prompt (save disabilitato, tab inerti, persisteva a riavvio). Reso `prefsSnapshot` non-reattivo.
- **Errore spurio al primo avvio** (#268): race di startup — l'onboarding invocava i comandi vault prima che `.setup()` registrasse `VaultState`. Aggiunto probe `vault_aperto` con retry prima di montare l'onboarding.
- **Cambio password del vault falliva** (#272): mismatch dei nomi parametri nell'invoke (`vecchia/nuova` invece di `passwordVecchia/passwordNuova`). Il backend (re-key SQLCipher) era già corretto.
- **"Blocca vault" non faceva nulla** (#273): ora `vault_lock` emette `pap:vault-bloccato` e l'app rimonta la schermata di sblocco.
- **Manca "Elimina vault" in UI** (#274): aggiunta azione distruttiva in Impostazioni → Sicurezza con doppia conferma (digitare `ELIMINA`), che usa il comando backend `vault_elimina` esistente.
- **Prompt di esempio non creato** (#271): la preferenza `crea_prompt_esempio` era un flag morto; ora l'onboarding crea davvero il prompt di esempio via `prompt_crea`.
- **Tema light di default al primo avvio** (#269): il default era `auto` (seguiva il SO) → ora `light`.
- **Criteri password non esplicitati** (#270): aggiunti criteri visibili (min 8 caratteri) + checklist inline; "Continua" disabilitato finché non soddisfatti.

## v0.8.13 — Import/Export JSON nella GUI + avvio automatico (2026-06-05)

> I comandi backend `vault_import_json`/`vault_export_json` (export lossless completo del vault) erano registrati e testati ma irraggiungibili dall'interfaccia: in **Impostazioni → Dati** si poteva importare solo Markdown. Esposti entrambi nella GUI. Aggiunta inoltre l'opzione di avvio automatico al login.

### Feature

- **Avvio automatico al login + avvio nel tray** (#264): nuova sezione
  Impostazioni → **Sistema** con toggle "Avvia all'avvio del computer" (plugin
  ufficiale `tauri-plugin-autostart`: Windows registry Run per-utente — no
  admin —, macOS LaunchAgent, Linux `.desktop`). Quando attivo, al login l'app
  parte **ridotta nel tray** (lanciata con arg `--minimized` → finestra
  nascosta, icona nel tray). L'opzione è **esclusa nella versione portable**
  (il path dell'exe non è stabile): rilevata via marker `.portable` accanto
  all'eseguibile, aggiunto al pacchetto portable in `release.yml`.

### Portabilità ed export

- **Import/Export JSON esposti in Impostazioni → Dati** (#262): nuova card "Importa JSON" (file picker `.json` + selettore modalità conflitti `skip`/`overwrite`/`rename` via `seg-control` a11y + report nuovi/aggiornati/conflitti/errori) e card "Esporta Vault → JSON" (download del backup lossless: storico versioni, tag, cartelle, fork). Prima il JSON era raggiungibile solo via comando, mai dalla UI. Backend invariato (già coperto da test); estratto `nomeFileExport()` in `util/dati-export.ts` (riusato anche dall'export zip, +3 test) e helper locale `scaricaBlob()`; intro Dati aggiornata con link a guida Markdown e formato JSON.

## v0.8.12 — Audit sicurezza + export lossless + installer per-utente (2026-06-02)

> Esito di un audit di sicurezza (`/security-bounty-hunter` sul sync server Go) e di una code review Rust completa (`/rust-review` su tutta la codebase del client). Nessuna vulnerabilità critica/remota trovata; chiusi un controllo di autorizzazione mancante lato server e una serie di hardening/silent-failure lato client. 10 PR atomiche (#239-248), una per modulo (ogni file toccato una sola volta). Inoltre: completato il round-trip dell'export JSON (cartelle + varianti/fork), aggiunto un vault demo per gli screenshot, e rimosso l'installer MSI a favore del solo NSIS per-utente (no admin).

### Sicurezza

- **Server sync — autorizzazione PromptTags (CWE-639)** (#239): il loop `PromptTags` in `pushDelta` inseriva associazioni prompt-tag senza verificare che gli ID appartenessero al workspace del chiamante (a differenza dei loop Tags/Prompts). Un client autenticato poteva creare associazioni cross-workspace. Aggiunta validazione di ownership in transazione + test di regressione. Exploitabilità reale bassa (FK ON + ID a 32 bit casuali + nessun percorso di disclosure), ma controllo mancante che il codice intorno intendeva applicare.
- **Client — validazione `visibility` al trust boundary** (#241): `sync_applica_delta` ora valida `visibility ∈ {private, workspace}` sui record provenienti dal server (skip-with-log) invece di lasciar abortire l'intero delta sul CHECK del DB; existence-check `COUNT(*)` → `EXISTS` con errore DB propagato.
- **Client — `api_key` non esposta via Debug** (#242): rimosso `derive(Debug)` dalle struct provider (Anthropic/OpenAI/Gemini) e da `ProviderConfigItem`/`Input`; un futuro `{:?}`/log non compilerà più. (Nessun leak attivo: il comando frontend già azzera la chiave.)
- **Client — `preferenze.json` con permessi 0600 su Unix** (#248): il file contiene `sync_token` in chiaro; ristretti i permessi al solo owner (best-effort). TODO documentato: spostare i segreti nel keychain OS.
- **Client — cap anti-bomba import a tenuta** (#240): chiusi due bypass del limite `MAX_OUTPUT_BYTES` (1 MB) in `compila_ricorsivo` — il check ora avviene prima di accodare l'espansione del child e include la coda dopo l'ultimo import. Rilevante perché i body possono arrivare via team sync. + 2 test di regressione.

### Robustezza

- **Lock poison-tolerant su stato a lunga vita** (#244, #245): tutti i `Mutex::lock().unwrap()` di `VaultState` (11 site) e `EmbeddingsState` ora recuperano il guard anche su mutex avvelenato (`unwrap_or_else(into_inner)`). Un panic mentre si tiene il lock non crasha più a cascata ogni operazione successiva.
- **Transazione su promozione variante** (#247): i 3 `UPDATE` dello swap variante↔principale in `promuovi_pure` girano in `BEGIN/COMMIT` con `ROLLBACK` su errore (prima un errore a metà lasciava i prompt in stato corrotto).
- **Errori DB non più mascherati** (#247): le existence-check `query_row(...).unwrap_or(false/None)` in `rating`/`fork`/`cartelle` distinguono ora "riga assente" da un vero errore DB (propagato).
- **Errori di scrittura import non più silenziati** (#246): in `import_pure` gli errori su `PromptTags`/`PromptVersions` finiscono in `report.errori`; il rebuild FTS post-bulk-import logga l'errore; i due `unreachable!()` sui rami modalità-conflitto → `Err` esplicito.
- **`audit::registra` osservabile** (#247): il fallimento dell'INSERT di audit è loggato invece di scartato (firma invariata).
- **Guardia su input malformati** (#244): `hex_a_bytes` non panica più su stringa di lunghezza dispari; `version=N` in overflow `i64` dà un errore chiaro invece di mappare a `0`; `app_data_dir()` in setup ritorna errore invece di panicare l'avvio (#248); `remove_file` del DB orfano in `vault_crea` propaga l'errore (#244).

### Qualità

- **Pulizia clippy** (#243): `linting.rs` — `format!` inutile → `.to_string()`, `sort_by` → `sort_by_key(Reverse)`, `HashMap::with_capacity`, rimossa variabile a rami identici (bug di pluralizzazione dormiente). `EmbeddingsState` ora implementa `Default` (#245); rimosso campo morto `AnthropicUsage.input_tokens` (#242); `regression::esegui_pure_con_provider` (solo-test) marcata `#[cfg(test)]` (#248); fix di un doctest che falliva la compilazione (#246).

### Portabilità ed export

- **Round-trip cartelle nell'export JSON** (#185): l'export ora popola `folders[]` (ordinate per `path`, padre prima dei figli) e l'import le ricrea prima dei prompt risolvendo `parent_folder_id` (parent mancante → root); il prompt importato imposta `folder_id` (cartella assente → NULL). Prima le cartelle andavano perse nel round-trip, contraddicendo la garanzia "lossless" del formato.
- **Round-trip varianti e fork nell'export JSON** (#186): aggiunti 4 campi opzionali a `prompts[]` — `parent_prompt_id`, `is_variant`, `variant_label`, `fork_of_prompt_id`. Import a due passate: tutti i prompt prima, poi risoluzione dei FK self-referenziali (mappa id→id effettivo + fallback su prompt già nel vault; riferimento irrisolvibile → NULL). Additivo e retro-compatibile (`#[serde(default)]`, nessun bump `schemaVersion`). L'export è ora lossless tranne audit log e chiavi di sicurezza (esclusi per design).
- **Vault demo per screenshot** (#184): nuovo `docs/demo/demo-vault.json` (17 prompt — 1 variante + 1 fork —, 7 cartelle con nesting, 8 tag, 3 versioni storiche, import fra prompt) per popolare l'app prima di catturare gli screenshot del sito. Coperto dal test `import_export::test::demo_vault_importa_pulito`. Documentazione del formato aggiornata con cartelle e campi varianti/fork.

### Distribuzione

- **Rimosso l'installer MSI, solo NSIS per-utente + portable** (#254): la release Windows non produce più il bundle `.msi` (WiX installa per-machine in `Program Files` con UAC, contro la filosofia local-first single-user). Il job Windows di `release.yml` usa ora `--bundles nsis`: l'installer `…-setup.exe` resta per-utente (`installMode: currentUser`, `%LocalAppData%`, **nessun privilegio admin**) e il portable `.zip` è invariato. L'updater è preservato — con `createUpdaterArtifacts` riusa il bundle NSIS, quindi `latest.json` + `setup.exe.sig` sono generati regolarmente.

### Note

- Falso positivo confermato e **non** modificato: il "deadlock" embeddings segnalato in review — in `unload_se_idle` il guard di `last_used` è un temporary rilasciato prima di acquisire `inner`, i due lock non sono mai tenuti insieme.
- Deferiti consapevolmente (basso valore / alto churn su app local single-user cifrata): conversione `filter_map(|r| r.ok())` nei list-helper residui, N+1 bounded in `libreria::lista_pure`, split di funzioni lunghe.

## v0.8.11 — v1.0 M2-M8: quality gate finali + documentazione utente (2026-05-19)

> Release di chiusura della roadmap v1.0 "Personale". Sette milestone roadmap (M2-M8) consolidate in una singola release: a11y, recupero UI, sintassi import evoluta, editor doppia vista, markdown import/export, gate di coverage e documentazione utente completa.

### Feature

- **Sintassi `{{import}}` evoluta (M4)**: `version=N` per importare una versione specifica dal repository di versioni, `with k=v` per override dei segnaposti del prompt importato. Combinabile: `{{import "path" version=3 with tono=formale}}`. Intellisense CodeMirror sui titoli dei prompt durante la digitazione (#209-211).
- **Editor doppia vista Sorgente/Compilato (M5)**: split-view nell'editor con form valori e compilazione inline live via `prompt_compila_inline`. Pattern dual-source body consolidato (#213-214).
- **Markdown import/export (M6)**: parser front-matter YAML + walker ricorsivo di cartelle `.md`; export bulk vault/cartella → zip Deflated. Compatibile con Obsidian/Foam (#216-219).
- **Recupero UI Fase 4 (M3)**: backend `prompt_promuovi_variante` nuovo + ripristino feature UI sparite nel redesign v0.8 (#203-207).

### Qualità

- **A11y svelte-check con `--fail-on-warnings` (M2)**: 18 warning → 0; gate CI attivo (#197-202).
- **Coverage gap chiusi (M7)** — gate CI di tutti i target raggiunti (#221-226):
  - Rust client `apps/client/src-tauri/`: **74.14% → 80.24%** line, gate alzato 70 → 80.
  - TypeScript client `lib/*.ts`: **37.78% → 81.05%**, gate 70 attivato (`vitest --coverage`).
  - MCP server `lib/*.ts`: **0% → 100%** su funzioni pure estratte, gate 80 attivato.
  - Pattern consolidato: `_pure(&Connection)` / `_impl(&VaultState)` per refactor Tauri command verso unit-test diretto (10 moduli toccati).

### Documentazione utente (M8)

Nuovi documenti in `docs/utente/` (#228-232):

- `getting-started.md` — installazione cross-platform, onboarding 3-step, primo prompt e prima compilazione.
- `glossario-sintassi.md` — reference unificato: `{{nome}}`, `{{globale nome}}`, `{{import "path" version=N with k=v}}`, 11 codici linter LEN/PH/PII/STY/IMP.
- `scorciatoie-tastiera.md` — tabelle complete (global, shell, palette, modali, editor CodeMirror, autocomplete M4, tray) + correzione riferimenti errati a `Ctrl+N`/`Ctrl+S` (non esistono in v1.0; autosave 2s + bottone `+ Nuovo`).
- `troubleshooting.md` — FAQ: SmartScreen, Gatekeeper, AppImage/FUSE, password vault non recuperabile, hotkey su macOS/Linux Wayland, segnaposti malformati, import non risolti, sync, backup, debug log.
- `casi-uso/` con 7 ricette pronte all'uso: email-professionale, code-review, summarize-articolo, riscrittura-tono, brainstorm-idee, traduzione-tecnica, commit-message. Ogni ricetta include prompt completo, esempi di input/output, varianti, anti-pattern.
- `docs/utente/README.md` indice riorganizzato con sezione "Inizio rapido" per nuovi utenti.

### Stato roadmap v1.0

Con questa release, tutte le 8 milestone della roadmap "v1.0 Personale" (`docs/roadmap/v1.0-personale.md`) sono completate: M1 (signing + updater) ✅, M2 (a11y) ✅, M3 (recupero UI) ✅, M4 (import evoluta) ✅, M5 (editor doppia vista) ✅, M6 (markdown) ✅, M7 (coverage) ✅, M8 (docs) ✅.

### Numeri

- **~35 PR** mergiate (#197-#232 incl. doc/bump).
- **578/578** test Rust passati, **157/157** TS client, **21/21** MCP.
- Coverage gate finali: Rust **80%**, TS **70%**, MCP **80%**, svelte-check **0 warning**.

---

## v0.8.10 — v1.0 M1: Authenticode signing + Tauri Updater attivi (2026-05-16)

> Prima release pubblica con **codice firmato Authenticode** (Certum Code Signing Open Source) e **auto-update Tauri** funzionante. SmartScreen Windows mostra il publisher "Open Source Developer, Roberto Marchioro" invece di "Unknown publisher".

### Feature

- **Authenticode signing** su tutti i binari Windows (`Prompt a Porter.exe` portable, NSIS `setup.exe` per-user installer, MSI `.msi`). Catena cert: Open Source Developer Roberto Marchioro → Certum Code Signing 2021 CA → Certum Trusted Network CA 2 → Certum Trusted Network CA. Timestamp Certum (`http://time.certum.pl`) → la firma resta valida anche dopo la scadenza del cert (2027-05-15).
- **Tauri Updater** integrato (plugin `tauri-plugin-updater` v2) con verifica Ed25519 minisign su `latest.json` + ogni binario. Endpoint: GitHub Releases `latest/download/latest.json`. Policy: **check on-demand utente** (no auto-check al boot, no telemetria), disabilitabile da Impostazioni → Sviluppo → Aggiornamenti.
- **NSIS installer per-user** (`installMode: "currentUser"`) — installazione senza UAC, in `%LOCALAPPDATA%\Prompt a Porter\`.
- **Pipeline pre-signing locale** (script `scripts/sign-release.ps1`): CI produce asset unsigned in release draft, maintainer firma da workstation Windows con SimplySign Desktop logged-in + ri-firma Ed25519 + rigenera `latest.json`, poi promuove a Latest published. Vedi `docs/contribuire/release-signing-workflow.md`.

### Scoperte architetturali (cfr. ADR `authenticode-signing.md`)

- **SimplySign Cloud è GUI-only**: 4 iterazioni di test CI hanno confermato che non esiste un metodo headless documentato per il login (gli argomenti CLI suggeriti da fonti community datate non sono supportati in SimplySign Desktop 2026). Adottato approccio C — pre-signing locale, scartato in fase di ADR iniziale ma unica opzione praticabile oggi.
- **Tauri Updater + Authenticode interagiscono**: i `.sig` Ed25519 generati dalla CI sono calcolati sui binari unsigned; dopo `signtool` il contenuto cambia (~+10 KB di firma) e i `.sig` diventano stale, rompendo l'updater. Lo script `sign-release.ps1` rigenera Ed25519 + `latest.json` post-Authenticode.

### Documentazione nuova

- `docs/architettura/decisioni/authenticode-signing.md` — ADR completo (amended 2026-05-16 con scoperte test pipeline)
- `docs/contribuire/release-signing-workflow.md` — procedura step-by-step maintainer
- `docs/contribuire/setup-tauri-updater-keys.md` — generazione chiavi una tantum
- `docs/utente/auto-update.md` — guida utente finale + FAQ
- `scripts/setup-windows.ps1` — setup guidato workstation di signing (Win 10/11 IoT)
- `scripts/setup-ubuntu.sh` — setup guidato dev workstation Linux

### Numeri

- **15+ PR** mergiate per M1 (signing + updater + setup scripts + fix iterativi)
- 4 test tag (`v0.8.9-test*`) per validazione end-to-end pipeline (lasciati come draft pre-release per riferimento)
- Test backend invariati (416), copertura 74.14%

### Skip versions

`v0.8.9` saltata: il numero è stato consumato dai tag di test (`v0.8.9-test1` → `-test6`). Prossima versione "production" = `v0.8.10`.

### Closes

ADR `authenticode-signing.md`, milestone M1 v1.0 (Personale)

---

## v0.8.8 — Hotfix CATASTROFICO: editor input bloccato (2026-05-11)

> ⚠️ **v0.8.6 e v0.8.7 sono DIFETTOSE — non usare.** Aggiornare a v0.8.8.

### Fix critico

- **#170 editor input bloccato** (PR #175) — In v0.8.6/v0.8.7 era impossibile scrivere nel titolo o nel body editor: ogni keystroke veniva immediatamente cancellato. Root cause: la PR #168 (fix #167 data-loss) aveva introdotto in `DetailPane.svelte` un `$effect` su `promptId` che leggeva sincronamente le variabili reattive (`titolo`/`body`/`descrizione`/`dirty`/`dettaglio`) per snapshot. Svelte 5 traccia queste letture come dipendenze: ogni assegnazione (utente digita) ri-eseguiva l'effect → `caricaDettaglio` ricaricava dal DB sovrascrivendo l'input. Fix: `untrack()` da `svelte` per leggere le variabili di snapshot SENZA creare dipendenza reattiva. La sola vera dipendenza resta `promptId`. Comportamento del fix #167 mantenuto.

### Numeri

- **1 PR** mergiata in main (#175) + 1 PR di bump (questa)
- 126 vitest pass invariati
- 0 errori svelte-check
- Severity HOTFIX: v0.8.6 e v0.8.7 marcate come ⚠️ DIFETTOSE sulla release page GitHub

### Closes

#170

---

## v0.8.7 — Sezione Sviluppo + Debug log Telescope-like (2026-05-11)

> Nuova **sezione Impostazioni → Sviluppo** con funzionalità diagnostica "Debug log": logger strutturato su file con rotazione, toggle ON/OFF runtime, viewer in-app con filtri, e export ZIP per allegare a issue GitHub. Architettura non reinventa la ruota: usa `tauri-plugin-log` ufficiale come backbone.

### Feature

- **Sezione Sviluppo** in `ImpostazioniModal` con icona `FlaskConical`. Card "Debug log" con:
  - Toggle ON/OFF (preferenza `debug_log_abilitato`, livello DEBUG/WARN, runtime via cmd `debug_log_imposta_livello` — no riavvio richiesto)
  - Info path cartella + lista file rotati con size/mtime
  - Bottoni **Apri cartella** (xdg-open/open/explorer), **Esporta ZIP per issue** (metadata.txt + tutti i `pap.log*`), **Pulisci log**
  - **Viewer tail in-app** (`LogViewer.svelte`): auto-refresh 2s, filtri livello (TRACE/DEBUG/INFO/WARN/ERROR), regex case-insensitive, highlight colori, bottoni Pause/Refresh/Clear

### Backend

- Dep `tauri-plugin-log = "2"` (ufficiale Tauri team, MIT/Apache-2) per file rotation + JS bridge
- Init plugin in `lib.rs::run` con targets `LogDir + Stdout + Webview`, max file size 5MB, `RotationStrategy::KeepAll`
- Helper `carica_debug_log_abilitato` + `.setup` applica `log::set_max_level` da preferenza
- Nuovo modulo `debug_log.rs` con 5 cmd Tauri: `_info`, `_apri_cartella`, `_pulisci`, `_esporta_zip`, `_leggi(n_righe)` + parser format tauri-plugin-log
- 9 unit test (parser, raccogli file, format ISO)
- Frontend `main.ts`: `attachConsole()` pipe `console.*` → file backend

### Path file log

- Linux: `~/.local/share/com.pap.app/logs/pap.log`
- Windows: `%APPDATA%\com.pap.app\logs\pap.log`
- macOS: `~/Library/Logs/com.pap.app/pap.log`

### Numeri

- **3 PR** mergiate in main (#171 backbone, #172 UI, #173 viewer) + 1 PR di bump (questa)
- 126 vitest pass, 9 nuovi unit test backend (441 totali)
- 0 errori svelte-check
- ~1370 LOC totali (~700 Svelte UI, ~430 Rust backend, ~280 Svelte component)
- Zero codice di file rotation/management custom (delegato a `tauri-plugin-log`)

---

## v0.8.6 — Fix data-loss su switch prompt + hardening sicurezza (2026-05-11)

> Patch urgente per **#167** (data-loss catastrofico su switch prompt) + chiusura audit settimanale fallita (#164, #166).

### Fix critico

- **#167 data-loss su switch prompt via meta-link** (PR #168) — sequenza riproducibile: aperto prompt A, click meta-link a B, click su A nella lista → A veniva sovrascritto con body di B. Root cause: 2 bug interagenti.
  - `EditorTab`: dispatch CodeMirror programmatico per sync body al cambio `promptId` triggava `docChanged=true` → `dirty=true` fantasma in DetailPane senza input utente reale. Fix: flag `ignoraProssimoCambio` blocca propagazione su update programmatico.
  - `DetailPane.salva()`: chiudeva su variabili reattive (`promptId`/`body`/`titolo`/`dettaglio`). `$effect` su cambio promptId chiamava `salvaManuale()` prima che `caricaDettaglio` aggiornasse le reattive → `invoke prompt_aggiorna` con `id=NUOVO` e `body=VECCHIO`. Fix: nuova `salvaConId(args...)` con parametri espliciti, `$effect` cattura snapshot sincrono e ordina `salvaConId(precedente) → caricaDettaglio(nuovo)` in closure async.

### Hardening sicurezza

- **CI security-audit verde** (PR #164, #166) — bump Go 1.25.10 (fix GO-2026-4971 net.Listen panic con NUL byte), `chi/v5` v5.2.5 (fix GO-2026-4316 open redirect), `golang.org/x/crypto` v0.51.0 (4 CVE in ssh/agent). Rename module path `apps/server` da `anthropics/...` a `robertomarchioro/...`. Issue tracking #165 chiusa.

### Numeri

- **3 PR** mergiate in main (#164, #166, #168) + 1 PR di bump (questa)
- 126 vitest pass, 0 errori svelte-check
- Run security-audit dispatch dal branch fix: 4/4 job verdi

### Closes

#164 #166 #167

---

## v0.8.5 — Editor UX + tray fix + segnaposti globali (2026-05-10)

> Sprint patch su v0.8.4 con 3 PR: editor "Salva manuale" + autosave senza snapshot, tray icon singola Win + modelli AI consistenti, e nuova feature **segnaposti globali** (issue #159).

### Feature

- **#159 segnaposti globali** (PR #162) — sintassi `{{globale nome}}` per placeholder riutilizzabili tra prompt diversi con valore di default editabile. Backend: V015 migration `GlobalPlaceholders(Name PK, Value, UpdatedAt)` + 3 cmd Tauri (`globale_placeholder_lista`/`aggiorna(UPSERT)`/`elimina`). Frontend: regex parser estesa (`/\{\{\s*(globale\s+)?(\w+)\s*\}\}/g`), `compila`/`contaCompilati` con 3° arg `valoriGlobali`, `CompilaModal` pre-fill dei globali con auto-UPSERT al copy, nuova sub-sezione "Segnaposti globali" in Impostazioni → Avanzate (CRUD UI), bottone Globe in MarkdownToolbar.

### Fix

- **#156 + #158 editor UX** (PR #160) — `DetailPane` ora separa "Salva manuale" (con snapshot versione, default) da "Salva bozza"/autosave (senza incremento `Version`). Bottoni Save/Trash nell'header, `dirty` state tracking, `onBeforeUnload` warning, snapshot automatico al cambio prompt. Backend `editor::aggiorna_prompt` accetta nuovo flag `crea_snapshot: bool` con SQL `Version = CASE WHEN ?8 THEN Version + 1 ELSE Version END`.
- **#144 tray icon doppia** (PR #161) — root cause finale: `app.trayIcon` in `tauri.conf.json` auto-creava una TrayIcon **in aggiunta** a quella creata manualmente da `TrayIconBuilder` in `lib.rs`. Rimosso il blocco `app.trayIcon` dalla config (single-instance plugin di v0.8.3 non bastava perché le 2 icone erano nello stesso processo).
- **#157 modelli AI inconsistenti** (PR #161) — `Sidebar.svelte` e `RightRail.svelte` hardcodavano sotto-insiemi diversi della lista modelli. Entrambi ora iterano `MODELLI_TARGET` (constante condivisa) garantendo lista identica ovunque.

### Numeri

- **3 PR** mergiate in main (#160, #161, #162) + 1 PR di bump (questa)
- **126 vitest pass** (di cui 34 in `template.test.ts`, +19 nuovi per globali)
- **3 nuovi unit test backend** in `segnaposti_globali` (3/3 verdi)
- **0 errors** svelte-check (3742 files)
- 1 nuova migration `V015__segnaposti_globali.sql` (totale 15)

### Closes

#144 #156 #157 #158 #159

---

## v0.8.4 — Retry release v0.8.3 (fix CI workflow) (2026-05-10)

> **Stesso codice di v0.8.3** (i 7 bugfix Win11 elencati sotto). Il tag v0.8.3 era stato pushato ma `release.yml` aveva fallito (run 25626291738) a causa di un'incompatibilità tra `--no-bundle` (introdotto in PR #147) e `tauri-action` (che cerca artifact bundle MSI/NSIS). Il fix workflow è in PR #154; v0.8.4 ri-trigga la pipeline release con `args: ""` (bundle attivi).

### Cambia rispetto a v0.8.3

- **release.yml**: rimosso `--no-bundle` da `windows-latest` matrix (PR #154). Ora la release pubblica 5 asset Windows: `Prompt-a-Porter_0.8.4_x64_en-US.msi` + `.sig` + `Prompt-a-Porter_0.8.4_x64-setup.exe` + `.sig` + `Prompt-a-Porter-portable-windows-x64-v0.8.4.zip`. Solo il portable .zip è documentato nel release body — gli installer MSI/NSIS sono "bonus" non documentati ma utilizzabili.

I 7 bugfix Win11 di v0.8.3 (PR #148-#152) sono inclusi senza modifiche. Vedi entry v0.8.3 sotto per il dettaglio.

---

## v0.8.3 — Bugfix Win11 multi-issue (2026-05-10)

> Patch su v0.8.2 per 7 issue Win11 segnalate dopo la release portable. Risolte in **5 PR distinte** con focus sulle cause root, non sui sintomi. Schema DB invariato, no breaking change utente. Backend cambia solo aggiungendo `tauri-plugin-single-instance` e un campo `body_preview` al payload `PromptCard`.

### Fix

- **#140 + #141 density UI** (PR #148) — i 3 chip label "Compatta / Comoda / Anteprima" occupavano ~210 px orizzontali sulla colonna stretta (320 px). Sostituiti con 3 bottoni icon-only quadrati (Rows3 / Rows2 / LayoutList lucide). Inoltre la modalità "Anteprima" non funzionava: il flag `abilitata: false` era un placeholder F3 PR-B mai cancellato, e il backend `PromptCard` non includeva il body. Aggiunto `body_preview: String` al payload (SUBSTR truncato a 800 char server-side, max ~80 KB extra per 100 card).
- **#142 sizing barre** (PR #149) — `--titlebar-h` e `--statusbar-h` erano referenziati in 3 punti (Shell.svelte, TitleBar.svelte, StatusBar.svelte) ma **mai definiti** in `tokens.css`. Senza `var(name, default)` la regola `height` collassava → barre prendevano altezza naturale del contenuto. Aggiunti i 2 token con i valori esatti del prototipo (`36px` / `28px`).
- **#143 vault startup error** (PR #151) — `vault_unlock` lanciava `VaultGiaAperto` ("Il vault è già aperto") se la connessione era già cached in memoria backend, e Onboarding mostrava errore bloccante. Helper `isErroreVaultGiaAperto(e)` riconosce il messaggio e procede a `oncompletato()` (no-op success): per l'utente "vault già aperto" = "sbloccato".
- **#144 + #146 tray Windows** (PR #152) — installato `tauri-plugin-single-instance v2.4.2` come primo plugin del Builder: la seconda istanza al lancio focalizza la finestra esistente e termina (no più doppia tray icon). Inoltre `on_menu_event` per "nuovo_prompt" e "impostazioni" ora dopo show+focus emette event Tauri (`tray:nuovo-prompt`, `tray:apri-impostazioni`) verso il webview; Shell.svelte registra listener via `@tauri-apps/api/event` e li traduce in `apriModale({tipo:"impostazioni"})` o `dispatch CustomEvent("pap:nuovo-prompt")`. ListPane ascolta quest'ultimo e chiama `creaNuovoPrompt`.
- **#145 "+ Nuovo" prompt creation** (PR #150) — bottone era cabled a placeholder `console.log("F8 modale crea prompt")`. Funzione `creaNuovoPrompt()` async che invoca `prompt_crea` (cmd backend esistente) con dati minimi default (titolo "Nuovo prompt", body vuoto, visibilità "private", folder = cartella corrente filtrata se ≠ "__nessuna__"); dispatch `pap:lista-mutata` per refresh + `onSelezionaPrompt(id)` per aprire DetailPane in editing immediato.

### Numeri

- **5 PR** mergiate in main (#148, #149, #150, #151, #152) + 1 PR di bump (questa)
- **113 vitest pass** invariati (no nuovi test richiesti per i fix)
- **0 errors** svelte-check (3742 files)
- `cargo check` verde con nuova dep `tauri-plugin-single-instance v2.4.2`
- 1 nuova dep Cargo (~150 KB binari ulteriori, trascurabile vs ~30 MB Win portable)

### Closes

#140 #141 #142 #143 #144 #145 #146

---

## v0.8.2 — Layout fix completo (CSS grid come prototipo) (2026-05-10)

> Patch su v0.8.1 per issue #137 (layout ancora sbagliato dopo i fix v0.8.1). Refactor totale di `Shell.svelte` da `paneforge` percentuali a **CSS grid puro** come da prototipo originale (`docs/architettura/redesign/prototype/redesign.css`). Risolve 5 sintomi con una sola correzione architetturale. Schema DB invariato, no breaking change utente.

### Fix

- **#137 layout grid prototipo** — il fix v0.8.1 (#132) di `html/body/#app` width/height non bastava: `.shell-root` continuava a non stretchare le barre e `paneforge` percentuali (20%/26%) ignoravano le proporzioni del prototipo (248px/320px fissi). Refactor completo:
  - `.shell-root` ora ha `width: 100vw + height: 100vh + overflow: hidden` esplicito → barre full-width su massimizzazione.
  - `.shell-body` usa CSS grid `grid-template-columns: var(--col-sidebar, 248px) 1px var(--col-list, 320px) 1px minmax(0, 1fr)` — stesso pattern del prototipo originale.
  - Quando ListPane è collapsed, lo slot resta **visibile a 36px con un bottone `>>` (`.list-restore`) per riaprirlo** invece di sparire del tutto.
  - Icona collapse cambiata da `>>` a `<<` (semantica corretta: collassa verso sinistra, non espande).
  - Drag handler manuali via `pointermove`/`pointerup`: mouse a destra ⇒ pane sinistro cresce (paneforge era confuso da `collapsedSize=0` e dava drag invertito).
- **Nuovo store `lib/stores/shell-layout.ts`** — persistenza `{colSidebar, colList}` in `localStorage["pap.shell.layout"]`, default 248/320, clamp MIN/MAX (sidebar 200-480, list 240-560). Pattern identico a `sidebar-collapsed.ts` e `densita.ts`.

### Numeri

- 1 PR (#138) merge squash, 1 commit di bump (#139)
- 113 vitest pass invariati
- 0 errors svelte-check (3742 files, +1 store)
- Bundle: app `index.js` 68.7 kB gzip (+1 kB vs v0.8.1, drag handler manuale)
- Closes #137

### Note tecniche

- `paneforge` resta installata come dep ma non più importata (tree-shake la esclude). Cleanup `package.json` deferito a PR separata per non mischiare scope.
- `listCollapsed` è **in-memory only** (non persistito): alla riapertura app la lista riparte espansa, come da prototipo. Le larghezze `colSidebar`/`colList` invece persistono.

---

## v0.8.1 — Bugfix patch redesign UI (2026-05-09)

> Patch immediata su v0.8.0 per 3 bug post-rilascio segnalati in issue. Nessun cambiamento funzionale, solo fix di rendering layout, controllo collassa colonna lista, e display shortcut OS-aware.

### Fix

- **#132 layout root sizing** — TitleBar e StatusBar non si ridimensionavano correttamente su massimizzazione finestra Win11 (l'utente vedeva le barre tronche rispetto al main grid). Aggiunto `html, body, #app { width: 100%; height: 100% }` in `app.css`: `.shell-root` (height 100vh) ora ha parent stretch corretto e tutti i grid items (TitleBar / shell-body / StatusBar) si stretchano alla piena width.
- **#133 ListPane collapse non funzionante** — bottone `>>` in ListPane chiamava un placeholder `console.log`. Ora `Shell.svelte` espone `listPaneRef` con API paneforge (`collapse / expand / isCollapsed / resize`), `<Pane>` ListPane ha `collapsible` + `collapsedSize={0}`. Riapertura via drag PaneResizer adiacente.
- **#134 shortcut display OS-aware** — i glifi macOS-only (⌘ ⌃ ⇧ ↵) erano hardcoded nei `title` e `<kbd>` di TitleBar/StatusBar/PaletteModal/CompilaModal, visibili anche su Windows/Linux. Nuova utility `lib/util/shortcut.ts` con `fmtShortcut(combo)` che rileva piattaforma da `navigator.platform` e ritorna stringa formattata (mac: `⌘K`, `⌃⇧P`, `⌃↵`; win/linux: `Ctrl+K`, `Ctrl+Shift+P`, `Ctrl+Enter`). Frecce ↑↓←→ ed Esc restano universali.

### Numeri

- 1 PR (#135) merge squash, 3 commit (1 per issue)
- **113 vitest pass** (era 98 in v0.8.0, +15 nuovi test su `fmtShortcut` con mock `navigator.platform`)
- 0 errors svelte-check (3741 files)
- Closes #132 #133 #134

---

## v0.8.0 — Redesign UI completo (2026-05-09)

> **Fasi F8-F11 chiuse, 17 sub-PR mergiate**, redesign v0.8 completo. Nuova Shell 3-pannelli + 5 modali primitive-driven + Onboarding consolidato + a11y WCAG 2.1 AA. Net **−7 249 righe codice** vs v0.7.0 nonostante 6 superfici nuove. Schema DB invariato, no breaking change utente.

### Highlights

- **Nuova Shell 3-pannelli + 5 modali** (F8) — Sidebar / ListPane / DetailPane via `paneforge` resizer; modali Compila / Insight / Regressioni / Impostazioni / Palette tutte basate su una primitive `Modale.svelte` riusabile (backdrop scrim + ESC + click-outside + body-scroll-lock + focus trap manuale). Store globale `modale.svelte.ts` discriminated union per stato singleton.
- **Routing semplificato a 2 stati** (F9) — `App.svelte` riscritta: `Onboarding` (caricamento / setup wizard / sblocco vault cifrato) → `Shell`. Default UI è ora la nuova Shell, non più `Libreria`. Cancellate `Libreria.svelte` (2418 righe) + 4 superfici `Auth*` + `DemoComponenti` + 8 superfici legacy orfane (CompilatorePrompt / ConfrontoPrompt / CronologiaPrompt / EditorPrompt / Impostazioni / Insight / Regressioni / ConflittoSync) — totale **−10 749 righe legacy**.
- **WCAG 2.1 AA + 2.3.3** (F10) — focus indicator unificato `:focus-visible` con `--focus-ring` token, focus trap manuale in Modale (Tab/Shift+Tab cycling + return-to-trigger), aria-label su tutti gli icon-only button, contrast tema chiaro 4.5:1+ (`--text-muted` 0.48→0.42, `--accent-team` 0.55→0.48 nei 3 toni), reduced-motion override globale W3C C39 pattern.
- **⌘K Palette globale** + **⌘, Impostazioni** (F8 PR-D1/E) — shortcut globali registrati in Shell. Palette interna sostituisce la window separata legacy (mantenuta per hotkey OS-level). Filtri avanzati slider hybrid alpha persistiti in localStorage.
- **Bundle vendor chunks** (F11 PR-C) — `vite.config.ts` `manualChunks` splitta `codemirror` (185 kB gzip) / `lucide-svelte` (23 kB) / `diff2html` (12 kB) come chunk vendor stabili. App update ora re-scarica solo `index.js` (67.60 kB gzip) invece del monolite (288 kB gzip).
- **Token medi (V014)** in InsightModal — proxy char-count Body / 4 ≈ token cl100k come 7° KPI in Panoramica.

### Numeri

- **17 sub-PR** mergiate F8-F11 (#113-#129)
- **~10 749 righe** legacy cancellate (Libreria + Auth* + Demo + 8 superfici orfane)
- **~3 500 righe** nuove (Shell + 5 modali + Onboarding + Modale primitive + store + tokens)
- **Net: −7 249 righe codice**
- **6 modali nuove** (Compila / Insight / Regressioni / Impostazioni / Palette + primitive)
- **98 vitest pass** (era 88 in v0.7.0, +10 sidebar-collapsed)
- **Bundle gzip total: ~320 kB** (on-target ≤ +100 kB delta vs v0.7.0)
  - `index.js` app: **67.60 kB** (era 287.59 kB pre-split)
  - `codemirror.js`: 184.93 kB (vendor cache)
  - `icons.js`: 23.00 kB (vendor cache)
  - `diff.js`: 12.21 kB (vendor cache)
  - `index.css`: 32.69 kB
- **WCAG 2.1 AA** (contrast text ≥ 4.5:1, UI ≥ 3:1) + **2.3.3** (Animation from Interactions) raggiunti

### Documentazione aggiornata

- `docs/roadmap/redesign-v08/blueprint-F8.md` — primitive Modale + 5 sub-PR modali
- `docs/roadmap/redesign-v08/blueprint-F9.md` — routing/cleanup + Onboarding consolidato
- `docs/roadmap/redesign-v08/blueprint-F10.md` — a11y baseline + keyboard nav + tema chiaro contrast + reduced-motion
- `docs/roadmap/redesign-v08/blueprint-F11.md` — cleanup finale + test + bundle + perf

### Out of scope (rinviato)

- **Profiling Chrome DevTools manuale** drag-resize 60fps + first-paint DetailPane ≤ 300ms — ottimizzazioni preventive applicate (CSS containment + active feedback resizer); profilo dedicato richiede sessione browser interattiva
- **Setup `vitest-plugin-svelte`** per testare runes Svelte 5 + render() su Modale/Onboarding — richiede dep ~30KB, deferito post-release
- **DELETE `OnboardingWizard.svelte`** (assorbito da `Onboarding.svelte` come step "setup") + **DELETE `CommandPalette.svelte`** (window legacy per hotkey OS-level) — refactor architetturale post-v0.8.0
- **E2E test Playwright** + **screen reader smoke** (NVDA/VoiceOver) — manuale, suite non esistente
- **Workspace switcher login/logout funzionale** (placeholder F2 mantenuto)

Tutti i punti deferiti tracciati in [`docs/roadmap/rinvii.md`](docs/roadmap/rinvii.md).

---

## v0.7.0 — Refactor coverage + sprint quick wins import/cartelle (2026-05-08)

> **Sprint v0.7.0 chiuso 6/6 step.** Mix di hardening (refactor `import_export.rs` per testabilità, coverage push 71→74%, gate CI 65→70) e quick wins su flussi di cartelle, import componibili, target model custom. Schema DB invariato, no breaking change.

### Highlights

- **Coverage push 71→74% + gate CI 65→70** — refactor `import_export.rs` estrae `export_pure(conn)` e `import_pure(conn, &ExportV1, modalita)` come helper testabili senza Tauri State. `import_export.rs` 28.95% → 78.87% (+49.92pt). +19 test (10 import_export + 9 embeddings edge case).
- **Esporta singola cartella** — bottone ⬇ nel sb-folder-actions della sidebar Libreria. Filtra Prompts via `Folders.Path` LIKE prefix per il sotto-albero. Comando `vault_export_folder_json(folder_id)`. Folders nel payload restano `Vec::new()` (roundtrip → v0.8).
- **Custom free-text target model** — `<Select>` dei 9 preset sostituito con `<input list>` + `<datalist>` HTML5 nativo. Modelli custom (`claude-opus-5`, `gpt-6`, locali) accettati. Backend `Prompts.TargetModel` invariato.
- **Hover preview import + Ctrl+click navigazione** — i token `{{import "..."}}` nell'editor hanno highlight + tooltip nativo CodeMirror (titolo + snippet body 240 char) + Ctrl/Cmd+click per aprire il prompt target. Nuovo modulo `lib/codemirror/import-tokens.ts` + comando `prompt_resolve_import_preview(path)`.
- **Cross-prompt linting (IMP004)** — nuova regola Info-level che mostra "Questo prompt è importato da N altri" usando `PromptImports` come grafo inverso. Skip se prompt non salvato.
- **Markdown export con YAML front-matter** — bottone "Esporta MD" nel detail pane. Front-matter compatibile Jekyll/Hugo include `title`, `description?`, `target_model?`, `visibility`, `version`, `created_at`, `updated_at`, **`imports: [...]`** parsati dal body (riproducibilità).

### Numeri

- **416 unit test backend** (era 382 a inizio sprint, +34 nuovi: 19 Step 1, +5 Step 2, +10 Step 4 vitest, +4 Step 5, +6 Step 6)
- **17 vitest frontend** (era 7, +10 nuovi su import-tokens parser)
- **Coverage globale 74.14% line / 77.69% function** (era 71.02%/75.61%)
- **CI gate alzato da 65% a 70%** (margine +4pt)
- 6 PR mergiate (#89-#94), tutte con CI verde su `lint-and-test` + `rust-test`

### Documentazione aggiornata

- `docs/operativo/coverage.md` — nuovo snapshot 74.14%, target ridefinito a 78% globale entro v0.8
- `docs/roadmap/rinvii.md` — 6 item Fase 3 atterrati: Esporta cartella, Custom target model, Hover preview import, Ctrl+click navigazione, Cross-prompt linting, Markdown export con front-matter
- `docs/operativo/release-signing-macos.md` — runbook Apple Developer notarization (creato pre-sprint, attesa enrollment KYC)

### Out of scope (rinviato)

- **`embeddings.rs` 41% → 70%** — refactor con HTTP mock per logica di download, target v0.8 (sblocca coverage 78% globale)
- **`embeddings_backfill.rs` 10% → 50%** — dipende da Step embeddings refactor
- **Roundtrip cartelle export/import** (popolare `folders` nel payload + ricreare al target con conflict resolution) — scope v0.8
- **Filtro Libreria sidebar per modelli custom** — query `DISTINCT TargetModel` dal DB invece di iterare i preset
- **UI declutter generale** — sessione dedicata anticipata dall'utente (post-v0.7)
- **Promozione variante a principale** (swap main↔variant) — rivedere col declutter UI
- **CLI `pap test`** + **MCP `pap_test_prompt`** — Fase 5 con MCP HTTP/SSE
- **Signing Authenticode Windows** + **Apple notarization macOS** — gate amministrativo, runbook esistente

Tutti i punti deferiti tracciati in [`docs/roadmap/rinvii.md`](docs/roadmap/rinvii.md).

---

## v0.6.0 — Hardening + secondo sprint quick wins (2026-05-07)

> **Sprint v0.6.0 chiuso 6/6 step.** Mix di hardening (coverage push, riload Session, gate CI) e quick wins UX dai rinvii Fase 3/4 (inline marker linter, statistiche prompt più importati + lint health, vista Confronto varianti, configurazione per-categoria linter). Schema DB invariato.

### Highlights

- **Coverage push 60→65 gate** — alzato il floor CI da 60% a 65% line coverage; coverage globale **71.02%** post-step. Aggiunti 17 unit test edge case su `vault.rs` (43.50% → 50.44%), `audit.rs` (51.89%) e `libreria.rs` (59.28%).
- **Riload automatico Session post idle-unload** — risolve il limite Fase 3 Step 10: dopo idle-unload (default 5min) la ricerca semantica non degrada più a FTS-only. Nuova `assicura_session_caricata(rt, vault)` chiamata da `cerca_semantica` prima di `compute_embedding_opt`. Refactor `init_session_pure` idempotente.
- **Inline marker CodeMirror sul linter** — gli issue PH/PII/IMP/STY/LEN ora compaiono inline nel body con underline wavy colorato per severità + tooltip nativo `code: messaggio`. Nuovo `lib/codemirror/lint-markers.ts` con `StateField<DecorationSet>` + `setLintIssues` effect.
- **Statistiche "Prompt più importati" + "Lint health %"** — vista Insight estesa con 2 nuove metriche: top 10 prompt importati da altri (grafo inverso `PromptImports`) + percentuale prompt senza issue + breakdown top 5 categorie. Tutto client-side, no dati escono.
- **Vista "Confronto varianti" multicolonna** — bottone "Confronta tutte" nella riga delle pillole varianti del detail pane: apre `ConfrontoPrompt` (Step 4 Fase 4) preselezionando principale + tutte le varianti. Riuso completo del componente esistente.
- **Configurazione per-categoria linter** — nuova sezione **Impostazioni → Linter** ✏️ con 5 toggle (LEN/PH/PII/STY/IMP), persistenza in `localStorage`. Backend `prompt_lint` accetta `categorie_disabilitate: Option<Vec<String>>` e filtra a posteriori.

### Numeri

- **382 unit test backend** (era 351 a inizio sprint, +31 nuovi: 17 Step 1 + 3 Step 2 + 7 Step 4 + 4 Step 6)
- **7 nuovi vitest frontend** (Step 3 lint-markers)
- **Coverage globale 71.02% line / 75.61% function** (era 70.27%/75.05%)
- **CI gate alzato da 60% a 65%** line coverage
- 0 svelte-check errors
- 6 PR mergiate (#81-#86), tutte con CI verde su `lint-and-test` + `rust-test`

### Documentazione aggiornata

- `docs/operativo/coverage.md` — nuovo snapshot, target ridefinito a 75% globale entro v0.7
- `docs/roadmap/rinvii.md` — 4 item Fase 3 atterrati (Riload Session, Inline marker, Stats import+lint health, Linter per-categoria) + 1 item Fase 4 atterrato (Confronto varianti multicolonna)

### Out of scope (rinviato)

- **`embeddings.rs` / `import_export.rs`** sotto 50% coverage — refactor con HTTP mock + scenari round-trip JSON/CSV, target v0.7
- **Promozione variante a principale** (swap main ↔ variant) — nessuna domanda forte, in attesa
- **CLI `pap test`** + **MCP `pap_test_prompt`** — Fase 5 con MCP HTTP/SSE
- **Custom free-text target model** — quick win futuro
- **Esporta singola cartella** — quick win futuro
- **Editor doppia vista Sorgente/Compilato integrata** — quick win futuro
- **Hover preview import** + **Ctrl+click navigazione** — quick win futuro
- **Cross-prompt linting** (chi importa X) — quick win futuro
- **Markdown export con front-matter imports** — quick win futuro
- **Signing Authenticode Windows** — decisione costo aperta

Tutti i punti deferiti tracciati in [`docs/roadmap/rinvii.md`](docs/roadmap/rinvii.md).

---

## v0.5.0 — Quick wins UX + 5° provider AI (2026-05-07)

> **Sprint v0.5.0 chiuso 6/6 step.** Polish UX su feature di Fase 4 (varianti, rating, golden, sort) e completamento del set provider AI con Google Gemini. Schema DB invariato, nessun breaking change.

### Highlights

- **Pannello Provider AI in Impostazioni** — sezione dedicata 🤖 con card per ognuno dei 5 provider supportati (Anthropic, OpenAI, OpenAI-compat, Ollama, Gemini). Form modale con API key write-only (placeholder "Lascia vuoto per non modificare"), base URL, modello default, switch abilitato. Sblocca utenti che dovevano configurare provider via SQL diretto.
- **Bottone "+ Variante" nell'Editor** — crea varianti A/B direttamente dall'editor del prompt corrente, senza dover tornare alla Libreria. Auto-naviga al detail pane della nuova variante.
- **Modale "Aggiungi nota" su rating 👎/😐** — il campo `Note` (V013, già nello schema) ora viene popolato. 👍 salva subito senza friction; per voti negativo/neutro si apre una modale opzionale con textarea (max 500 caratteri).
- **"Esegui tutti i golden" batch** — bottone "Esegui tutti (N)" nel pannello Test esegue tutti i golden in sequenza con progress inline `Esecuzione X/Y…` e summary finale colorato `✓ N passed · ✗ M failed · ⚠ K errore`.
- **Sort "Migliori" by rating medio** — nuovo ordinamento nel dropdown della Libreria. Ordina per `AVG(Rating)` ultimi 90 giorni; prompt senza rating in fondo (COALESCE -2). Tie-breaker `UseCount` + `UpdatedAt`.
- **Provider Google Gemini** — 5° e ultimo provider pianificato per Fase 4. Endpoint `/v1beta/models/{model}:generateContent`, auth via header `x-goog-api-key`, parser concatena `candidates[0].content.parts[*].text`, tokens da `candidatesTokenCount`. Modelli supportati: `gemini-2.5-flash`, `gemini-2.5-pro`.

### Numeri

- 351 unit test backend (era 339 post-v0.4.0, +12 nuovi: 12 su Gemini, 2 su libreria sort qualita)
- 6 PR mergiate (#74-#79), tutte con CI verde su lint-and-test + rust-test
- 0 breaking change su schema DB (V013 invariato, nessuna nuova migrazione)
- 0 svelte-check errors

### Documentazione aggiornata

- `docs/utente/regression-testing.md` § Setup provider include riga Google (Gemini); § Limiti noti marcati ✅ atterrati: UI Provider Config, batch golden, Gemini
- `docs/utente/rating-prompt.md` § Limiti noti marcati ✅ atterrati: modale nota, sort qualità

### Out of scope (rinviato)

- **Vista "Confronto varianti" dedicata** multicolonna — riusabile via Confronto fianco-a-fianco esistente
- **Promozione variante a principale** (swap main ↔ variant) — nessuna domanda forte, in attesa
- **CLI `pap test`** + **MCP `pap_test_prompt`** — Fase 5 con MCP HTTP/SSE
- **Inline marker CodeMirror** sul linter — quick win futuro
- **Statistiche "Prompt più importati" / "Lint health %"** — atterrabili in v0.6
- **Signing Authenticode Windows** — decisione costo aperta

Tutti i punti deferiti tracciati in [`docs/roadmap/rinvii.md`](docs/roadmap/rinvii.md).

---

## v0.4.0 — Workflow Avanzati & Quality Assurance (2026-05-07)

> **Fase 4 client-first track chiusa.** 6/8 step atterrati (1, 2, 3, 4, 5, 8). Step 6 (approval workflow) e 7 (RBAC cartelle) rinviati a Fase 5: dipendono da workspace team in produzione e non danno valore aggiunto in single-user. Nessun breaking change su DB/format export rispetto a v0.3.x.

### Highlights

- **Golden examples + regression testing** ⭐ *differenziatore strategico*: trasforma il prompt da testo a contratto comportamentale verificabile. Crei un golden con `input_vars` + `expected_output` + similarity function (`cosine`/`exact-match`/`regex`/`llm-judge`), il client esegue il prompt contro un provider AI (Ollama locale o Anthropic/OpenAI/OpenAI-compat con API key), calcola la similarità, salva l'observation. Vista "Regressioni" in Libreria con tabella drift per (prompt × provider × model) e export CSV.
- **Diff tra versioni** — pannello CronologiaPrompt mostra diff inline e side-by-side fra qualunque due versioni del prompt. Riusa jsdiff (BSD-3) con preserve dei segnaposti `{{...}}` come token unitari. Export Markdown via clipboard.
- **Confronto fianco-a-fianco** di prompt diversi — Cmd/Ctrl+click in Libreria per selezionare 2+ prompt, modale con metadata + body in colonne. Toggle "Diff colorato" riusa il componente `VersionDiff` di Step 3.
- **Varianti / A-B testing** — duplica un prompt come variante B/C/Z (auto-etichetta), ognuna con UseCount/rating/versioning indipendenti. Pillole varianti cliccabili nel detail pane. Riggancio automatico al grandparent (no chain transitive).
- **Fork / Clone** con tracciabilità — clona un prompt team nel tuo workspace privato. Banner "Fork di X" cliccabile per navigare all'originale. Resiliente al soft-delete dell'originale.
- **Rating dopo l'uso** — toast post-copy con 3 emoji (👎/😐/👍), append-only con timestamp. Aggregato % positivi nel detail pane con badge colorato (verde/giallo/rosso).

### Quality gate Fase 4 (Step 9)

- **Coverage globale 69.91% line + 74.30% function** (era 60.12%/67.64% post v0.3.0)
- **Tutti i 6 moduli Fase 4 sopra il target ≥70%**: rating 95.24%, regression 91.27%, fork 91.14%, varianti 90.36%, similarity 86.13%, provider_ai 77.17%
- 337 test backend (era 169 inizio Fase 4)
- 7 stress test sentinel anti-regressione (varianti 100, fork 50, rating 100 misti)
- CI gate `--fail-under-lines 60` invariato (margine prudente)

### Schema DB (V008-V013)

Tutte le migrazioni additive, vault esistenti vengono migrati al primo unlock:

- **V008** `prompt_goldens` — casi di test salvati per prompt
- **V009** `prompt_run_observations` — storia esecuzioni append-only
- **V010** `provider_config` — API key in DB cifrato SQLCipher
- **V011** `prompt_varianti` — `Prompts.ParentPromptId/VariantLabel/IsVariant`
- **V012** `prompt_fork` — `Prompts.ForkOfPromptId`
- **V013** `prompt_ratings` — feedback discreto -1/0/+1 con `Note?` + `UsedWithModel?`

### Documentazione nuova

- [`docs/utente/varianti-prompt.md`](docs/utente/varianti-prompt.md)
- [`docs/utente/fork-prompt.md`](docs/utente/fork-prompt.md)
- [`docs/utente/rating-prompt.md`](docs/utente/rating-prompt.md)
- [`docs/utente/regression-testing.md`](docs/utente/regression-testing.md)
- [`docs/architettura/schema-dati.md`](docs/architettura/schema-dati.md) esteso con V008-V013

### Statistics

- 14 PR mergiate dalla v0.3.0 (#58-#71): #58-#64 Step 8 (golden+regression), #65 Step 3, #66 Step 1, #67 Step 4, #68 Step 5, #69 Step 2, #70 doc roadmap, #71 quality gate
- 337 unit test Rust totali (+154 da v0.3.0)
- 0 errori type check, 0 vulnerabilità note

### Out of scope (rinviato)

- **Step 6 — Approval workflow** e **Step 7 — RBAC cartelle**: gate workspace team, naturalmente Fase 5 con server in produzione
- **Provider Google (Gemini)**: 4 provider su 5 implementati. Quick win `v0.5.0`
- **Modale "Aggiungi nota" su rating negativo**: campo `Note` già nello schema, manca solo UI
- **Sort by quality** "Migliori prompt" in Libreria
- **CLI `pap test`** + **MCP `pap_test_prompt`**: rinviati `v0.5.0`/Fase 5
- **UI Provider Config in Impostazioni**: oggi via SQL/MCP
- **"Esegui tutti i golden" batch**: quick win `v0.5.0`

Tutti i punti deferiti tracciati in [`docs/roadmap/rinvii.md`](docs/roadmap/rinvii.md).

---

## v0.3.0 — Intelligenza & Authoring (2026-05-06)

> **Fase 3 chiusa.** Tutti gli 11 step della roadmap completati: ricerca semantica (sqlite-vec + ONNX), linting, cartelle, prompt componibili, statistiche, quality gate. Nessun breaking change su DB/format export rispetto a v0.2.x.

### Highlights

- **Ricerca semantica + ibrida** — Comprendi i prompt per significato, non solo per keyword. RRF pesata (alpha configurabile) fra FTS5 lessicale e sqlite-vec semantico. Modello locale 384 dim (`paraphrase-multilingual-MiniLM-L12-v2`, ~118 MB), download lazy al primo uso. Niente cloud, niente leak.
- **Linting in tempo reale** — 11 regole su body (LEN/PH/PII/STY/IMP) con pannello Diagnosi nell'editor. Cattura PII (email/CC/API key), segnaposti malformati, ripetizioni, import non risolti, cicli, profondità eccessiva.
- **Cartelle gerarchiche** — Modello dati piatto + `Path` denormalizzato. Drag & drop, rinomina inline, sposta cascata, anti-ciclo. Stress test passa con 100 cartelle e profondità 5.
- **Prompt componibili** — Sintassi `{{import "path"}}` con risoluzione cartella+titolo, parser ricorsivo, cycle detection, depth limit 5, anti-bomba 1 MB.
- **Tag suggeriti** — Suggeritore semantico (top-K vicini per cosine) con fallback su frequenza per workspace ancora "freddi".
- **Statistiche / Insight** — Vista dedicata con KPI, top usati, candidati cleanup, distribuzioni per tag/target/visibilità. Lint health % aggregata.
- **Auto-init Session al boot** — Se modello + runtime sono su disco, il client carica la Session ort senza richiedere click manuale.
- **Idle-unload Session** — Configurabile (5/10/30/60 min, o disattivata). Libera ~150 MB di RAM quando inattiva.

### Quality gate Fase 3 (Step 10)

- **Grace degradation** verificata su tutti i path: backfill ora skippa graceful invece di crashare se Session None
- **Bench P95 ricerca ibrida**: 8.29 ms su 10 000 prompt (lex+sem+RRF) → ~38 ms includendo encoding query MiniLM. Sotto target 100 ms con margine ~2.5×
- **Stress cartelle**: 14 unit test, 100 cartelle profondità 5, invariante `Path` ↔ `ParentFolderId` validato
- **Coverage gate**: cargo-llvm-cov nel CI con threshold 60 % line. Coverage attuale: 60.12 %. Roadmap esplicita verso 70 % per v0.4

### Schema DB (V005-V007)

- **V005** `embeddings` — Tabella vec0 `PromptsEmbeddings` (sqlite-vec)
- **V006** `tag_embeddings` — Tabella vec0 `TagsEmbeddings`
- **V007** `prompt_imports` — Tabella `PromptImports` come grafo dipendenze import

Tutte le migrazioni sono additive. Vault esistenti vengono migrati al primo unlock post-update.

### Documentazione nuova

- [`docs/utente/ricerca-semantica.md`](docs/utente/ricerca-semantica.md)
- [`docs/utente/linting-regole.md`](docs/utente/linting-regole.md)
- [`docs/utente/cartelle.md`](docs/utente/cartelle.md)
- [`docs/utente/prompt-componibili.md`](docs/utente/prompt-componibili.md)
- [`docs/operativo/bench-ricerca-ibrida.md`](docs/operativo/bench-ricerca-ibrida.md)
- [`docs/operativo/coverage.md`](docs/operativo/coverage.md)
- ADR completi: `embedding-model.md`, `sqlite-vec-sqlcipher.md`, `onnx-bundle.md`

### Statistics

- 26 PR mergiate dalla v0.2.1 (Fase 3 effettiva: PR #28-#53)
- 169 unit test Rust totali (+58 da v0.2.1)
- 0 errori type check, 0 vulnerabilità note (audit verde)
- ~5 800 righe Rust strumentate, 60.12 % line coverage

### Out of scope (rinviato)

- **Riload automatico Session post idle-unload** — oggi serve riavviare il client. Issue tracker per v0.3.x patch
- **Sintassi `with k=v` su import** — variabili scopate per import. Roadmap Fase 4
- **Pinning a versione storica negli import** (`{{import "x" version=N}}`) — schema `PromptVersions` già pronto, manca parser. Roadmap Fase 4
- **Coverage 70 % globale** — roadmap incrementale in `docs/operativo/coverage.md`

---

## v0.2.1 (2026-05-05)

> **Status**: patch della linea `v0.2.x` con quick wins anticipati di Fase 3 e infrastruttura release. 4 PR funzionali + 1 CI in un singolo ciclo, niente AI introdotta (foundations rimangono stabili). Spike pre-Fase 3 chiusi con verdict prima dei feature step.

### Quick wins anticipati di Fase 3

#### Step 6 — Modello target dichiarato (PR #23)
- Backend `editor.rs`: `NuovoPrompt`/`AggiornamentoPrompt` accettano `target_model: Option<String>`, persistito in `Prompts.TargetModel`
- Backend `libreria.rs`: `FiltroLista` filtra per `target_model`
- Frontend: nuovo `apps/client/src/lib/modelli-target.ts` con preset (Claude Opus/Sonnet/Haiku, GPT-4/Mini, Gemini Pro/Flash, Llama 3, Generic)
- UI Editor: dropdown Select sopra Visibilità, autosave-aware
- UI Libreria: gruppo "Modello target" in sidebar, badge nel detail panel
- 5 test unit Rust per `normalizza_target_model`

#### Step 9 — Statistiche / Insight (PR #24)
- Nuovo modulo backend `statistiche.rs` con comando Tauri `statistiche_query`
- Aggregazioni: totali (prompt attivi/eliminati, tag, creati/aggiornati 30g, versioni), top 10 usati, candidati cleanup (>90g inattivi), distribuzioni per tag/target_model/visibilità
- Nuova superficie `Insight.svelte`: KPI grid + bar charts SVG inline custom (no librerie esterne)
- Privacy: tutto calcolato localmente sul vault SQLCipher, disclaimer esplicito
- 6 test unit Rust per le aggregazioni

#### Step 7 — Cartelle gerarchiche (PR #25 backend + UI base, PR #26 D&D + polish)
- **Schema V004**: tabella `Folders` (Id, WorkspaceId, ParentFolderId, Name, Path denormalizzato), indice unique sibling-name, `Prompts.FolderId`
- 6 comandi Tauri: `folder_lista/crea/rinomina/sposta/elimina` + `prompt_sposta`
- Rinomina/sposta cascade aggiornano `Path` di tutti i discendenti via prefix replace SQL in transazione (helper `atomicamente`, no unsafe transmute)
- Anti-ciclo: bloccato spostamento dentro sé stessi o discendenti
- Soft-delete cascade: cartella + sottocartelle marcate, prompt dentro tornano a root
- 8 test unit Rust per validazione, calcolo path, cascade rinomina/sposta, anti-ciclo, unique sibling
- UI Libreria sidebar: tree gerarchico con indent, "Senza cartella" come voce speciale, conteggio prompt accanto al nome
- **Drag & drop** (PR #26): prompt → cartella, cartella → cartella, drop su "Senza cartella" sposta a root, visual feedback dashed-outline durante dragover
- **Filter chip** "Cartella corrente" nella head lista: pill con path, click rimuove filtro
- **Rinomina inline**: input field al posto di NavItem, Enter conferma, Escape annulla, blur conferma
- UI Editor: Select cartella sotto Modello target, autosave-aware

### Infrastruttura release

#### Versione portable Windows (PR #27)
- Step Windows-only post `tauri-action`: copia `Prompt a Porter.exe` standalone in cartella staging + `README.txt`, zippa, carica come asset extra della draft release
- Asset risultante: `Prompt-a-Porter-portable-windows-x64-{tag}.zip` accanto a NSIS / MSI installer
- Pattern Chrome/VSCode portable: estrai e lancia, niente installer, niente registro modificato
- WebView2 runtime requirement documentato nel README e nel body release

### Spike chiusi pre-Fase 3 (release ciclo precedente, ricapitolati)

I 3 spike sotto sono stati eseguiti e mergiati a `v0.2.0-foundations` ma sbloccano lo sviluppo di Fase 3 e meritano una nota:

- **Spike 1 — sqlite-vec ⊕ SQLCipher** (PR #20): tutti e 6 gli stage chiusi su Linux con SQLCipher 4.5.7 + sqlite-vec v0.1.9. Step 2 di Fase 3 procede col path standard (`vec0` dentro vault SQLCipher), niente fallback architetturali.
- **Spike 2 — ONNX Runtime bundle size** (PR #21): bundle Tauri cresce da ~3-4 MB a ~19-26 MB con `ort` + `libonnxruntime` (4-8× crescita). Accettabile, decisione presa di andare con bundle inclusivo via `ort 2.x default features (download-binaries + copy-dylibs)`. ⚠️ ort 2.x rc.9/.10/.12 attualmente instabili su Rust stable, da rivalutare all'inizio Step 1 di Fase 3.
- **Spike 3 — modello embedding IT/EN** (PR #22): qualitative test su 30 prompt + 10 query in `@huggingface/transformers`. `paraphrase-multilingual-MiniLM-L12-v2` (118 MB) batte `bge-small-en-v1.5` (33 MB) di +30 punti recall@5 sul mix linguistico (97.5% vs 65.0%). Decisione: si adotta multilingual-MiniLM-L12-v2 in Step 1, lazy download al primo uso.

### Statistics

- 5 PR mergiate (#23, #24, #25, #26, #27)
- ~1.500 righe di codice nuovo (Rust + TypeScript + SQL)
- 19 nuovi test unit Rust (5 target_model + 6 statistiche + 8 cartelle)
- 0 vulnerabilità note (audit security verde)

---

## v0.2.0-foundations (2026-05-04)

> **Status**: Fase 2 chiusa sui 6 step controllabili (1, 2, 3, 4, 7, 8). Step 5 (auto-update silenzioso) riposizionato a patch line `v0.2.x` — sblocca con cert Authenticode Certum (KYC in corso). Step 6 (server cross-platform senza Docker) spostato a Fase 5 Step 0a — domanda-driven, riprende con workspace team enterprise. Razionale completo in `docs/roadmap/fase-2-foundations.md` e `docs/roadmap/quality-gate-fase-2.md`.

### Breaking changes

- **Licenza**: GPL 2.0 → **AGPL 3.0** (`LICENSE`, `package.json`, `Cargo.toml`). Chiude il loophole SaaS: chi ospita il codice come servizio è obbligato a pubblicare le modifiche. Fork e redistribution restano liberi sotto AGPL 3.0. Vedi commit `4e365c9`.

### Step 1 — Cambio licenza GPL 2.0 → AGPL 3.0
- `LICENSE` sostituito con testo ufficiale AGPL 3.0
- SPDX `AGPL-3.0-only` in tutti i manifest (`package.json` root + client, `Cargo.toml` Tauri)
- README sezione Licenza riscritta con razionale anti-SaaS-loophole

### Step 2 — Versioning completo prompt + rollback
- **Migration V002**: `PromptVersions` esteso con `Visibility` + `TargetModel`, indice composito `(PromptId, Version DESC)`, backfill v1 per prompt esistenti
- Nuovo modulo Rust `versioning.rs`: `snapshot_versione` (idempotente via INSERT OR IGNORE), `prompt_get_history`, `prompt_rollback` (soft, preserva storia)
- Hook in `prompt_crea`/`prompt_aggiorna`: snapshot automatico ad ogni create/update
- Rolling delete oltre 100 versioni per prompt (configurabile in futuro)
- UI Svelte `CronologiaPrompt.svelte`: modale split pane con lista versioni + preview + ripristino con doppia conferma
- Bottone "Cronologia" nel pannello dettaglio Libreria
- 5 test Rust nuovi
- PR #6, commit `ee0c4e3`

### Step 3 — Audit log query-able
- **Migration V003**: 3 indici performance su `AuditLog` (`(WorkspaceId, OccurredAt)`, `(UserId, OccurredAt)`, `(EntityType, EntityId)`)
- Tauri commands `audit_query` (filtri date+user+action+text+entity, paginazione), `audit_export_csv` (RFC 4180 con quoting), `audit_cleanup_oltre_giorni` (retention manuale)
- UI Impostazioni > Registro attività: filtri estesi (segmented entity, search action/testo, range date), paginazione 50/pag, bottone "Esporta CSV", inline-confirm cleanup
- 4 test Rust nuovi
- PR #7, commit `6af4bd9`

### Step 4 — Import/export JSON con schema v1
- **Schema documentato**: `docs/utente/formato-export-json.md` — versionato (`schemaVersion: 1`), forward/backward compatible, round-trip lossless
- Tauri commands `vault_export_json` (workspace completo), `vault_import_json` con modalità conflitti (`skip`/`overwrite`/`rename`)
- Helper `ora_iso()` in pure Rust (zero `chrono`, algoritmo Howard Hinnant)
- UI Impostazioni > Vault: bottoni Esporta/Importa con segmented modalità, report inline post-import (nuovi/aggiornati/conflitti/errori)
- Audit log: `vault.exported`, `vault.imported`
- 5 test Rust nuovi
- Markdown export/import rinviato a sub-step
- PR #8, commit `1eda4f8`

### Step 7 — MCP server (Model Context Protocol)
- **Nuovo modulo `apps/mcp-server/`** in TypeScript con `@modelcontextprotocol/sdk` + `better-sqlite3`
- Trasporto stdio (Claude Desktop, Cursor)
- 4 tool read-only: `pap_search`, `pap_get`, `pap_list_recent`, `pap_render`
- Vault discovery via env `PAP_VAULT_PATH` o default per piattaforma
- Solo vault non cifrati in MVP (SQLCipher in arrivo)
- Documentazione completa `docs/utente/mcp.md` (Claude Desktop, Cursor, troubleshooting)
- Workflow CI dedicato `mcp-server-build.yml` (lint + build TS) con `workflow_dispatch` manuale
- HTTP/SSE transport e `pap_create_draft` rinviati a sub-step
- PR #9, commit `cfbe546`

### Step 8 — CLI `pap`
- **Nuovo modulo `apps/cli/`** in Go con `cobra` + `modernc.org/sqlite` (pure-Go, zero CGO) + `yaml.v3`
- 5 comandi: `pap version|search|get|recent|render` + `completion` automatico (bash/zsh/fish/powershell)
- Output formats: `table` (default, tabwriter), `json`, `yaml`, `plain` (id<TAB>title)
- Vault read-only strict (DSN `?mode=ro`)
- CI cross-compile matrix 6 build (linux/darwin/windows × amd64/arm64) con `CGO_ENABLED=0`, ldflags `-s -w`, upload-artifact
- Documentazione `docs/utente/cli.md` con esempi tab-completion per ogni shell
- 10 test unit Go
- Comandi `login`/`new`/`import`/`export` rinviati (richiedono server API o IPC client desktop)
- PR #11, commit `12a1214`

### Infrastructure & repo

- File standard di presentazione GitHub: `CODE_OF_CONDUCT.md` (Contributor Covenant 2.1 IT), `SECURITY.md` (disclosure policy + tempi risposta), `.github/ISSUE_TEMPLATE/{config,bug_report,feature_request}.yml`, `.github/PULL_REQUEST_TEMPLATE.md`
- `CONTRIBUTING.md` esteso con DCO sign-off + Conventional Commits
- Filter-repo per unificare autori commit
- Workflow `bootstrap.yml` per generare lockfile + icone in CI senza Node locale
- Workflow `release.yml` per build multi-OS Tauri (NSIS perUser su Windows, dmg arm64 su macOS, deb/AppImage/rpm su Linux) con `tauri-action` + draft Release
- Patch CI workflow: `paths-ignore` per `*.md`/`LICENSE`/`CHANGELOG.md` dentro `apps/*` per evitare build inutili; `workflow_dispatch` su tutti i workflow per re-run manuale; `pnpm-lock.yaml` aggiunto ai trigger paths
- Nuovo workflow `security-audit.yml`: `cargo audit` + `govulncheck` (server + CLI) + `pnpm audit`, schedulato settimanalmente + dispatch manuale

### Bug fix significativi (post-v0.1.0-fase1)

- **#4 critical**: preferenze Windows non persistevano causando re-onboarding e errore "vault già aperto". Fix: `App.svelte` usa `vault_esiste()` come fallback robusto del check `onboarding_completato`.
- **#3 high**: tray menu Windows non appariva. Fix: `lib.rs` configura `show_menu_on_left_click(false)` + handler `on_tray_icon_event` per click sinistro → mostra libreria; click destro → menù contestuale.
- **#2 low**: onboarding mancava toggle tema light/dark. Fix: segmented control nel wizard, applicato live via `data-theme`.

### Quality gate (PR #17, #18, #19)

- **PR #17** — Server `go.sum` rigenerato (hash inconsistenti con `sum.golang.org` per tutti i moduli, probabile generazione originale con `GOSUMDB=off`); bump server Go 1.23 → 1.25 + `golang-jwt/jwt/v5` aggiornato + `chi/v5 v5.2.1 → v5.2.2` (fix `GO-2025-3770` open-redirect). Risultato `govulncheck`: 22 vuln (1.23.4) → 0 (1.25.9).
- **PR #18** — Coverage CLI `53.3% → 72.7%` con 3 test mirati su `recent` (70.6%), `formatPrompt` (93.5%), `tagsFor` (81.8%).
- **PR #19** — Riposizionamento Step 5 (→ patch line `v0.2.x`) e Step 6 (→ Fase 5 Step 0a). Scope `v0.2.0-foundations` formalizzato.

### Audit security finale

| Audit | Stato |
|---|---|
| `cargo audit` (Tauri client) | ✅ clean |
| `pnpm audit` (workspace) | ✅ clean |
| `govulncheck` CLI (Go 1.24) | ✅ clean |
| `govulncheck` server (Go 1.25) | ✅ clean — 0 vulnerabilità |
| `licensee` AGPL 3.0 | ✅ consistente in tutti i manifest |

### Roadmap successiva

- **Patch line `v0.2.x`** — Auto-update silenzioso (Step 5): NSIS per-user + Tauri Updater + firma Authenticode. Sblocco: cert Certum OSS.
- **Fase 5 Step 0a** — Server Go cross-platform senza Docker (`modernc.org/sqlite`, Win Service + systemd). Domanda-driven.
- **Fase 3 (`v0.3.0`)** — Intelligenza & authoring: ricerca semantica via embeddings ONNX locali, prompt componibili, linting proattivo. Vedi `docs/roadmap/fase-3-intelligence.md`.

### Statistics

- 14 PR mergiate (#6 – #19)
- ~5500 righe di codice nuovo (Rust + TypeScript + Go + SQL)
- Coverage CLI 72.7%, server 56.2% (cross-package via test integrazione)
- 0 vulnerabilità note (audit settimanale via `security-audit.yml`)

---

## v0.1.0-fase1 (2026-05-03)

Prima release MVP. Tutte le funzionalità core implementate.

### Step 0 — Bootstrap repo
- Inizializzazione repo con LICENSE GPL 2.0, README, .gitignore
- Setup pnpm workspace monorepo (`apps/client`, `apps/server`, `packages/`)
- GitHub Actions baseline (lint check client + server)

### Step 1 — Client Tauri + Svelte
- Scaffolding Tauri 2 + Svelte 5 + TypeScript
- Configurazione multi-window (libreria 1200×800 + palette 640×480 frameless)
- Struttura directory: components, superfici, stores, i18n
- File i18n: it.json + en.json con stringhe per tutte le superfici
- Icone SVG sorgenti (Lucide `braces`)

### Step 2 — Vault SQLite + SQLCipher
- Integrazione `rusqlite` con `bundled-sqlcipher` (AES-256)
- Schema V001: 8 tabelle + FTS5 + 8 indici
- Migration system embedded via `include_str!()`
- Comandi: vault_crea, vault_unlock, vault_lock, vault_cambia_password
- Derivazione chiave Argon2id (m=32MiB, t=3, p=4)
- 7 test unitari

### Step 3 — Componenti UI base
- 16 primitive Svelte 5: Button, Input, Textarea, Select, Field, Switch, Kbd, Tag, Badge, Placeholder, NavItem, ListItem, EmptyState, Toast, Skeleton, Tooltip
- Classi utility globali in app.css
- Pagina demo `?demo` con switch tema/tono
- Accessibilità: aria attributes, focus-visible, keyboard nav

### Step 4 — Onboarding
- Wizard 3 step (Profilo → Password vault → Hotkey)
- Strength meter password (4 livelli, calcolo entropia)
- Supporto vault non cifrato ("Salta cifratura")
- Navigazione tastiera (Enter=avanti, Esc=reset)

### Step 5 — Tray icon + global hotkey
- Tray con menu contestuale (5 voci)
- Hotkey globale registrabile a runtime
- Toggle palette: show+center+focus / hide
- Caricamento hotkey da preferenze all'avvio

### Step 6 — Command Palette
- Window frameless dedicata, fuzzy search FTS5
- Navigazione tastiera (↑↓ naviga, Enter seleziona, Escape chiudi)
- Espansione inline form segnaposti
- Ctrl+Enter = compila e copia negli appunti

### Step 7 — Libreria
- Layout 3 pannelli CSS Grid (sidebar + lista + dettaglio)
- Sidebar con workspace switcher, viste, tag dinamici
- Lista con search debounced, sort (recente/popolare/A-Z)
- Status bar con sync dot, versione, hotkey

### Step 8 — Editor prompt
- Modale 2 colonne con CodeMirror 6
- Highlight {{segnaposti}} con ViewPlugin + Decoration
- Tag picker con autocomplete
- Autosave con debounce (2s)

### Step 9 — Compilatore
- Vista 2 colonne (form + preview)
- Form auto-generato dai segnaposti
- Progress bar compilazione
- Toggle output Testo / Markdown / JSON
- Copy to clipboard + toast

### Step 10 — Impostazioni
- Layout sidebar + content con 7 sezioni
- Hotkey configurabile con HotkeyInput
- Tema scuro/chiaro + tono zinc/slate/stone
- Gestione vault: percorso, cifratura, cambio password, elimina
- Toggle lingua it/en

### Step 11 — Server Go
- chi router con middleware (CORS, logger, JWT, recoverer)
- Schema SQLite server + SyncChangelog
- Auth: Argon2id + JWT HS256 (login + refresh)
- Sync: pull delta + push con last-write-wins
- WebSocket broadcast per workspace
- Dockerfile multistage (golang:1.23-alpine → alpine:3.20)
- 12 test di integrazione

### Step 12 — Auth e Sync client
- 3 schermate auth: Login, Reset password, Recupera workspace
- Store sync singleton (polling + WebSocket reconnect)
- Conflict UI con scelta locale/server per entità
- Preferenze estese con campi sync (serde default backward compat)
- Sezione Sync in Impostazioni con stato live

### Step 13 — Audit log
- Modulo `audit.rs` con `registra()` fire-and-forget
- Hook su editor, libreria, vault, sync (9 azioni tracciate)
- Vista "Registro attività" in Impostazioni con filtro per tipo
- Comando `audit_lista` con limite e filtro tipo entità

### Step 14 — Quality gate
- 37 test Rust su 8 moduli
- 22 test TypeScript per template.ts (vitest)
- CI aggiornata: job rust-test + vitest + coverage 70% server

### Step 15 — Documentazione
- Architettura completa con diagrammi e tabelle moduli
- Setup sviluppo con comandi e struttura directory
- Deploy produzione con Docker e variabili d'ambiente
- Prompt di ricostruzione con lezioni apprese
- Changelog completo
- API server aggiornata
